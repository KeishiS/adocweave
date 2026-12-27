import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// Run the same requests against the generated bindings and both installed entry points.
export async function checkDiagnostics(analyze) {
  const code = "unresolved-cross-reference";
  const rule = settings => ({ rules: { [code]: settings } });
  const fields = result => result.diagnostics.map(({ code, severity, range }) =>
    [code, severity, range.start, range.end]);
  const source = { text: "= T\n\n<<missing>>\n" };
  const warning = [code, "warning", 7, 14];
  const analysis = await analyze({ source, products: { diagnostics: true } });
  assert.deepEqual(fields(analysis), [warning]);

  for (const [diagnostics, expected] of [
    [true, [warning]],
    [rule({ enabled: false }), []],
    [rule({ severity: "error" }), [[code, "error", 7, 14]]],
    [{ maxDiagnostics: 1 }, [warning]],
    [{ maxDiagnostics: 0 }, []],
  ]) {
    const result = await analyze({ source, products: { html: true, diagnostics } });
    assert.match(result.html, /<p>missing<\/p>/u);
    assert.deepEqual(fields(result), expected, JSON.stringify(diagnostics));
  }

  // The role warning comes only from rendering. Keep both distinct byte ranges
  // for the same reference, including the one after a multibyte character.
  const mixed = { text: "[.memo]\n<<missing>> と <<missing>>\n" };
  const html = { roles: { allowed: [], unknown: "diagnostic" } };
  const render = diagnostics => analyze({ source: mixed, products: { html, diagnostics } });
  const role = ["role-not-allowed", "warning", 2, 6];
  assert.deepEqual(fields(await render(true)), [
    role, [code, "warning", 10, 17], [code, "warning", 26, 33],
  ]);
  assert.deepEqual(fields(await render(rule({ enabled: false }))), [role]);
  assert.deepEqual(fields(await render({ maxDiagnostics: 1 })), [role]);
}

// The CLI uses the same example. An intentionally missing separator gives us a
// diagnostic whose original UTF-8 byte range must survive every HTML policy.
export async function checkHtmlOptions(analyze) {
  const fixture = new URL("../../fixtures/macros/html-options.adoc", import.meta.url);
  const example = readFileSync(fixture, "utf8").trimEnd();
  const input = example + "\n\n次は\nhttps://example.org/[リンク]です。 +\n"
    + "pass:[X] と日本語 footnote:[注]、式は stem:[x]。\n\n本文。footnote:[空白なし]\n";
  const diagnostics = { rules: { "macro-boundary": { enabled: true } } };

  for (const ending of ["\n", "\r\n"]) {
    const text = input.replace(/\r?\n/gu, ending);
    const source = { text };
    const baseline = await analyze({ source, products: { diagnostics } });
    const start = Buffer.byteLength(text.slice(0, text.lastIndexOf("footnote:")));
    assert.deepEqual(baseline.diagnostics.map(({ code, range }) => [code, range]), [
      ["macro-boundary", { start, end: start + "footnote".length }],
    ]);

    for (const options of [
      true,
      { renderUiMacros: false, preserveCjkMacroSpace: false },
      { renderUiMacros: true },
      { preserveCjkMacroSpace: true },
      { renderUiMacros: true, preserveCjkMacroSpace: true },
    ]) {
      const result = await analyze({ source, products: { html: options, diagnostics } });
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
