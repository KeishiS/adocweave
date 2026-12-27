// ビルド時にNode.jsで解析と変換を行うための入口。Web Workerを使わず同じプロセスで実行する。
// 取消しとWASM trapの分離は提供しない。単一の処理を順に実行する用途に限る。
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { analysisPayload, bindingError, configPayload, parseWasmError } from "./analysis.mjs";
import { AdocWeaveError } from "./client.mjs";

export function defaultDirectAssetUrls(baseUrl = import.meta.url) {
  const base = new URL("./", baseUrl);
  return {
    moduleUrl: new URL("../wasm/adocweave_wasm.js", base),
    wasmUrl: new URL("../wasm/adocweave_wasm_bg.wasm", base),
  };
}

async function loadWasm(assets = defaultDirectAssetUrls()) {
  const {
    moduleUrl,
    wasmUrl,
    import: importModule = (href) => import(href),
    readWasm = (url) => readFileSync(fileURLToPath(url)),
  } = assets;
  let wasm;
  try {
    wasm = await importModule(new URL(moduleUrl).href);
    // web向けglueの既定初期化はfetchを使う。Nodeのfile URLでは読めないため、
    // byte列を自分で渡して同期的に初期化する。
    wasm.initSync({ module: readWasm(new URL(wasmUrl)) });
  } catch (cause) {
    throw new AdocWeaveError({
      code: "worker-failed",
      message: `AdocWeave WASM could not be initialized: ${cause?.message ?? cause}`,
    });
  }
  const error = bindingError(wasm);
  if (error) throw new AdocWeaveError(error);
  return wasm;
}

export async function createDirectAnalyzer(assets) {
  const wasm = await loadWasm(assets);
  return {
    analyze: request => run(() => wasm.analyzeSnapshot(analysisPayload(request))),
    parseConfig: text => run(() => wasm.parseConfig(configPayload(text))),
  };
}

let shared = null;

export async function analyze(request) {
  const payload = run(() => analysisPayload(request));
  const wasm = await (shared ??= loadWasm());
  return run(() => wasm.analyzeSnapshot(payload));
}

export async function parseConfig(text) {
  const payload = run(() => configPayload(text));
  const wasm = await (shared ??= loadWasm());
  return run(() => wasm.parseConfig(payload));
}

function run(operation) {
  try {
    return operation();
  } catch (cause) {
    const wasmError = parseWasmError(cause);
    if (wasmError !== null) throw new AdocWeaveError(wasmError);
    throw new AdocWeaveError({
      code: "wasm-trapped",
      message: `AdocWeave WASM trapped: ${cause?.message ?? cause}`,
    });
  }
}

export { SourceIndex } from "./positions.mjs";
