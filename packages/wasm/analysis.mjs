// Validate caller-owned data and capture each property before any asynchronous work.
import { PROCESSING_ERROR_CODES, PROTOCOL_SCHEMA_VERSION } from "./worker-protocol.mjs";

const MAX_DEPTH = 128;
const MAX_ARRAY_LENGTH = 20_000;
const MAX_OBJECT_KEYS = 20_000;
const MAX_TOTAL_NODES = 100_000;
const MAX_TOTAL_KEYS = 100_000;
const MAX_PROPERTY_NAME_UTF16_UNITS = 1_024;
const MAX_STRING_UTF16_UNITS = 16 * 1024 * 1024;
const MAX_TOTAL_STRING_UTF16_UNITS = 32 * 1024 * 1024;
const MAX_TOTAL_STRING_UTF8_BYTES = 32 * 1024 * 1024;

class SnapshotLimitError extends Error {
  constructor(resource) {
    super(`${resource} exceeds the fixed WebAssembly boundary limit`);
  }
}

// Internal WASM exports can change independently of the public request schema.
// Check both before accepting data, including when only one file is stale.
export function bindingError(wasm) {
  if (wasm.protocolSchemaVersion?.() !== PROTOCOL_SCHEMA_VERSION) {
    return {
      code: "unsupported-worker-protocol",
      message: `expected WASM protocol schema ${PROTOCOL_SCHEMA_VERSION}`,
    };
  }
  for (const method of ["analyzeSnapshot", "parseConfig"]) {
    if (typeof wasm[method] !== "function") {
      return { code: "worker-failed", message: `AdocWeave WASM ${method} export is missing` };
    }
  }
  return null;
}

// Keep the original text intact so Rust can report duplicate keys and locations.
export function configPayload(text) {
  if (typeof text !== "string") {
    throw { code: "invalid-request", message: "configuration text must be a string" };
  }
  if (text.length > 1_048_576) {
    throw { code: "input-limit-exceeded", message: "configuration exceeds 1 MiB" };
  }
  return text;
}

export function analysisPayload(request) {
  return inspect(request, true);
}

// A Worker may receive messages without AdocWeaveClient. postMessage already
// copied the data, so verify it in place without building another snapshot.
export function receivedPayload(request) {
  return inspect(request, false);
}

function inspect(request, copy) {
  try {
    return visit(request, {
      copy,
      ancestors: new WeakSet(),
      nodes: 0,
      keys: 0,
      stringUtf16Units: 0,
      stringUtf8Bytes: 0,
    }, 0);
  } catch (cause) {
    if (cause instanceof SnapshotLimitError) {
      throw { code: "input-limit-exceeded", message: cause.message };
    }
    throw {
      code: "invalid-request",
      message: "the analysis request must use plain data properties and supported values",
    };
  }
}

function visit(value, state, depth, key, attribute = false) {
  if (depth >= MAX_DEPTH) limit("request nesting depth");
  if (++state.nodes > MAX_TOTAL_NODES) limit("request node count");

  if (typeof value === "string") {
    inspectString(value, MAX_STRING_UTF16_UNITS, state);
    return value;
  }
  // serde-wasm-bindgen treats both null and undefined as an absent Option.
  // An unset attribute or a cleared bibliography is an explicit null.
  if (value === null) {
    if (attribute || key === "bibliography") return value;
    invalid();
  }
  if (value === undefined) {
    if (attribute) invalid();
    return value;
  }
  if (typeof value === "boolean" || Number.isFinite(value)) return value;
  if (typeof value !== "object" || state.ancestors.has(value)) invalid();

  const array = Array.isArray(value);
  const prototype = Object.getPrototypeOf(value);
  if (
    (array && prototype !== Array.prototype) ||
    (!array && prototype !== Object.prototype && prototype !== null)
  ) invalid();

  state.ancestors.add(value);
  const keys = ownStringKeys(value, state, array);
  let result = value;
  let length;
  if (array) {
    length = dataPropertyDescriptor(value, "length", false).value;
    if (!Number.isInteger(length) || length < 0) invalid();
    if (length > MAX_ARRAY_LENGTH) limit("request array length");
    if (keys.length !== length + 1) invalid();
    if (state.copy) result = new Array(length);
  } else if (state.copy) {
    result = {};
  }
  const attributes = key === "attributes" || key === "protectedAttributes";
  for (const name of keys) {
    if (array) {
      if (name === "length") continue;
      const index = Number(name);
      if (!Number.isInteger(index) || index < 0 || String(index) !== name || index >= length) invalid();
    }
    const descriptor = dataPropertyDescriptor(value, name, true);
    const field = visit(descriptor.value, state, depth + 1, name, attributes);
    if (state.copy) {
      // Neither an inherited setter nor the special __proto__ setter can run.
      Object.defineProperty(result, name, {
        __proto__: null, value: field, writable: true, enumerable: true, configurable: true,
      });
    }
  }
  state.ancestors.delete(value);
  return result;
}

function ownStringKeys(value, budget, array = false) {
  // ECMAScriptには遅延してown keyを得るAPIがないため、Reflect.ownKeysが作る
  // key配列だけは事前に全件生成されます。以後のdescriptor走査とsnapshot確保は
  // この件数上限で停止します。
  const keys = Reflect.ownKeys(value);
  // 配列では必ず列挙されるlengthを要素数に含めません。
  const count = keys.length - (array ? 1 : 0);
  if (count > MAX_OBJECT_KEYS) limit("request object key count");
  budget.keys += count;
  if (budget.keys > MAX_TOTAL_KEYS) limit("request object key count");
  for (const key of keys) {
    if (typeof key !== "string") invalid();
    inspectString(key, MAX_PROPERTY_NAME_UTF16_UNITS, budget);
  }
  return keys;
}

function dataPropertyDescriptor(value, key, requireEnumerable) {
  const descriptor = Reflect.getOwnPropertyDescriptor(value, key);
  if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) invalid();
  if (requireEnumerable && descriptor.enumerable !== true) invalid();
  return descriptor;
}

function inspectString(value, maximumUtf16Units, budget) {
  const utf16Units = value.length;
  if (utf16Units > maximumUtf16Units) limit("request string length");
  budget.stringUtf16Units += utf16Units;
  if (budget.stringUtf16Units > MAX_TOTAL_STRING_UTF16_UNITS) {
    limit("request string length");
  }
  budget.stringUtf8Bytes += utf8Length(value);
  if (budget.stringUtf8Bytes > MAX_TOTAL_STRING_UTF8_BYTES) {
    limit("request string bytes");
  }
}

function utf8Length(value) {
  let bytes = 0;
  for (let index = 0; index < value.length; index += 1) {
    const unit = value.charCodeAt(index);
    if (unit <= 0x7f) {
      bytes += 1;
    } else if (unit <= 0x7ff) {
      bytes += 2;
    } else if (unit >= 0xd800 && unit <= 0xdbff) {
      const next = value.charCodeAt(index + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        index += 1;
      } else {
        bytes += 3;
      }
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

function limit(resource) {
  throw new SnapshotLimitError(resource);
}

function invalid() {
  throw new TypeError("invalid analysis request snapshot");
}

export function parseWasmError(cause) {
  return typeof cause === "object" && cause !== null &&
      PROCESSING_ERROR_CODES.has(cause.code) && typeof cause.message === "string"
    ? { code: cause.code, message: cause.message }
    : null;
}
