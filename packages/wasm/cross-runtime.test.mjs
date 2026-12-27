import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { analysisPayload } from "./analysis.mjs";
import { portableExample } from "./check-diagnostics.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const require = createRequire(import.meta.url);
const wasm = require(resolve(root, "target/adocweave-wasm-node/adocweave_wasm.js"));
const debug = resolve(process.env.CARGO_TARGET_DIR ?? resolve(root, "target"), "debug");
const native = resolve(debug, "adocweave-conformance-native");

test("conformance artifacts come from the repository target directory", () => {
  assert.equal(resolve(root, "packages/wasm"), here);
  assert.equal(native, resolve(process.env.CARGO_TARGET_DIR ?? resolve(root, "target"), "debug/adocweave-conformance-native"));
});

const cases = [
  {
    name: "文書タイトルがない場合の節内属性",
    request: {
      source: { text: "== Intro\n\n:late: body\n\nText" },
      products: ["headerAttributes", "finalAttributes"],
    },
  },
  {
    name: "コメントを除いたverseの改行とタイトル",
    request: {
      source: {
        text: "[verse]\n____\n.Stanza *title*\nLine *one*\nLine two\n\n////\nComment\n////\n____\n",
        id: "verse-comment.adoc",
      },
      products: ["html", "diagnostics"],
    },
  },
  {
    name: "リストを含むverseのタイトルと本文内の参照",
    request: {
      source: {
        text: "[verse]\n____\n.Stanza *title*\nLine *bold* footnote:[Note]\n\n* item\n____\n",
        id: "verse.adoc",
      },
      products: ["html", "document", "diagnostics"],
    },
  },
  {
    name: "ブロックタイトルの描画とコメント内の副作用の除外",
    request: {
      source: {
        text: ".Hidden footnote:[Secret] {counter:n}\n////\nComment\n////\n\n[#target]\n.Paragraph *title* footnote:[Note]\nCounter {counter:n}.\n\n.List <<target>>\n* Item\n\n.Source _title_\n[source,rust]\n----\nfn main() {}\n----\n",
        id: "titles.adoc",
      },
      products: ["html", "document", "diagnostics", "resourceQueries"],
    },
  },
  {
    name: "要求した全product",
    request: {
      source: { text: "= Title\n\n== Section\n\nText *strong*.\n", id: "main.adoc" },
      products: [
        "syntax", "html", "attributeOccurrences", "attributeQueries", "resourceQueries",
        "diagnostics", "symbols", "document", "headerAttributes", "finalAttributes",
      ],
    },
  },
  {
    name: "数式の明示記法と位置属性",
    request: {
      source: {
        text: ":stem: tex\n\n式 stem:[{x}] asciimath:[sqrt x]\n\n:stem!:\n\n[stem#energy]\n++++\nx < y\n++++\n",
        id: "math.adoc",
      },
      products: ["html", "document", "diagnostics"],
    },
  },
  {
    name: "include文書",
    request: {
      source: { text: "include::part.adoc[]", id: "main.adoc" },
      products: ["html", "attributeQueries"],
      resources: { documents: { "part.adoc": "== Included\n" } },
    },
  },
  {
    name: "不正な要求",
    request: { source: { text: "Text" }, products: { html: false } },
  },
  {
    name: "入れ子の未知項目を持つ要求",
    request: {
      source: { text: "Text" },
      products: ["symbols"],
      resources: {
        references: [{
          sourceStart: 0,
          sourceEnd: 1,
          outcome: { status: "failed", kind: "missing-target" },
          unknown: Array.from({ length: 10_001 }, () => "ignored"),
        }],
      },
    },
  },
  {
    name: "prototype名の未知項目を持つ要求",
    request: JSON.parse(
      '{"source":{"text":"Text"},"products":["symbols"],"__proto__":{"value":1}}',
    ),
  },
  {
    name: "省略可能なrender入力を省略した要求",
    request: {
      source: { text: "Text" },
      products: ["html"],
      resources: {
        references: [{
          sourceStart: 0,
          sourceEnd: 1,
          outcome: { status: "resolved", href: "https://example.test" },
        }],
        assets: [{
          sourceStart: 1,
          sourceEnd: 2,
          outcome: {
            status: "resolved",
            href: "https://example.test/a",
            mediaType: "text/plain",
            byteLength: 42,
          },
        }],
      },
    },
  },
  {
    name: "省略専用のrender入力へnullを指定した要求",
    request: {
      source: { text: "Text" },
      products: ["html"],
      resources: {
        assets: [{
          sourceStart: 0,
          sourceEnd: 1,
          outcome: {
            status: "resolved",
            href: "https://example.test/a",
            mediaType: "text/plain",
            byteLength: null,
          },
        }],
      },
    },
  },
  {
    name: "bibliographyを明示的に解除した要求",
    request: {
      source: { text: "Text" },
      products: ["html"],
      resources: { bibliography: null },
    },
  },
  {
    name: "属性の文字列とnullを指定した要求",
    request: {
      source: {
        text: ":locked: changed\n",
        attributes: { set: "value", unset: null },
      },
      products: ["diagnostics"],
      policy: { protectedAttributes: { locked: null, set: "value" } },
    },
  },
];

function nativeResult(request) {
  const run = spawnSync(native, [], {
    cwd: root,
    input: `${JSON.stringify(request)}\n`,
    encoding: "utf8",
  });
  assert.equal(run.status, 0, run.stderr);
  return JSON.parse(run.stdout);
}

function wasmResult(request) {
  try {
    return { ok: true, value: wasm.analyzeSnapshot(analysisPayload(request)) };
  } catch (error) {
    return { ok: false, error };
  }
}

for (const { name, request } of cases) {
  test(`nativeとWASMで${name}が一致する`, () => {
    const actual = wasmResult(request);
    const expected = nativeResult(request);
    assert.equal(actual.ok, expected.ok);
    if (actual.ok) assert.deepEqual(actual.value, expected.value);
    else assert.equal(actual.error.code, expected.error.code);
  });
}

test("the CLI and WebAssembly apply the same portable settings to the same manuscript", () => {
  const cwd = resolve(root, "fixtures/config/portable");
  const run = (...args) => spawnSync(resolve(debug, "adocweave"), [...args, "manual.adoc"], {
    cwd, encoding: "utf8",
  });
  const { config, source } = portableExample();
  const { settings } = wasm.parseConfig(config);
  const request = { source, settings, products: ["html", "diagnostics"] };
  const result = wasm.analyzeSnapshot(analysisPayload(request));
  assert.deepEqual(nativeResult(request), { ok: true, value: result });
  const converted = run("convert");
  assert.equal(converted.status, 0, converted.stderr);
  assert.equal(converted.stdout, result.html);
  const checked = run("check", "--format", "json");
  assert.equal(checked.status, 1, checked.stderr);
  const fields = ({ code, severity, range }) => ({ code, severity, range });
  assert.deepEqual(JSON.parse(checked.stdout).map(fields), result.diagnostics.map(fields));
});
