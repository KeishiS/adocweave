import assert from "node:assert/strict";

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
