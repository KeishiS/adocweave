import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// Run the same requests against the generated bindings and both installed entry points.
export async function checkDiagnostics(analyze) {
  const code = "unresolved-cross-reference";
  const rule = options => ({ settings: { lint: { rules: { [code]: options } } } });
  const fields = result => result.diagnostics.map(({ code, severity, range }) =>
    [code, severity, range.start, range.end]);
  const source = { text: "= T\n\n<<missing>>\n" };
  const warning = [code, "warning", 7, 14];
  const analysis = await analyze({ source, products: ["diagnostics"] });
  assert.deepEqual(fields(analysis), [warning]);

  for (const [options, expected] of [
    [{}, [warning]],
    [rule({ enabled: false }), []],
    [rule({ severity: "error" }), [[code, "error", 7, 14]]],
    [{ policy: { maxDiagnostics: 1 } }, [warning]],
    [{ policy: { maxDiagnostics: 0 } }, []],
  ]) {
    const result = await analyze({ source, products: ["html", "diagnostics"], ...options });
    assert.match(result.html, /<p>missing<\/p>/u);
    assert.deepEqual(fields(result), expected, JSON.stringify(options));
  }

  // The role warning comes only from rendering. Keep both distinct byte ranges
  // for the same reference, including the one after a multibyte character.
  const mixed = { text: "[.memo]\n<<missing>> と <<missing>>\n" };
  const render = ({ settings, policy } = {}) => analyze({
    source: mixed, products: ["html", "diagnostics"], settings,
    policy: { unknownRole: "diagnostic", ...policy },
  });
  const role = ["role-not-allowed", "warning", 2, 6];
  assert.deepEqual(fields(await render()), [
    role, [code, "warning", 10, 17], [code, "warning", 26, 33],
  ]);
  assert.deepEqual(fields(await render(rule({ enabled: false }))), [role]);
  assert.deepEqual(fields(await render({ policy: { maxDiagnostics: 1 } })), [role]);

  const url = {
    source: { text: "https://example.org/[Link]" },
    policy: { activeUrls: { allowedSchemes: [] }, maxDiagnostics: 1000 },
  };
  assert.deepEqual(await analyze({ ...url, products: ["diagnostics"] }), { diagnostics: [] });
  const blocked = await analyze({ ...url, products: ["html", "diagnostics"] });
  assert.equal(blocked.html, "<p>Link</p>\n");
  assert.deepEqual(fields(blocked), [["invalid-url-scheme", "warning", 0, 20]]);
}

// The CLI uses the same example. An intentionally missing separator gives us a
// diagnostic whose original UTF-8 byte range must survive every HTML policy.
export async function checkHtmlOptions(analyze) {
  const fixture = new URL("../../fixtures/macros/html-options.adoc", import.meta.url);
  const example = readFileSync(fixture, "utf8").trimEnd();
  const input = example + "\n\n次は\nhttps://example.org/[リンク]です。 +\n"
    + "pass:[X] と日本語 footnote:[注]、式は stem:[x]。\n\n本文。footnote:[空白なし]\n";
  const lint = { rules: { "macro-boundary": { enabled: true } } };

  for (const ending of ["\n", "\r\n"]) {
    const text = input.replace(/\r?\n/gu, ending);
    const source = { text };
    const baseline = await analyze({ source, products: ["diagnostics"], settings: { lint } });
    const start = Buffer.byteLength(text.slice(0, text.lastIndexOf("footnote:")));
    assert.deepEqual(baseline.diagnostics.map(({ code, range }) => [code, range]), [
      ["macro-boundary", { start, end: start + "footnote".length }],
    ]);

    for (const options of [
      {},
      { renderUiMacros: false, preserveCjkMacroSpace: false },
      { renderUiMacros: true },
      { preserveCjkMacroSpace: true },
      { renderUiMacros: true, preserveCjkMacroSpace: true },
    ]) {
      const result = await analyze({
        source, products: ["html", "diagnostics"], settings: { lint, html: options },
      });
      assert.deepEqual(result.diagnostics, baseline.diagnostics);
      const gap = options.preserveCjkMacroSpace ? " " : "";
      const controls = options.renderUiMacros
        ? ["<kbd>Ctrl+C</kbd>", '<span class="button">保存</span>', '<span class="menu">ファイル › 保存</span>']
        : ["Ctrl+C", "保存", "保存"];
      const { html } = result;
      assert.ok(html.includes(`<p>${controls.join("、" + gap)}、 <code>file.txt</code></p>`), html);
      assert.ok(html.includes(`これは${gap}<a href="https://example.org/">GitHub</a> の例です。`), html);
      assert.ok(html.includes('次は<a href="https://example.org/">リンク</a>です。<br>\nX'), html);
      assert.ok(html.includes(`日本語${gap}<sup class="footnote">`), html);
      assert.ok(html.includes(`式は${gap}<code class="math-asciimath"`), html);
      assert.ok(html.includes("本文。footnote:[空白なし]"), html);

      assert.equal(html.match(/data-checked=/gu)?.length, 2);
      assert.match(html, /<span class="checklist-marker" data-checked="true">☑<\/span> 既読\s*<ul>/u);
      assert.match(html, /<span class="checklist-marker" data-checked="false">☐<\/span> 未読/u);
      assert.ok(html.includes("<li>通常</li>"));
      assert.doesNotMatch(html, /<input\b/u);
    }
  }
}

// Exercise both entry points with the same on-disk example as the CLI. The
// caller reads the two files. parseConfig receives the unmodified JSON string.
export function portableExample() {
  const dir = new URL("../../fixtures/config/portable/", import.meta.url);
  return {
    config: readFileSync(new URL(".adocweave.json", dir), "utf8"),
    source: { text: readFileSync(new URL("manual.adoc", dir), "utf8") },
  };
}

export async function checkConfig({ analyze, parseConfig }) {
  const { config, source } = portableExample();
  const { settings, projectOnly } = await parseConfig(config);
  assert.deepEqual(projectOnly, ["project.format"]);
  assert.deepEqual(settings, JSON.parse(config).settings);
  const request = { source, products: ["html", "diagnostics"], settings };
  const editing = { source: { text: "Before" }, products: ["html"] };
  const pending = analyze(editing);
  editing.source.text = "After";
  assert.equal((await pending).html, "<p>Before</p>\n");
  const original = structuredClone(request);
  const result = await analyze(request);
  assert.match(result.html, /class="role-memo"/u);
  assert.ok(result.html.includes("<kbd>Ctrl+C</kbd>"));
  assert.ok(result.html.includes("これは <a "));
  assert.ok(result.html.includes('class="bibliography-anchor">[Guide]</span>'));
  assert.equal(result.diagnostics.length, 1);
  assert.equal(result.diagnostics[0].code, "macro-boundary");
  assert.equal(result.diagnostics[0].severity, "error");
  assert.deepEqual(await analyze({ ...request, products: ["diagnostics"] }), {
    diagnostics: result.diagnostics,
  });

  const rule = options => ({ rules: { "macro-boundary": options } });
  const overrides = { lint: rule({ enabled: false }), html: { roles: [], renderUiMacros: false } };
  const changed = await analyze({ ...request, overrides });
  assert.deepEqual(changed.diagnostics, []);
  assert.doesNotMatch(changed.html, /role-memo|<kbd>/u);
  assert.ok(changed.html.includes("これは <a "));
  assert.deepEqual(request, original);
  assert.deepEqual(await analyze(request), result);

  const partial = { source, products: ["diagnostics"], settings: { lint: rule({ severity: "error" }) } };
  assert.deepEqual(await analyze(partial), { diagnostics: [] });
  assert.deepEqual(await analyze({ ...partial, overrides: { lint: rule({ enabled: true }) } }), {
    diagnostics: result.diagnostics,
  });

  // The largest accepted role list must be reusable across the JS boundary.
  const roles = Array(20_000).fill("memo");
  const roleConfig = () => JSON.stringify({ schemaVersion: 3, settings: { html: { roles } } });
  const atLimit = await parseConfig(roleConfig());
  assert.equal(atLimit.settings.html.roles.length, 20_000);
  const memo = await analyze({
    source: { text: "[.memo]\nText" }, products: ["html"], settings: atLimit.settings,
  });
  assert.equal(memo.html, '<p class="role-memo">Text</p>\n');
  roles.push("memo");
  await assert.rejects(async () => parseConfig(roleConfig()), { code: "input-limit-exceeded" });

  const local = {
    attributes: { hidden: { value: "private value" } }, maxLintDiagnostics: 1,
    stylesheetFiles: ["private.css"],
  };
  const parsed = await parseConfig(JSON.stringify({ schemaVersion: 3, project: local }));
  assert.deepEqual(parsed, {
    settings: {}, projectOnly: ["project.attributes", "project.maxLintDiagnostics", "project.stylesheetFiles"],
  });
  await assert.rejects(async () => parseConfig({}), { code: "invalid-request" });
  await assert.rejects(async () => parseConfig('{"schemaVersion":3,"settings":{"html":{"roles":["memo",".bad"]}}}'),
    { code: "invalid-config", message: /settings\.html\.roles\[1\]/u });
  for (const text of [
    '{"schemaVersion":2}',
    '{"schemaVersion":3,"settings":{"lint":{"rules":{"macro-boundary":{},"macro-boundary":{}}}}}',
    '{"schemaVersion":3,"settings":{"html":{"activeUrls":{"allowedSchemes":[]}}}}',
    '{"schemaVersion":3,"settings":{"html":{"renderUiMacros":null}}}',
    '{"schemaVersion":3,"settings":{"unknown":"private value"}}',
    '{"schemaVersion":3,}',
  ]) {
    await assert.rejects(async () => parseConfig(text), error =>
      error.code === "invalid-config" && !error.message.includes("private value"));
  }
  const legacy = { html: { stylesheets: [{ kind: "inline", css: "private CSS" }] } };
  await assert.rejects(async () => analyze({ source, products: legacy }), error =>
    error.code === "invalid-request" && !error.message.includes("private CSS"));
  await assert.rejects(async () => analyze({ ...request, overrides: { html: { roles: [".bad"] } } }),
    { code: "invalid-request", message: /overrides\.html\.roles\[0\]/u });
  for (const invalid of [
    { products: [] },
    { products: ["html", "html"] },
    { products: ["unknown"] },
    { source: [["text", "Text"]] },
    { source: { text: "Text", attributes: { hidden: undefined } } },
    { settings: { html: { roles: undefined } } },
    { policy: { protectedAttributes: [] } },
    { resources: { documents: [] } },
    { policy: { maxDiagnostics: null } },
    { policy: { safeMode: { safe: undefined } } },
    { policy: { mathLanguages: [{ latex: undefined }] } },
    { settings: { html: { roles: [".memo"] } }, overrides: { html: { roles: [] } } },
    { overrides: { lint: { maxDiagnostics: 9999 } } },
    { overrides: { html: { activeUrls: { allowedSchemes: [] } } } },
    { policy: { maxDiagnostics: 1001 } },
  ]) {
    await assert.rejects(async () => analyze({ ...request, ...invalid }), { code: "invalid-request" });
  }
  assert.deepEqual(await parseConfig('{"schemaVersion":3}'), { settings: {}, projectOnly: [] });
  assert.deepEqual(await analyze({ source, products: ["diagnostics"] }), { diagnostics: [] });
  return result;
}
