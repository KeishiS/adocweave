import assert from "node:assert/strict";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { Worker } from "node:worker_threads";

import { PROTOCOL_SCHEMA_VERSION, WORKER_PROTOCOL_VERSION } from "./worker-protocol.mjs";
import { checkConfig, checkDiagnostics, checkHtmlOptions, portableExample } from "./check-diagnostics.mjs";
import { createDirectAnalyzer } from "./direct.mjs";
import { articleRequest, renderArticle } from "./example/article.mjs";
import { analysisPayload } from "./analysis.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const repositoryRoot = resolve(here, "../..");
const require = createRequire(import.meta.url);
const wasmModule = resolve(
  repositoryRoot,
  "target/adocweave-wasm-node/adocweave_wasm.js",
);
const wasm = require(wasmModule);

test("generated wasm-bindgen module comes from the repository target directory", () => {
  assert.equal(resolve(repositoryRoot, "packages/wasm"), here);
  assert.equal(
    wasmModule,
    resolve(repositoryRoot, "target/adocweave-wasm-node/adocweave_wasm.js"),
  );
});

function wasmError(operation) {
  try {
    operation();
  } catch (error) {
    assert.equal(typeof error, "object");
    assert.equal(typeof error.code, "string");
    assert.equal(typeof error.message, "string");
    return error;
  }
  assert.fail("WASM request unexpectedly succeeded");
}

test("generated wasm-bindgen accepts the public request and returns selected products", () => {
  assert.deepEqual(Object.keys(wasm).sort(), ["analyze", "parseConfig", "protocolSchemaVersion"]);
  assert.equal(wasm.protocolSchemaVersion(), PROTOCOL_SCHEMA_VERSION);

  const response = wasm.analyze({
    source: { text: "= Title\n\nText" },
    products: ["html", "symbols", "document"],
  });
  assert.deepEqual(Object.keys(response).sort(), ["document", "html", "symbols"]);
  assert.match(response.html, /<h1[^>]*>Title<\/h1>/u);
  assert.equal(response.symbols[0].name, "Title");
  assert.equal(response.document.title.text, "Title");
});

test("HTML and analysis diagnostics share rule settings and a single limit", async () => {
  await checkDiagnostics(wasm.analyze);
});

test("HTML options preserve checklist states, CJK line breaks and diagnostic ranges", async () => {
  await checkHtmlOptions(wasm.analyze);
});

test("portable settings survive validation, overrides and failed requests", async () => {
  await checkConfig(wasm);
});

test("configuration text is valid Unicode and limited by UTF-8 bytes", () => {
  const json = '{"schemaVersion":3,"project":{"attributes":{"test":{"value":"語"}}}}';
  const limit = 1_048_576;
  const text = json + " ".repeat(limit - Buffer.byteLength(json));
  assert.deepEqual(wasm.parseConfig(text), { settings: {}, projectOnly: ["project.attributes"] });
  assert.equal(wasmError(() => wasm.parseConfig(text + " ")).code, "input-limit-exceeded");
  assert.equal(wasmError(() => wasm.parseConfig(json.replace("語", "\ud800"))).code, "invalid-config");
});

test("generated wasm-bindgen rejects unknown fields and invalid product values", () => {
  for (const request of [
    { source: { text: "Text", unknown: true }, products: ["html"] },
    { source: { text: "Text" }, products: ["html"], unknown: true },
    { source: { text: "Text" }, products: [] },
    { source: { text: "Text" }, products: ["hmtl"] },
    { source: { text: "Text" }, products: [{ html: undefined }] },
    { source: { text: "Text" }, products: ["html", "html"] },
    { source: { text: "Text" }, products: ["syntax", "canonicalAst"] },
    { source: { text: "Text" }, products: { html: true } },
    { source: { text: "Text", syntaxMode: "strict" }, products: ["html"] },
    { source: { text: "Text", id: null }, products: ["html"] },
    { source: { text: "Text" }, products: ["html"], policy: { sectionHeadingLevel: "h3" } },
    { source: { text: "Text" }, products: ["html"], policy: { renderDocumentTitle: null } },
    { source: { text: "Text" }, products: ["html"], resources: { safeMode: "secure" } },
    { source: { text: "Text" }, products: ["html"], resources: { unknown: true } },
  ]) {
    assert.equal(wasmError(() => wasm.analyze(request)).code, "invalid-request");
  }
});

test("generated wasm-bindgen rejects unknown fields in every request object", () => {
  const unknown = { unknown: true };
  const failedReference = {
    sourceStart: 0,
    sourceEnd: 1,
    outcome: { status: "failed", kind: "missing-target" },
  };
  const resolvedReference = {
    sourceStart: 0,
    sourceEnd: 1,
    outcome: { status: "resolved", href: "https://example.test", notices: [] },
  };
  const failedAsset = {
    sourceStart: 0,
    sourceEnd: 1,
    outcome: { status: "failed", kind: "missing" },
  };
  const resolvedAsset = {
    sourceStart: 0,
    sourceEnd: 1,
    outcome: { status: "resolved", href: "https://example.test/image.png", mediaType: "image/png" },
  };
  const failedCitation = {
    sourceStart: 0,
    sourceEnd: 1,
    outcome: { status: "failed", kind: "missing-target" },
  };
  const resolvedCitation = {
    sourceStart: 0,
    sourceEnd: 1,
    outcome: { status: "resolved", segments: [{ text: "citation" }] },
  };
  const request = { source: { text: "Text" }, products: ["html"] };
  const policy = options => ({ ...request, policy: options });
  const resources = options => ({ ...request, resources: options });
  const cases = [
    ["AnalyzeRequest", { ...request, ...unknown }],
    ["SourceInput", { ...request, source: { text: "Text", ...unknown } }],
    ["Settings", { ...request, settings: unknown }],
    ["Overrides", { ...request, overrides: unknown }],
    ["LintSettings", { ...request, settings: { lint: unknown } }],
    ["RuleSettings", { ...request, settings: { lint: { rules: { "macro-boundary": unknown } } } }],
    ["HtmlSettings", { ...request, settings: { html: unknown } }],
    ["Policy", policy(unknown)],
    ["AuthoredUrlOptions", policy({ authoredUrls: unknown })],
    ["ActiveUrlOptions", policy({ activeUrls: unknown })],
    ["ExternalLinkOptions", policy({ externalLinks: unknown })],
    ["SourceLanguageOptions", policy({ sourceLanguages: unknown })],
    ["ResourceCapabilities", policy({ resourceCapabilities: unknown })],
    ["Stylesheet.external", policy({ stylesheets: [{ kind: "external", url: "https://example.test/a.css", ...unknown }] })],
    ["Stylesheet.inline", policy({ stylesheets: [{ kind: "inline", css: "", ...unknown }] })],
    ["ResourceInput", resources({ ...unknown })],
    ["ResolvedReference", resources({ references: [{ ...failedReference, ...unknown }] })],
    ["ReferenceOutcome.resolved", resources({ references: [{ ...resolvedReference, outcome: { ...resolvedReference.outcome, ...unknown } }] })],
    ["ReferenceOutcome.failed", resources({ references: [{ ...failedReference, outcome: { ...failedReference.outcome, ...unknown } }] })],
    ["ResolvedResource", resources({ assets: [{ ...failedAsset, ...unknown }] })],
    ["ResourceOutcome.resolved", resources({ assets: [{ ...resolvedAsset, outcome: { ...resolvedAsset.outcome, ...unknown } }] })],
    ["ResourceOutcome.failed", resources({ assets: [{ ...failedAsset, outcome: { ...failedAsset.outcome, ...unknown } }] })],
    ["ResolvedCitation", resources({ citations: [{ ...failedCitation, ...unknown }] })],
    ["CitationOutcome.resolved", resources({ citations: [{ ...resolvedCitation, outcome: { ...resolvedCitation.outcome, ...unknown } }] })],
    ["CitationOutcome.failed", resources({ citations: [{ ...failedCitation, outcome: { ...failedCitation.outcome, ...unknown } }] })],
    ["CitationSegment", resources({ citations: [{ ...resolvedCitation, outcome: { ...resolvedCitation.outcome, segments: [{ text: "citation", ...unknown }] } }] })],
    ["GeneratedBibliography", resources({ bibliography: { title: "References", entries: [], ...unknown } })],
    ["GeneratedBibliographyEntry", resources({ bibliography: { title: "References", entries: [{ citationKey: "key", text: "entry", ...unknown }] } })],
  ];
  for (const [name, value] of cases) {
    assert.equal(wasmError(() => wasm.analyze(value)).code, "invalid-request", name);
  }
});

test("generated wasm-bindgen rejects oversized values hidden under unknown fields", () => {
  const unknown = {
    ignoredItems: Array.from({ length: 10_001 }, () => "x"),
    ignoredText: "x".repeat(10 * 1024 * 1024 + 1),
  };
  const request = {
    source: { text: "Text" },
    products: ["symbols"],
    resources: {
      references: [{
        sourceStart: 0,
        sourceEnd: 1,
        outcome: { status: "failed", kind: "missing-target" },
        ...unknown,
      }],
    },
  };
  assert.equal(wasmError(() => wasm.analyze(request)).code, "invalid-request");
});

test("generated wasm-bindgen rejects JavaScript-only invalid values", () => {
  for (const text of [Number.NaN, Number.POSITIVE_INFINITY, () => "Text", Symbol("Text")]) {
    assert.equal(wasmError(() => wasm.analyze({
      source: { text }, products: ["html"],
    })).code, "invalid-request");
  }
  const cyclic = { source: { text: "Text" }, products: ["html"] };
  cyclic.resources = cyclic;
  assert.equal(wasmError(() => wasm.analyze(cyclic)).code, "invalid-request");
});

test("configuration objects accept omission but reject explicit undefined for individual settings", () => {
  const request = { source: { text: "Text" }, products: ["html"] };
  assert.deepEqual(wasm.analyze({ ...request, settings: undefined, overrides: undefined }), wasm.analyze(request));
  for (const invalid of [
    { settings: { html: { roles: undefined } } },
    { overrides: { lint: { rules: { "macro-boundary": { enabled: undefined } } } } },
  ]) {
    assert.equal(wasmError(() => wasm.analyze({ ...request, ...invalid })).code, "invalid-request");
  }
});

test("generated wasm-bindgen preserves undefined as omission and rejects null", () => {
  const response = wasm.analyze({
    source: { text: "Text", id: undefined, attributes: undefined },
    products: ["html", "diagnostics"],
    policy: { protectedAttributes: undefined },
    resources: { bibliography: null },
  });
  assert.equal(typeof response.html, "string");
  assert.equal(typeof wasm.analyze({
    source: { text: "Text", attributes: { set: "value", unset: null } },
    products: ["diagnostics"],
    policy: { protectedAttributes: { locked: null } },
  }).diagnostics, "object");
  assert.equal(wasmError(() => wasm.analyze({
    source: { text: "Text" }, products: ["html"], resources: null,
  })).code, "invalid-request");
  for (const request of [
    {
      source: { text: "Text", attributes: { invalid: undefined } },
      products: ["html"],
    },
    {
      source: { text: "Text" },
      products: ["diagnostics"],
      policy: { protectedAttributes: { invalid: undefined } },
    },
  ]) {
    assert.equal(wasmError(() => wasm.analyze(request)).code, "invalid-request");
  }
});

test("generated wasm-bindgen applies null protected attributes", () => {
  const diagnostics = wasm.analyze({
    source: { text: ":locked: changed\n" },
    products: ["diagnostics"],
    policy: { protectedAttributes: { locked: null } },
  }).diagnostics;
  assert.equal(diagnostics.some(({ code }) => code === "protected-attribute"), true);
});

test("generated wasm-bindgen aligns omitted render defaults with optional TypeScript fields", () => {
  const base = { source: { text: "Text" }, products: ["html"] };
  const resolvedAsset = (outcome) => ({
    sourceStart: 0, sourceEnd: 1, outcome,
  });
  for (const outcome of [
    { status: "resolved", href: "https://example.test", notices: [] },
    { status: "resolved", href: "https://example.test", notices: undefined },
    { status: "resolved", href: "https://example.test" },
  ]) {
    assert.equal(typeof wasm.analyze({
      ...base, resources: { references: [resolvedAsset(outcome)] },
    }).html, "string");
  }
  for (const byteLength of [undefined, 42]) {
    const outcome = {
      status: "resolved",
      href: "https://example.test/image.png",
      mediaType: "image/png",
      ...(byteLength === undefined ? {} : { byteLength }),
    };
    assert.equal(typeof wasm.analyze({
      ...base, resources: { assets: [resolvedAsset(outcome)] },
    }).html, "string");
  }
  assert.equal(typeof wasm.analyze({
    ...base,
    resources: {
      citations: [resolvedAsset({ status: "resolved" })],
      bibliography: { title: "References" },
    },
  }).html, "string");
  for (const resources of [
    {
      citations: [resolvedAsset({ status: "resolved", segments: undefined })],
    },
    {
      bibliography: { title: "References", entries: undefined },
    },
  ]) {
    assert.equal(typeof wasm.analyze({ ...base, resources }).html, "string");
  }

  const invalidResources = [
    { references: [resolvedAsset({ status: "resolved", href: "https://example.test", displayText: null })] },
    { references: [resolvedAsset({ status: "resolved", href: "https://example.test", notices: null })] },
    { assets: [resolvedAsset({ status: "resolved", href: "https://example.test/a", mediaType: "text/plain", byteLength: null })] },
    { assets: [resolvedAsset({ status: "resolved", href: "https://example.test/a", mediaType: "text/plain", byteLength: 42n })] },
    { citations: [resolvedAsset({ status: "resolved", segments: null })] },
    { citations: [resolvedAsset({ status: "resolved", segments: [{ text: "citation", anchor: null }] })] },
    { bibliography: { title: "References", entries: null } },
    { bibliography: { title: "References", entries: [{ citationKey: "key", text: "entry", label: null }] } },
    { bibliography: { title: "References", entries: [{ citationKey: "key", text: "entry", number: null }] } },
  ];
  for (const resources of invalidResources) {
    assert.equal(wasmError(() => wasm.analyze({ ...base, resources })).code, "invalid-request");
  }
});

test("generated wasm-bindgen accepts only plain data objects and arrays", () => {
  const valid = { source: { text: "Text" }, products: ["symbols"] };
  for (const value of [
    new Date(0),
    new Map(),
    new Set(),
    new Uint8Array(0),
    new Uint8Array([1]),
  ]) {
    assert.equal(wasmError(() => wasm.analyze({ ...valid, resources: value })).code, "invalid-request");
  }

  let getterCalls = 0;
  const accessor = { ...valid };
  Object.defineProperty(accessor, "resources", {
    enumerable: true,
    get() {
      getterCalls += 1;
      throw new Error("getter must not run");
    },
  });
  assert.equal(wasmError(() => wasm.analyze(accessor)).code, "invalid-request");
  assert.equal(getterCalls, 0);

  const nullPrototypeRequest = Object.assign(Object.create(null), {
    source: Object.assign(Object.create(null), { text: "Text" }),
    products: ["symbols"],
  });
  assert.deepEqual(wasm.analyze(nullPrototypeRequest).symbols, []);

  const symbolProperty = { ...valid };
  symbolProperty[Symbol("unknown")] = true;
  assert.equal(wasmError(() => wasm.analyze(symbolProperty)).code, "invalid-request");
  const customArray = [];
  customArray.extra = true;
  assert.equal(wasmError(() => wasm.analyze({
    ...valid, resources: { references: customArray },
  })).code, "invalid-request");
});

test("public validation rejects accessors before the actual WASM boundary", () => {
  let getterCalls = 0;
  const request = { source: { text: "Text" }, products: ["symbols"] };
  Object.defineProperty(request, "resources", {
    enumerable: true,
    get() {
      getterCalls += 1;
      return {};
    },
  });
  assert.equal(wasmError(() => wasm.analyze(request)).code, "invalid-request");
  assert.equal(getterCalls, 0);
  assert.throws(
    () => wasm.analyze(analysisPayload(request)),
    (error) => error.code === "invalid-request",
  );
  assert.equal(getterCalls, 0);
});

test("generated wasm-bindgen catches every reflection failure as invalid-request", () => {
  const request = { source: { text: "Text" }, products: ["symbols"] };
  const revoked = Proxy.revocable(request, {});
  revoked.revoke();
  const cases = [
    new Proxy(request, { ownKeys() { throw new Error("ownKeys failed"); } }),
    new Proxy(request, { getPrototypeOf() { throw new Error("getPrototypeOf failed"); } }),
    new Proxy(request, {
      getOwnPropertyDescriptor() { throw new Error("getOwnPropertyDescriptor failed"); },
    }),
    revoked.proxy,
  ];
  for (const value of cases) {
    const error = wasmError(() => wasm.analyze(value));
    assert.equal(error.code, "invalid-request");
    assert.equal(error.constructor, Object);
  }
});

test("generated wasm-bindgen snapshots descriptor values without a second Proxy read", () => {
  const request = { source: { text: "Text" }, products: ["symbols"] };
  let reads = 0;
  const changing = new Proxy(request, {
    get(target, key, receiver) {
      if (key === "source") {
        reads += 1;
        return reads === 1 ? target.source : { text: Symbol("changed") };
      }
      return Reflect.get(target, key, receiver);
    },
  });
  assert.deepEqual(wasm.analyze(changing).symbols, []);
  assert.equal(reads, 0);
});

test("public snapshot fixes a nested value before a later Proxy descriptor mutates it", () => {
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
  assert.deepEqual(wasm.analyze(analysisPayload(request)).symbols, []);
  assert.equal(getterCalls, 0);
});

test("generated wasm-bindgen creates snapshots without inherited setters", () => {
  const request = { source: { text: "Text" }, products: ["symbols"] };
  const names = ["source", "value", "writable", "enumerable", "configurable", "get", "set"];
  let setterCalls = 0;
  for (const name of names) {
    const previous = Object.getOwnPropertyDescriptor(Object.prototype, name);
    try {
      Object.defineProperty(Object.prototype, name, {
        configurable: true,
        set() {
          setterCalls += 1;
          throw new Error("inherited setter must not run");
        },
      });
      assert.deepEqual(wasm.analyze(analysisPayload(request)).symbols, []);
    } finally {
      if (previous === undefined) delete Object.prototype[name];
      else Object.defineProperty(Object.prototype, name, previous);
    }
  }
  assert.equal(setterCalls, 0);
});

test("generated wasm-bindgen rejects prototype-like unknown fields without changing identity", () => {
  const request = JSON.parse(
    '{"source":{"text":"Text"},"products":["symbols"],"__proto__":{"large":"value"}}',
  );
  assert.equal(Object.hasOwn(request, "__proto__"), true);
  assert.equal(wasmError(() => wasm.analyze(request)).code, "invalid-request");
});

test("generated wasm-bindgen applies boundary limits before sparse arrays and strings are copied", () => {
  const sparse = new Array(20_001);
  assert.equal(wasmError(() => wasm.analyze({
    source: { text: "Text" },
    products: ["symbols"],
    resources: { references: sparse },
  })).code, "input-limit-exceeded");

  const oversized = "x".repeat(16 * 1024 * 1024 + 1);
  assert.equal(wasmError(() => wasm.analyze({
    source: { text: oversized }, products: ["symbols"],
  })).code, "input-limit-exceeded");

  const tooManyProperties = {};
  for (let index = 0; index < 20_001; index += 1) tooManyProperties[`key${index}`] = true;
  assert.equal(wasmError(() => wasm.analyze({
    source: { text: "Text" }, products: ["symbols"], unknown: tooManyProperties,
  })).code, "input-limit-exceeded");
});

test("reflection errors do not stop a Worker using the same WASM instance", async (t) => {
  const worker = new Worker(`
    const { parentPort, workerData } = require("node:worker_threads");
    const wasm = require(workerData.wasmModule);
    parentPort.on("message", ({ requestId, kind, payload }) => {
      const rssBefore = process.memoryUsage().rss;
      let request = payload;
      if (kind === "ownKeysProxy") {
        request = new Proxy(payload, { ownKeys() { throw new Error("ownKeys failed"); } });
      } else if (kind === "hugeUnknownKey") {
        request = { source: { text: "Text" }, products: ["symbols"] };
        request["x".repeat(16 * 1024 * 1024)] = true;
      } else if (kind === "changingProxy") {
        let reads = 0;
        request = new Proxy(payload, {
          get(target, key, receiver) {
            if (key === "source") {
              reads += 1;
              return reads === 1 ? target.source : { text: Symbol("changed") };
            }
            return Reflect.get(target, key, receiver);
          },
        });
      }
      try {
        parentPort.postMessage({
          requestId, ok: true, value: wasm.analyze(request), rssDelta: process.memoryUsage().rss - rssBefore,
        });
      } catch (error) {
        parentPort.postMessage({
          requestId,
          ok: false,
          error: { code: error?.code, message: error?.message },
          rssDelta: process.memoryUsage().rss - rssBefore,
        });
      }
    });
  `, { eval: true, workerData: { wasmModule } });
  t.after(() => worker.terminate());
  let nextRequestId = 0;
  const run = (kind, payload) => new Promise((resolveResponse, rejectResponse) => {
    const requestId = nextRequestId += 1;
    const onMessage = (response) => {
      if (response.requestId !== requestId) return;
      worker.off("error", onError);
      resolveResponse(response);
    };
    const onError = (error) => {
      worker.off("message", onMessage);
      rejectResponse(error);
    };
    worker.once("message", onMessage);
    worker.once("error", onError);
    worker.postMessage({ requestId, kind, payload });
  });

  const invalid = await run("ownKeysProxy", {
    source: { text: "Text" }, products: ["symbols"],
  });
  assert.equal(invalid.ok, false);
  assert.equal(invalid.error.code, "invalid-request");
  const hugeKey = await run("hugeUnknownKey");
  assert.equal(hugeKey.ok, false);
  assert.equal(hugeKey.error.code, "input-limit-exceeded");
  assert.ok(hugeKey.error.message.length < 256);
  assert.ok(hugeKey.rssDelta < 128 * 1024 * 1024);
  const changing = await run("changingProxy", {
    source: { text: "Text" }, products: ["symbols"],
  });
  assert.equal(changing.ok, true);
  assert.deepEqual(changing.value.symbols, []);
  const valid = await run("plain", {
    source: { text: "Text" }, products: ["symbols"],
  });
  assert.equal(valid.ok, true);
  assert.deepEqual(valid.value.symbols, []);
});

test("generated wasm-bindgen reports UTF-8 byte ranges", () => {
  const response = wasm.analyze({
    source: { text: "= 文書\n" },
    products: ["symbols"],
  });
  assert.equal(response.symbols[0].range.end, 9);
});

test("generated wasm-bindgen enforces external input limits and range conflicts", () => {
  const documents = Object.fromEntries(
    Array.from({ length: 10_001 }, (_, index) => [`${index}.adoc`, ""]),
  );
  assert.equal(wasmError(() => wasm.analyze({
    source: { text: "Text" },
    products: ["symbols"],
    resources: { documents },
  })).code, "input-limit-exceeded");

  const failed = {
    sourceStart: 0,
    sourceEnd: 4,
    outcome: { status: "failed", kind: "missing-target" },
  };
  assert.equal(wasmError(() => wasm.analyze({
    source: { text: "Text" },
    products: ["symbols"],
    resources: { references: [failed, failed] },
  })).code, "invalid-request");
});

test("manual bibliography labels opt in without changing the document catalog", () => {
  const text = readFileSync(resolve(repositoryRoot, "fixtures/macros/bibliography-labels.adoc"), "utf8");
  const render = html => wasm.analyze({ source: { text }, products: ["html", "document"], settings: { html } });
  const original = render({});
  const labeled = render({ bibliographyLabels: true });
  assert.deepEqual(render({ bibliographyLabels: false }), original);
  assert.deepEqual(labeled.document, original.document);
  assert.match(original.html, /class="bibliography-anchor"><\/span>/u);
  assert.match(labeled.html, /class="bibliography-anchor">\[47\]<\/span>/u);
  assert.match(labeled.html, />\[47\]<\/a>/u);
});

test("attribute names survive the JavaScript boundary", () => {
  const { headerAttributes, finalAttributes } = wasm.analyze({
    source: { text: ":__proto__: keep\n:constructor: original\n\nText\n\n:constructor: changed\n" },
    products: ["headerAttributes", "finalAttributes"],
  });
  assert.equal(new Map(headerAttributes).get("__proto__"), "keep");
  assert.equal(new Map(headerAttributes).get("constructor"), "original");
  assert.equal(new Map(finalAttributes).get("constructor"), "changed");
});

test("the static article works through both direct and Worker entry points", { timeout: 30_000 }, async (t) => {
  const web = new URL("../../target/adocweave-wasm/", import.meta.url);
  const moduleUrl = new URL("adocweave_wasm.js", web);
  const wasmUrl = new URL("adocweave_wasm_bg.wasm", web);
  const direct = await createDirectAnalyzer({ moduleUrl, wasmUrl });
  const result = direct.analyze(articleRequest);

  // Supply a browser-style Worker transport over Node's worker_threads.
  const worker = new Worker(`
    const { parentPort, workerData } = require("node:worker_threads");
    globalThis.self = {
      postMessage: (message) => parentPort.postMessage(message),
      close: () => parentPort.close(),
    };
    import(workerData).then(() => {
      parentPort.on("message", (data) => self.onmessage({ data }));
    });
  `, { eval: true, workerData: new URL("./worker.mjs", import.meta.url).href });
  t.after(() => worker.terminate());
  worker.postMessage({
    type: "init",
    protocolVersion: WORKER_PROTOCOL_VERSION,
    moduleUrl: moduleUrl.href,
    wasmUrl: "data:application/wasm;base64," + readFileSync(wasmUrl, "base64"),
  });
  const [ready] = await once(worker, "message");
  assert.equal(ready.type, "ready", ready.error?.message);
  const legacy = { source: articleRequest.source, products: { html: true, diagnostics: true } };
  assert.throws(() => direct.analyze(legacy), { code: "invalid-request" });
  worker.postMessage({ type: "analyze", requestId: 0, payload: legacy });
  const [rejected] = await once(worker, "message");
  assert.equal(rejected.type, "error");
  assert.equal(rejected.error.code, "invalid-request");

  worker.postMessage({ type: "analyze", requestId: 1, payload: articleRequest });
  const [reply] = await once(worker, "message");
  assert.equal(reply.type, "result", reply.error?.message);
  assert.deepEqual(reply.result, result);

  const { config, source } = portableExample();
  const parsed = direct.parseConfig(config);
  worker.postMessage({ type: "parseConfig", requestId: 2, payload: config });
  const [configured] = await once(worker, "message");
  assert.deepEqual(configured, { type: "result", requestId: 2, result: parsed });
  const request = { source, products: ["html", "diagnostics"] };
  worker.postMessage({ type: "analyze", requestId: 3, payload: { ...request, settings: parsed.settings } });
  const [rendered] = await once(worker, "message");
  assert.equal(rendered.type, "result", rendered.error?.message);
  assert.deepEqual(rendered.result, direct.analyze({ ...request, settings: configured.result.settings }));

  const page = renderArticle(result);
  assert.equal(page.match(/<h1\b/gu)?.length, 1);
  assert.match(page, /<p>diary<\/p>/u);
  assert.doesNotMatch(page, /Some Author|2026-01-01/u);
  for (const id of ["first", "second"]) {
    assert.ok(page.includes(`<h2 id="${id}">本の <strong>感想</strong></h2>`));
    assert.ok(page.includes(`<a href="#${id}">本の 感想</a>`));
    assert.equal(page.split(`href="#${id}"`).length - 1, 2);
  }
  assert.match(page, /class="footnote-ref"/u);
  assert.match(page, /class="footnote-backref"/u);
  const ids = [...page.matchAll(/ id="([^"]+)"/gu)].map((match) => match[1]);
  for (const [, id] of page.matchAll(/ href="#([^"]+)"/gu)) {
    assert.equal(ids.filter((candidate) => candidate === id).length, 1, id);
  }

  const defaults = direct.analyze({ source: articleRequest.source, products: ["html"] });
  assert.match(defaults.html, /<h1 class="document-title"/u);
  assert.match(defaults.html, /<h1 id="first">/u);
  assert.match(defaults.html, /Some Author/u);
});
