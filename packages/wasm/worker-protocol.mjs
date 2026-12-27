// 解析と設定の読み取りを共通のrequestIdで識別します。
// payloadとresultのschemaはWebAssembly境界で検査します。

export const PROTOCOL_SCHEMA_VERSION = 22;
export const WORKER_PROTOCOL_VERSION = 4;

const string = (value) => typeof value === "string";
const u32 = (value) => Number.isInteger(value) && value >= 0 && value <= 4294967295;
const any = () => true;
const object = (value) =>
  typeof value === "object" && value !== null && !Array.isArray(value);
export const PROCESSING_ERROR_CODES = new Set([
  "invalid-request",
  "invalid-config",
  "input-limit-exceeded",
  "output-limit-exceeded",
  "analysis-failed",
  "cancelled",
]);
const ERROR_CODES = new Set([
  ...PROCESSING_ERROR_CODES,
  "analysis-in-progress",
  "disposed",
  "unsupported-worker-protocol",
  "wasm-trapped",
  "worker-failed",
]);
export const isAdocWeaveErrorCode = (value) => ERROR_CODES.has(value);
const error = (value) => object(value) && ERROR_CODES.has(value.code) && string(value.message);

const ENVELOPES = {
  requests: {
    init: {
      protocolVersion: u32,
      moduleUrl: string,
      wasmUrl: string,
    },
    parseConfig: {
      requestId: u32,
      payload: string,
    },
    analyze: {
      requestId: u32,
      payload: any,
    },
  },
  responses: {
    ready: { protocolVersion: u32 },
    "initialization-error": { error },
    result: {
      requestId: u32,
      result: object,
    },
    error: {
      requestId: u32,
      error,
    },
    fatal: {
      requestId: u32,
      error,
    },
  },
};

export const WORKER_MESSAGE_FIELDS = Object.fromEntries(
  Object.entries(ENVELOPES).flatMap(([direction, variants]) =>
    Object.entries(variants).map(([variant, fields]) => [
      `${direction}.${variant}`,
      ["type", ...Object.keys(fields)],
    ]),
  ),
);

function matches(value, fields) {
  if (!object(value)) return false;
  const names = Object.keys(fields);
  if (Object.keys(value).some((name) => name !== "type" && !names.includes(name))) return false;
  return names.every((name) => Object.hasOwn(value, name) && fields[name](value[name]));
}

export function validateWorkerMessage(value, direction) {
  const variants = ENVELOPES[direction];
  if (variants === undefined || !object(value) || typeof value.type !== "string") return false;
  return Object.hasOwn(variants, value.type) && matches(value, variants[value.type]);
}
