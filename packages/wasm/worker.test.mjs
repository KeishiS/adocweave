import assert from "node:assert/strict";
import test from "node:test";

import {
  PROTOCOL_SCHEMA_VERSION,
  WORKER_MESSAGE_FIELDS,
  WORKER_PROTOCOL_VERSION,
  validateWorkerMessage,
} from "./worker-protocol.mjs";

function moduleUrl(analyzeBody, { initBody = "", schemaVersion = PROTOCOL_SCHEMA_VERSION, parseBody = "return {};", legacy = false } = {}) {
  const source = `
    export default async function init() { ${initBody} }
    export function protocolSchemaVersion() { return ${schemaVersion}; }
    export function parseConfig(text) { ${parseBody} }
    export function ${legacy ? "analyze" : "analyzeSnapshot"}(request) { ${analyzeBody} }
  `;
  return `data:text/javascript,${encodeURIComponent(source)}`;
}

async function harness(
  analyzeBody,
  moduleOptions,
  wasmModuleUrl = moduleUrl(analyzeBody, moduleOptions),
  protocolVersion = WORKER_PROTOCOL_VERSION,
) {
  const previousSelf = globalThis.self;
  const messages = [];
  let closes = 0;
  globalThis.self = {
    postMessage: (message) => messages.push(message),
    close: () => { ++closes; },
  };
  await import(`./worker.mjs?worker-test=${Date.now()}-${Math.random()}`);
  await globalThis.self.onmessage({
    data: {
      protocolVersion,
      type: "init",
      moduleUrl: wasmModuleUrl,
      wasmUrl: "unused.wasm",
    },
  });
  return {
    messages,
    get closes() { return closes; },
    async analyze(requestId, payload = { source: { text: "text" }, products: ["html"] }) {
      await globalThis.self.onmessage({
        data: {
          type: "analyze",
          requestId,
          payload,
        },
      });
    },
    restore() { globalThis.self = previousSelf; },
  };
}

test("worker envelope has one requestId and exact fields", () => {
  const samples = {
    "requests.init": {
      type: "init", protocolVersion: WORKER_PROTOCOL_VERSION,
      moduleUrl: "module.js", wasmUrl: "module.wasm",
    },
    "requests.parseConfig": { type: "parseConfig", requestId: 1, payload: "{}" },
    "requests.analyze": {
      type: "analyze", requestId: 1, payload: {},
    },
    "responses.ready": { type: "ready", protocolVersion: WORKER_PROTOCOL_VERSION },
    "responses.initialization-error": {
      type: "initialization-error", error: { code: "worker-failed", message: "failed" },
    },
    "responses.result": {
      type: "result", requestId: 1, result: {},
    },
    "responses.error": {
      type: "error", requestId: 1, error: { code: "invalid-request", message: "invalid" },
    },
    "responses.fatal": {
      type: "fatal", requestId: 1, error: { code: "worker-failed", message: "failed" },
    },
  };
  for (const [contract, sample] of Object.entries(samples)) {
    const direction = contract.startsWith("requests") ? "requests" : "responses";
    assert.deepEqual(Object.keys(sample).sort(), [...WORKER_MESSAGE_FIELDS[contract]].sort());
    assert.equal(validateWorkerMessage(sample, direction), true, contract);
    assert.equal(validateWorkerMessage({ ...sample, unexpected: true }, direction), false, contract);
    for (const field of Object.keys(sample)) {
      const missing = { ...sample };
      delete missing[field];
      assert.equal(validateWorkerMessage(missing, direction), false, `${contract}.${field}`);
    }
  }
  assert.equal(validateWorkerMessage({ type: "parseConfig", requestId: 2, payload: {} }, "requests"), false);
  assert.equal(validateWorkerMessage({ type: "constructor" }, "requests"), false);
  assert.equal(validateWorkerMessage({
    type: "error",
    requestId: 1,
    error: { code: "unknown", message: "invalid code" },
  }, "responses"), false);
});

test("an incompatible Worker protocol rejects initialization explicitly", async () => {
  const state = await harness(
    "return {};",
    undefined,
    undefined,
    WORKER_PROTOCOL_VERSION - 1,
  );
  try {
    assert.deepEqual(state.messages, [{
      type: "initialization-error",
      error: {
        code: "unsupported-worker-protocol",
        message: `expected worker protocol ${WORKER_PROTOCOL_VERSION}`,
      },
    }]);
    assert.equal(state.closes, 1);
  } finally { state.restore(); }
});

test("WASM initialization and schema failures publish an error and close the worker", async () => {
  for (const [moduleOptions, wasmModuleUrl] of [
    [{ initBody: 'throw new Error("initialization failed");' }, undefined],
    [{ schemaVersion: PROTOCOL_SCHEMA_VERSION + 1 }, undefined],
    [{ legacy: true }, undefined],
    [undefined, new URL(`./missing-worker-module-${Date.now()}.mjs`, import.meta.url).href],
  ]) {
    const state = await harness("return {};", moduleOptions, wasmModuleUrl);
    try {
      assert.equal(state.messages[0].type, "initialization-error");
      assert.equal(state.messages[0].error.code, "worker-failed");
      assert.equal(state.closes, 1);
    } finally { state.restore(); }
  }
});

test("worker initializes WASM and returns its result unchanged", async () => {
  const state = await harness("return { html: request.source.text };");
  try {
    assert.deepEqual(state.messages, [{
      protocolVersion: WORKER_PROTOCOL_VERSION,
      type: "ready",
    }]);
    await state.analyze(7, { source: { text: "result" }, products: ["html"] });
    assert.deepEqual(state.messages[1], {
      type: "result",
      requestId: 7,
      result: { html: "result" },
    });
    assert.equal(state.closes, 0);
  } finally { state.restore(); }
});

test("invalid-config leaves the Worker ready to analyze the next manuscript", async () => {
  const state = await harness("return { html: request.source.text };", {
    parseBody: 'throw { code: "invalid-config", message: "duplicate key" };',
  });
  try {
    await globalThis.self.onmessage({
      data: { type: "parseConfig", requestId: 3, payload: '{"schemaVersion":3,"schemaVersion":3}' },
    });
    assert.deepEqual(state.messages[1], {
      type: "error", requestId: 3, error: { code: "invalid-config", message: "duplicate key" },
    });
    await state.analyze(4);
    assert.deepEqual(state.messages[2], { type: "result", requestId: 4, result: { html: "text" } });
    assert.equal(state.closes, 0);
  } finally { state.restore(); }
});

test("an invalid analysis envelope fails the active request and closes", async () => {
  const state = await harness("return {};");
  try {
    await globalThis.self.onmessage({
      data: {
        type: "analyze",
        protocolVersion: WORKER_PROTOCOL_VERSION,
        requestId: 11,
        payload: {},
      },
    });
    assert.deepEqual(state.messages[1], {
      type: "fatal",
      requestId: 11,
      error: { code: "worker-failed", message: "invalid AdocWeave worker request" },
    });
    assert.equal(state.closes, 1);
  } finally { state.restore(); }
});

test("ordinary structured WASM errors do not close the worker", async () => {
  const state = await harness(`
    if (request.source.text === "bad") {
      throw { code: "invalid-request", message: "bad input" };
    }
    return { html: request.source.text };
  `);
  try {
    await state.analyze(1, { source: { text: "bad" }, products: ["html"] });
    assert.deepEqual(state.messages[1], {
      type: "error",
      requestId: 1,
      error: { code: "invalid-request", message: "bad input" },
    });
    assert.equal(state.closes, 0);
    await state.analyze(2, { source: { text: "good" }, products: ["html"] });
    assert.equal(state.messages[2].type, "result");
    assert.equal(state.messages[2].requestId, 2);
  } finally { state.restore(); }
});

test("untrusted Worker messages are checked before using the internal WASM binding", async () => {
  const state = await harness("return { html: request.source.text };");
  try {
    const request = { source: { text: "Text" }, products: ["html"] };
    for (const [index, [payload, code]] of [
      [null, "invalid-request"],
      [{ ...request, policy: { maxDiagnostics: null } }, "invalid-request"],
      [{ ...request, policy: { protectedAttributes: { a: undefined } } }, "invalid-request"],
      [{ ...request, settings: { html: { roles: new Array(20_001) } } }, "input-limit-exceeded"],
    ].entries()) {
      await state.analyze(index + 1, payload);
      assert.equal(state.messages[index + 1].type, "error");
      assert.equal(state.messages[index + 1].error.code, code);
      assert.equal(state.closes, 0);
    }
    await state.analyze(5);
    assert.equal(state.messages[5].type, "result");
  } finally { state.restore(); }
});

test("a WebAssembly trap publishes fatal and closes the worker", async () => {
  const state = await harness('throw new WebAssembly.RuntimeError("unreachable");');
  try {
    await state.analyze(3);
    assert.deepEqual(state.messages[1], {
      type: "fatal",
      requestId: 3,
      error: { code: "wasm-trapped", message: "unreachable" },
    });
    assert.equal(state.closes, 1);
    await state.analyze(4);
    assert.equal(state.messages.length, 2);
  } finally { state.restore(); }
});

test("an unexpected exception publishes fatal and closes the worker", async () => {
  const state = await harness('throw new Error("unexpected");');
  try {
    await state.analyze(9);
    assert.equal(state.messages[1].type, "fatal");
    assert.equal(state.messages[1].requestId, 9);
    assert.deepEqual(state.messages[1].error, { code: "worker-failed", message: "unexpected" });
    assert.equal(state.closes, 1);
  } finally { state.restore(); }
});
