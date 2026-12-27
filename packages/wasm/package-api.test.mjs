import assert from "node:assert/strict";
import test from "node:test";

import {
  AdocWeaveClient,
  AdocWeaveError,
  PROTOCOL_SCHEMA_VERSION,
  defaultAssetUrls,
  isAdocWeaveLifecycleError,
} from "./index.mjs";
import { WORKER_PROTOCOL_VERSION } from "./worker-protocol.mjs";

class FakeWorker {
  static created = [];
  listeners = new Map();
  removed = [];
  messages = [];
  terminated = false;
  autoReady = true;

  constructor() { FakeWorker.created.push(this); }
  addEventListener(type, listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(listener);
  }
  removeEventListener(type, listener) {
    this.removed.push([type, listener]);
    this.listeners.get(type)?.delete(listener);
  }
  postMessage(message) {
    this.messages.push(message);
    if (message.type === "init" && this.autoReady) {
      queueMicrotask(() => this.publish({
        protocolVersion: WORKER_PROTOCOL_VERSION,
        type: "ready",
      }));
    }
  }
  terminate() { this.terminated = true; }
  publish(data) {
    for (const listener of this.listeners.get("message") ?? []) listener({ data });
  }
  fail(message = "worker failed") {
    for (const listener of this.listeners.get("error") ?? []) listener({ message });
  }
  messageFail() {
    for (const listener of this.listeners.get("messageerror") ?? []) listener({});
  }
}

function client(Worker = FakeWorker) {
  return new AdocWeaveClient({
    workerUrl: "worker.mjs", moduleUrl: "wasm.js", wasmUrl: "wasm.wasm", Worker,
  });
}

function result(requestId, value = { html: "ok" }) {
  return { type: "result", requestId, result: value };
}

function error(requestId, code = "invalid-request") {
  return {
    type: "error",
    requestId,
    error: { code, message: code },
  };
}

async function dispatched(worker) {
  await new Promise((resolve) => setTimeout(resolve, 0));
  return worker.messages.findLast((message) => message.type !== "init");
}

test.beforeEach(() => { FakeWorker.created = []; });

test("public entry resolves assets without eager work", () => {
  assert.throws(() => defaultAssetUrls(), /baseUrl is required/);
  for (const base of [
    "https://example.test/pkg/worker/index.mjs",
    "https://example.test/assets/adocweave/worker/index.mjs?hash=vite",
    "https://cdn.example.test/webpack/adocweave/worker/index.mjs",
  ]) {
    const urls = defaultAssetUrls(base);
    const root = new URL("../", base);
    assert.equal(urls.workerUrl.href, new URL("worker/worker.mjs", root).href);
    assert.equal(urls.moduleUrl.href, new URL("wasm/adocweave_wasm.js", root).href);
    assert.equal(urls.wasmUrl.href, new URL("wasm/adocweave_wasm_bg.wasm", root).href);
  }
  assert.equal(FakeWorker.created.length, 0);
  assert.equal(PROTOCOL_SCHEMA_VERSION, 22);
  assert.equal(WORKER_PROTOCOL_VERSION, 4);
});

test("public entry exposes the current module interface", async () => {
  assert.deepEqual(Object.getOwnPropertyNames(AdocWeaveClient.prototype).sort(), [
    "analyze", "constructor", "dispose", "parseConfig",
  ]);
  const exports = await import("./index.mjs");
  assert.deepEqual(Object.keys(exports).sort(), [
    "AdocWeaveClient",
    "AdocWeaveError",
    "PROTOCOL_SCHEMA_VERSION",
    "SourceIndex",
    "defaultAssetUrls",
    "isAdocWeaveLifecycleError",
  ]);
});

test("parseConfig preserves the JSON text and shares the active request with analyze", async () => {
  const instance = client();
  const text = '{"schemaVersion":3,"schemaVersion":3}';
  const failed = instance.parseConfig(text);
  const worker = FakeWorker.created[0];
  assert.deepEqual(await dispatched(worker), { type: "parseConfig", requestId: 1, payload: text });
  await assert.rejects(instance.analyze({ source: { text: "T" }, products: ["html"] }),
    errorWithCode("analysis-in-progress"));
  worker.publish(error(1, "invalid-config"));
  await assert.rejects(failed, errorWithCode("invalid-config"));
  assert.equal(worker.terminated, false);
  const next = instance.parseConfig('{"schemaVersion":3}');
  assert.equal((await dispatched(worker)).requestId, 2);
  const parsed = { settings: {}, projectOnly: [] };
  worker.publish(result(2, parsed));
  assert.deepEqual(await next, parsed);
  instance.dispose();
});

test("parseConfig rejects non-text locally and restarts the Worker after cancellation", async () => {
  const instance = client();
  await assert.rejects(instance.parseConfig({}), errorWithCode("invalid-request"));
  assert.equal(FakeWorker.created.length, 0);
  const text = '{"schemaVersion":3}';
  const controller = new AbortController();
  const first = instance.parseConfig(text, { signal: controller.signal });
  const worker = FakeWorker.created[0];
  assert.equal((await dispatched(worker)).type, "parseConfig");
  controller.abort();
  await assert.rejects(first, errorWithCode("cancelled"));
  assert.equal(worker.terminated, true);
  const pending = instance.parseConfig(text);
  const replacement = FakeWorker.created[1];
  assert.equal((await dispatched(replacement)).payload, text);
  instance.dispose();
  await assert.rejects(pending, errorWithCode("disposed"));
  assert.equal(replacement.terminated, true);
  await assert.rejects(instance.parseConfig(text), errorWithCode("disposed"));
});

test("analyze sends one fixed snapshot with one requestId", async () => {
  const instance = client();
  const request = {
    source: { text: "include::part.adoc[]" },
    products: ["html"],
    resources: { documents: { "part.adoc": "text" } },
  };
  const analysis = instance.analyze(request);
  const worker = FakeWorker.created[0];
  const message = await dispatched(worker);
  assert.deepEqual(Object.keys(worker.messages[0]).sort(), [
    "moduleUrl", "protocolVersion", "type", "wasmUrl",
  ]);
  assert.deepEqual(Object.keys(message).sort(), [
    "payload", "requestId", "type",
  ]);
  assert.equal(message.requestId, 1);
  assert.notEqual(message.payload, request);
  assert.notEqual(message.payload.source, request.source);
  assert.deepEqual(message.payload, request);
  worker.publish(result(1, { html: "done" }));
  assert.deepEqual(await analysis, { html: "done" });
  instance.dispose();
});

test("public Worker client sends the fixed value before a later Proxy trap mutates the source", async () => {
  const instance = client();
  const source = { text: "Text" };
  let getterCalls = 0;
  const request = new Proxy({ source, products: ["symbols"] }, {
    getOwnPropertyDescriptor(target, key) {
      if (key === "products") {
        Object.defineProperty(source, "text", {
          configurable: true,
          enumerable: true,
          get() {
            getterCalls += 1;
            return "changed";
          },
        });
      }
      return Reflect.getOwnPropertyDescriptor(target, key);
    },
  });
  const analysis = instance.analyze(request);
  const worker = FakeWorker.created[0];
  const message = await dispatched(worker);
  assert.equal(message.payload.source.text, "Text");
  assert.equal(getterCalls, 0);
  worker.publish(result(message.requestId, { symbols: [] }));
  assert.deepEqual(await analysis, { symbols: [] });
  assert.equal(getterCalls, 0);
  instance.dispose();
});

test("public Worker client rejects fixed input limits on the main thread", async () => {
  const instance = client();
  let deep = "Text";
  for (let depth = 0; depth < 128; depth += 1) deep = { next: deep };
  for (const request of [
    new Array(20_001),
    deep,
    { source: { text: "x".repeat(16 * 1024 * 1024 + 1) }, products: ["symbols"] },
  ]) {
    await assert.rejects(
      instance.analyze(request),
      (error) => error.code === "input-limit-exceeded",
    );
  }
  assert.equal(FakeWorker.created.length, 0);
  instance.dispose();
});

test("public Worker client rejects accessors without cloning or invoking them", async () => {
  const instance = client();
  let getterCalls = 0;
  const request = { source: { text: "Text" }, products: ["html"] };
  Object.defineProperty(request, "resources", {
    enumerable: true,
    get() {
      getterCalls += 1;
      return {};
    },
  });
  const unsafeFirstClone = structuredClone(request);
  structuredClone({ payload: request });
  assert.equal(unsafeFirstClone.resources !== undefined, true);
  assert.equal(getterCalls, 2);
  getterCalls = 0;
  await assert.rejects(instance.analyze(request), (error) => {
    assert.equal(error.code, "invalid-request");
    assert.equal(error.message, "the analysis request must use plain data properties and supported values");
    return true;
  });
  assert.equal(getterCalls, 0);
  assert.equal(FakeWorker.created.length, 0);
  instance.dispose();
});

test("a second analysis is rejected without disturbing the active request", async () => {
  const instance = client();
  const first = instance.analyze({ source: { text: "first" }, products: ["html"] });
  await assert.rejects(
    instance.analyze({ source: { text: "second" }, products: ["html"] }),
    errorWithCode("analysis-in-progress"),
  );
  const worker = FakeWorker.created[0];
  const message = await dispatched(worker);
  worker.publish(result(message.requestId));
  await first;
  assert.equal(worker.terminated, false);
  instance.dispose();
});

test("a pre-aborted signal rejects with the common cancelled error", async () => {
  const controller = new AbortController();
  controller.abort();
  const instance = client();
  await assert.rejects(
    instance.analyze({ source: { text: "text" }, products: ["html"] }, { signal: controller.signal }),
    errorWithCode("cancelled"),
  );
  assert.equal(FakeWorker.created.length, 0);
  instance.dispose();
});

test("a request that cannot be cloned is invalid without terminating a worker", async () => {
  const instance = client();
  await assert.rejects(
    instance.analyze({
      source: { text: "text" },
      products: ["html"],
      invalid: () => {},
    }),
    errorWithCode("invalid-request"),
  );
  assert.equal(FakeWorker.created.length, 0);

  const next = instance.analyze({ source: { text: "next" }, products: ["html"] });
  const worker = FakeWorker.created[0];
  const message = await dispatched(worker);
  worker.publish(result(message.requestId));
  await next;
  assert.equal(worker.terminated, false);
  instance.dispose();
});

test("a DataCloneError from postMessage does not terminate the worker", async () => {
  class CloneFailureWorker extends FakeWorker {
    failed = false;
    postMessage(message) {
      if (message.type === "analyze" && !this.failed) {
        this.failed = true;
        throw new DOMException("cannot clone", "DataCloneError");
      }
      super.postMessage(message);
    }
  }
  const instance = client(CloneFailureWorker);
  await assert.rejects(
    instance.analyze({ source: { text: "first" }, products: ["html"] }),
    errorWithCode("invalid-request"),
  );
  const worker = FakeWorker.created[0];
  assert.equal(worker.terminated, false);

  const next = instance.analyze({ source: { text: "next" }, products: ["html"] });
  const message = await dispatched(worker);
  worker.publish(result(message.requestId));
  await next;
  assert.equal(FakeWorker.created.length, 1);
  instance.dispose();
});

test("Abort during initialization settles and permits a fresh worker", async () => {
  class SlowWorker extends FakeWorker { autoReady = false; }
  const controller = new AbortController();
  const instance = client(SlowWorker);
  const aborted = instance.analyze({ source: { text: "first" }, products: ["html"] }, { signal: controller.signal });
  const oldWorker = FakeWorker.created[0];
  controller.abort();
  await assert.rejects(aborted, errorWithCode("cancelled"));
  assert.equal(oldWorker.terminated, true);
  assert.equal(oldWorker.removed.length, 3);

  const next = instance.analyze({ source: { text: "next" }, products: ["html"] });
  const newWorker = FakeWorker.created[1];
  newWorker.publish({ protocolVersion: WORKER_PROTOCOL_VERSION, type: "ready" });
  const message = await dispatched(newWorker);
  newWorker.publish(result(message.requestId, { html: "fresh" }));
  assert.deepEqual(await next, { html: "fresh" });
  instance.dispose();
});

test("Abort during execution removes its listener and starts fresh next time", async () => {
  const controller = new AbortController();
  let added = 0;
  let removed = 0;
  const originalAdd = controller.signal.addEventListener.bind(controller.signal);
  const originalRemove = controller.signal.removeEventListener.bind(controller.signal);
  controller.signal.addEventListener = (...args) => { ++added; return originalAdd(...args); };
  controller.signal.removeEventListener = (...args) => { ++removed; return originalRemove(...args); };

  const instance = client();
  const analysis = instance.analyze({ source: { text: "first" }, products: ["html"] }, { signal: controller.signal });
  const oldWorker = FakeWorker.created[0];
  await dispatched(oldWorker);
  controller.abort();
  await assert.rejects(analysis, errorWithCode("cancelled"));
  assert.equal(oldWorker.terminated, true);
  assert.equal(added, 1);
  assert.equal(removed, 1);

  const next = instance.analyze({ source: { text: "next" }, products: ["html"] });
  const newWorker = FakeWorker.created[1];
  const message = await dispatched(newWorker);
  newWorker.publish(result(message.requestId));
  await next;
  instance.dispose();
});

test("ordinary WASM errors settle the Promise and reuse the worker", async () => {
  const instance = client();
  const first = instance.analyze({ source: { text: "bad" }, products: ["html"] });
  const worker = FakeWorker.created[0];
  const firstMessage = await dispatched(worker);
  worker.publish(error(firstMessage.requestId));
  await assert.rejects(first, errorWithCode("invalid-request"));
  assert.equal(worker.terminated, false);

  const second = instance.analyze({ source: { text: "good" }, products: ["html"] });
  const secondMessage = await dispatched(worker);
  assert.equal(secondMessage.requestId, firstMessage.requestId + 1);
  worker.publish(result(secondMessage.requestId));
  await second;
  assert.equal(FakeWorker.created.length, 1);
  instance.dispose();
});

test("initialization errors settle the Promise and start fresh next time", async () => {
  class SlowWorker extends FakeWorker { autoReady = false; }
  const instance = client(SlowWorker);
  const failed = instance.analyze({ source: { text: "first" }, products: ["html"] });
  const oldWorker = FakeWorker.created[0];
  oldWorker.publish({
    type: "initialization-error",
    error: { code: "worker-failed", message: "WASM initialization failed" },
  });
  await assert.rejects(failed, errorWithCode("worker-failed"));
  assert.equal(oldWorker.terminated, true);

  const next = instance.analyze({ source: { text: "next" }, products: ["html"] });
  const newWorker = FakeWorker.created[1];
  newWorker.publish({ protocolVersion: WORKER_PROTOCOL_VERSION, type: "ready" });
  const message = await dispatched(newWorker);
  newWorker.publish(result(message.requestId));
  await next;
  instance.dispose();
});

test("fatal responses discard the worker and the next request starts fresh", async () => {
  const instance = client();
  const first = instance.analyze({ source: { text: "trap" }, products: ["html"] });
  const oldWorker = FakeWorker.created[0];
  const message = await dispatched(oldWorker);
  oldWorker.publish({
    type: "fatal",
    requestId: message.requestId,
    error: { code: "wasm-trapped", message: "unreachable" },
  });
  await assert.rejects(first, errorWithCode("wasm-trapped"));
  assert.equal(oldWorker.terminated, true);

  const next = instance.analyze({ source: { text: "fresh" }, products: ["html"] });
  const newWorker = FakeWorker.created[1];
  const nextMessage = await dispatched(newWorker);
  newWorker.publish(result(nextMessage.requestId));
  await next;
  instance.dispose();
});

test("old worker events cannot settle a current request", async () => {
  const controller = new AbortController();
  const instance = client();
  const oldAnalysis = instance.analyze({ source: { text: "old" }, products: ["html"] }, { signal: controller.signal });
  const oldWorker = FakeWorker.created[0];
  const oldMessage = await dispatched(oldWorker);
  const staleListener = [...oldWorker.listeners.get("message")][0];
  controller.abort();
  await assert.rejects(oldAnalysis, errorWithCode("cancelled"));

  const current = instance.analyze({ source: { text: "current" }, products: ["html"] });
  const currentWorker = FakeWorker.created[1];
  const currentMessage = await dispatched(currentWorker);
  staleListener({ data: result(oldMessage.requestId, { html: "stale" }) });
  assert.equal(currentWorker.terminated, false);
  currentWorker.publish(result(currentMessage.requestId, { html: "current" }));
  assert.deepEqual(await current, { html: "current" });
  instance.dispose();
});

test("a mismatched requestId rejects and discards the current worker", async () => {
  const instance = client();
  const analysis = instance.analyze({ source: { text: "text" }, products: ["html"] });
  const worker = FakeWorker.created[0];
  const message = await dispatched(worker);
  worker.publish(result(message.requestId + 1));
  await assert.rejects(analysis, errorWithCode("worker-failed"));
  assert.equal(worker.terminated, true);
  instance.dispose();
});

test("an invalid or obsolete worker response settles and discards the worker", async () => {
  for (const response of [
    { type: "unknown", protocolVersion: WORKER_PROTOCOL_VERSION },
    { type: "ready", protocolVersion: WORKER_PROTOCOL_VERSION - 1 },
  ]) {
    const instance = client();
    const analysis = instance.analyze({ source: { text: "text" }, products: ["html"] });
    const worker = FakeWorker.created.at(-1);
    worker.publish(response);
    await assert.rejects(
      analysis,
      errorWithCode(response.type === "ready"
        ? "unsupported-worker-protocol"
        : "worker-failed"),
    );
    assert.equal(worker.terminated, true);
    assert.equal(worker.removed.length, 3);
    instance.dispose();
  }
});

test("initialization responses are rejected after analysis starts", async () => {
  for (const response of [
    { protocolVersion: WORKER_PROTOCOL_VERSION, type: "ready" },
    {
      type: "initialization-error",
      error: { code: "worker-failed", message: "late initialization failure" },
    },
  ]) {
    const instance = client();
    const analysis = instance.analyze({ source: { text: "text" }, products: ["html"] });
    const worker = FakeWorker.created.at(-1);
    await dispatched(worker);
    worker.publish(response);
    await assert.rejects(analysis, errorWithCode("worker-failed"));
    assert.equal(worker.terminated, true);
    instance.dispose();
  }
});

test("constructor, init postMessage, and worker errors settle the active Promise", async () => {
  const constructorFailure = client(class { constructor() { throw new Error("constructor failed"); } });
  await assert.rejects(constructorFailure.analyze({ source: { text: "text" }, products: ["html"] }), errorWithCode("worker-failed"));

  class PostMessageFailure extends FakeWorker { postMessage() { throw new Error("postMessage failed"); } }
  const postFailure = client(PostMessageFailure);
  await assert.rejects(postFailure.analyze({ source: { text: "text" }, products: ["html"] }), errorWithCode("worker-failed"));
  assert.equal(FakeWorker.created.at(-1).terminated, true);

  const workerFailure = client();
  const analysis = workerFailure.analyze({ source: { text: "text" }, products: ["html"] });
  const worker = FakeWorker.created.at(-1);
  await dispatched(worker);
  worker.fail();
  await assert.rejects(analysis, errorWithCode("worker-failed"));
  assert.equal(worker.terminated, true);
});

test("analyze postMessage and message decoding failures settle the active Promise", async () => {
  class AnalyzePostFailure extends FakeWorker {
    postMessage(message) {
      super.postMessage(message);
      if (message.type === "analyze") throw new Error("analyze postMessage failed");
    }
  }
  const postFailure = client(AnalyzePostFailure);
  await assert.rejects(postFailure.analyze({ source: { text: "text" }, products: ["html"] }), errorWithCode("worker-failed"));
  assert.equal(FakeWorker.created.at(-1).terminated, true);

  const decodingFailure = client();
  const analysis = decodingFailure.analyze({ source: { text: "text" }, products: ["html"] });
  const worker = FakeWorker.created.at(-1);
  await dispatched(worker);
  worker.messageFail();
  await assert.rejects(analysis, errorWithCode("worker-failed"));
  assert.equal(worker.terminated, true);
});

test("dispose settles the active Promise and removes all worker listeners", async () => {
  const instance = client();
  const analysis = instance.analyze({ source: { text: "text" }, products: ["html"] });
  const worker = FakeWorker.created[0];
  instance.dispose();
  await assert.rejects(analysis, errorWithCode("disposed"));
  assert.equal(worker.terminated, true);
  assert.equal(worker.removed.length, 3);
  await assert.rejects(instance.analyze({ source: { text: "again" }, products: ["html"] }), errorWithCode("disposed"));
});

test("SSR import and client construction remain lazy", async () => {
  const originalWorker = globalThis.Worker;
  try {
    globalThis.Worker = undefined;
    const imported = await import(`./index.mjs?ssr=${Date.now()}`);
    const instance = new imported.AdocWeaveClient({
      workerUrl: "worker.mjs", moduleUrl: "wasm.js", wasmUrl: "wasm.wasm",
    });
    await assert.rejects(instance.analyze({ source: { text: "text" }, products: ["html"] }), errorWithCode("worker-failed"));
  } finally {
    globalThis.Worker = originalWorker;
  }
});

test("public lifecycle guard accepts only lifecycle error codes", () => {
  for (const code of [
    "cancelled",
    "analysis-in-progress",
    "disposed",
    "unsupported-worker-protocol",
    "wasm-trapped",
    "worker-failed",
  ]) {
    assert.equal(isAdocWeaveLifecycleError(
      new AdocWeaveError({ code, message: code }),
    ), true);
  }
  for (const code of [
    "invalid-request",
    "invalid-config",
    "input-limit-exceeded",
    "output-limit-exceeded",
    "analysis-failed",
  ]) {
    assert.equal(isAdocWeaveLifecycleError(
      new AdocWeaveError({ code, message: code }),
    ), false);
  }
  assert.equal(isAdocWeaveLifecycleError(new Error("worker failed")), false);
});

function errorWithCode(code) {
  return (value) => value instanceof AdocWeaveError && value.code === code;
}
