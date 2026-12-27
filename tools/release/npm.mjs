import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { compileWasm } from "../build-wasm.mjs";
import { release } from "./gate.mjs";
import { notices } from "./notices.mjs";

const [product, mode, cli] = process.argv.slice(2);
const { dir, version } = release(product);
const published = mode === "--published";
const integration = product === "wasm" && mode === "--integration";
assert.ok(mode === undefined || published || mode === "--pack" || integration);
const name = "@adocweave/" + product;
const output = resolve("target/distrib");
const scratch = mkdtempSync(join(tmpdir(), "adocweave-release-"));
const stage = join(scratch, "package");
const consumer = join(scratch, "consumer");
const installed = join(consumer, "node_modules", name);
const read = (path) => readFileSync(path, "utf8");
const json = (path) => JSON.parse(read(path));

function exec(cmd, args, options = {}) {
  return execFileSync(cmd, args, {
    encoding: "utf8", maxBuffer: 32 * 1024 * 1024, timeout: 600_000, ...options,
  });
}
function npm(cwd, ...args) {
  return exec("npm", [...args, "--ignore-scripts", "--no-fund", "--no-audit"], { cwd });
}

function buildWasm() {
  exec(process.execPath, ["tools/build-wasm.mjs"], { stdio: "inherit" });
  const worker = join(stage, "worker");
  mkdirSync(worker);
  for (const file of [
    "analysis.mjs", "client.mjs", "direct.mjs", "direct.d.mts", "index.mjs", "positions.mjs", "positions.d.mts",
    "index.d.mts", "protocol.d.mts", "worker-protocol.mjs", "worker.mjs",
  ]) cpSync(join(dir, file), join(worker, file));
  for (const file of ["adocweave_wasm.js", "adocweave_wasm_bg.wasm", "adocweave_wasm.d.ts"]) {
    cpSync(join("target/adocweave-wasm", file), join(stage, "wasm", file));
  }
  cpSync(join(dir, "example"), join(stage, "example"), { recursive: true });
  notices("adocweave-wasm", "wasm32-unknown-unknown", join(stage, "THIRD_PARTY_NOTICES.adoc"));
}

function buildTextlint() {
  const target = "wasm32-unknown-unknown";
  const wasm = compileWasm("adocweave-textlint", "release", "target/textlint", ["-C", "link-arg=--max-memory=268435456"]);
  const out = join(scratch, "bindgen");
  exec("wasm-bindgen", ["--target", "nodejs", "--out-name", "adocweave_textlint_wasm",
    "--out-dir", out, wasm]);
  cpSync(join(out, "adocweave_textlint_wasm.js"), join(stage, "wasm/adocweave_textlint_wasm.cjs"));
  cpSync(join(out, "adocweave_textlint_wasm_bg.wasm"), join(stage, "wasm/adocweave_textlint_wasm_bg.wasm"));
  for (const file of json(join(dir, "package.json")).files) {
    if (/\.m(js|ts)$/.test(file)) cpSync(join(dir, file), join(stage, file));
  }
  notices("adocweave-textlint", target, join(stage, "THIRD_PARTY_NOTICES.adoc"));
}

function pack() {
  mkdirSync(output, { recursive: true });
  mkdirSync(stage);
  for (const file of ["package.json", "README.md", "CHANGELOG.md"]) cpSync(join(dir, file), join(stage, file));
  for (const file of ["LICENSE-APACHE", "LICENSE-MIT"]) cpSync(file, join(stage, file));
  if (product === "slides-helper") {
    for (const file of [...json(join(dir, "package.json")).files, "package-lock.json"]) {
      cpSync(join(dir, file), join(stage, file), { recursive: true });
    }
    npm(stage, "ci");
  } else if (product === "wasm") buildWasm();
  else if (product === "textlint-plugin-asciidoc") buildTextlint();
  else throw new Error("Unsupported package: " + product);
  const [archive] = JSON.parse(npm(stage, "pack", "--json", "--pack-destination", output));
  assert.equal(archive.filename, "adocweave-" + product + "-" + version + ".tgz");
  return join(output, archive.filename);
}

function verifySignatures() {
  const report = JSON.parse(exec("npm", ["audit", "signatures", "--json", "--include-attestations"], { cwd: consumer }));
  assert.deepEqual(report.invalid, []);
  assert.deepEqual(report.missing, []);
  const item = report.verified.find((item) => item.name === name && item.version === version);
  const provenance = "https://slsa.dev/provenance/v1";
  assert.equal(item?.attestations?.provenance?.predicateType, provenance);
  assert.ok(item.attestationBundles.some((attestation) => attestation.predicateType === provenance
    && attestation.bundle?.dsseEnvelope?.signatures?.length));
}

function checkSlides() {
  const lock = json(join(dir, "package-lock.json"));
  const dependencies = json(join(consumer, "package-lock.json")).packages;
  const versions = (tree) => new Set(Object.entries(tree)
    .filter(([path]) => path && !path.endsWith("/" + name))
    .map(([path, item]) => path.split("node_modules/").at(-1) + "@" + item.version));
  assert.deepEqual(versions(dependencies), versions(lock.packages));
  for (const file of ["THIRD_PARTY_NOTICES.adoc", "licenses/evidence.json"]) {
    assert.equal(read(join(installed, file)), read(join(dir, file)));
  }
  const fixture = json(join(dir, "fixtures/research.json"));
  const run = (request) => JSON.parse(exec(process.execPath, [join(installed, "bin.mjs")], {
    cwd: consumer, input: JSON.stringify(request), timeout: 30_000,
  }));
  const emptyScope = { equations: [], citations: [] };
  const empty = run({ schemaVersion: fixture.schemaVersion, extensions: [], eqnums: "none",
    scopes: { body: emptyScope, notes: emptyScope } });
  assert.deepEqual(empty.diagnostics, []);
  assert.deepEqual(empty.notices, { math: null, citations: null });
  const reply = run(fixture);
  assert.deepEqual(reply.diagnostics, []);
  assert.match(reply.notices.citations.license, /Exhibit B/);
  assert.match(reply.notices.math.fontAttribution, /Tsolomitis/);
  for (const scope of ["body", "notes"]) {
    const { equations, bibliography } = reply.scopes[scope];
    assert.equal(equations.length, fixture.scopes[scope].equations.length);
    for (const entry of equations) assert.match(entry.svg, /<svg/);
    assert.equal(bibliography.length, fixture.scopes[scope].citations.length);
  }
  if (!cli) return;
  writeFileSync(join(consumer, "talk.adoc"), "= Talk\n\n== Demo\n\nlatexmath:[x^2] cite:[ref].\n");
  writeFileSync(join(consumer, "refs.json"), '[{"id":"ref","title":"Demo reference"}]');
  const env = { ...process.env, PATH: join(consumer, "node_modules/.bin") + ":" + process.env.PATH };
  delete env.ADOCWEAVE_SLIDES_HELPER;
  exec(resolve(cli), ["convert", "talk.adoc", "--no-config", "--to", "revealjs",
    "--output", "deck", "--bibliography", "refs.json"], { env, cwd: consumer, timeout: 60_000 });
  const html = read(join(consumer, "deck/index.html"));
  assert.match(html, /class="math-rendered"/);
  assert.match(html, /slides-body-bib-ref/);
}

function checkTextlint() {
  writeFileSync(join(consumer, ".textlintrc.json"), '{"plugins":{"@adocweave/asciidoc":true},"rules":{}}');
  mkdirSync(join(consumer, "rules"));
  writeFileSync(join(consumer, "rules/probe.js"), [
    'module.exports = ({ Syntax, RuleError, report, fixer }) => ({',
    '  [Syntax.Str](node) {',
    '    if (node.value === "bad") report(node, new RuleError("probe", { fix: fixer.replaceText(node, "good") }));',
    '  }',
    '});',
  ].join("\n"));
  const file = join(consumer, "sample.adoc");
  writeFileSync(file, "= Title\n\nbad\n");
  for (const extra of [[], ["--fix"]]) {
    const args = ["--no-install", "textlint", "--rulesdir", "rules", "-f", "json", ...extra, file];
    const result = spawnSync("npx", args, { encoding: "utf8", cwd: consumer, timeout: 30_000 });
    assert.ok([0, 1].includes(result.status), result.stderr);
    const [report] = JSON.parse(result.stdout);
    if (!extra.length) {
      assert.equal(result.status, 1);
      assert.equal(report.messages[0].message, "probe");
      assert.equal(report.messages[0].line, 3);
    } else {
      assert.equal(report.output, read(file));
      assert.deepEqual(report.applyingMessages ?? [], []);
    }
    assert.equal(read(file), "= Title\n\nbad\n");
  }
}

async function checkWasm() {
  const checks = import.meta.resolve("../../packages/wasm/check-diagnostics.mjs");
  const script = `
    import * as api from "@adocweave/wasm/direct";
    const { checkDiagnostics, checkHtmlOptions, checkConfig } = await import(process.argv[1]);
    await checkDiagnostics(api.analyze);
    await checkHtmlOptions(api.analyze);
    console.log(JSON.stringify(await checkConfig(api)));
  `;
  const direct = JSON.parse(exec(process.execPath,
    ["--input-type=module", "-e", script, checks], { cwd: consumer }));
  assert.match(direct.html, /<h1.*利用例/u);
  const { withStaticSite } = await import("../browser.mjs");
  await withStaticSite(installed, "/", async (page, base) => {
    await page.goto(base + "example/index.html?smoke", { waitUntil: "domcontentloaded", timeout: 30000 });
    await page.locator("#preview").filter({ hasText: "Latest browser result" }).waitFor();
    assert.equal(await page.evaluate(() => globalThis.adocweaveAbortSettled), true);
    const { checkDiagnostics, checkHtmlOptions, checkConfig } = await import(checks);
    // Preserve the API error code across Playwright's evaluation boundary.
    const invoke = method => async input => {
      const reply = await page.evaluate(async ({ method, input }) => {
        try {
          return { result: await globalThis.adocweaveExample.client[method](input) };
        } catch ({ code, message }) {
          return { error: { code, message } };
        }
      }, { method, input });
      if (reply.error) throw Object.assign(new Error(reply.error.message), { code: reply.error.code });
      return reply.result;
    };
    const analyze = invoke("analyze");
    await checkDiagnostics(analyze);
    await checkHtmlOptions(analyze);
    const requests = [];
    page.on("request", request => requests.push(request.url()));
    const worker = await checkConfig({ analyze, parseConfig: invoke("parseConfig") });
    assert.deepEqual(worker, direct);
    assert.deepEqual(requests, [], "Parsing settings must not fetch external files");
  });
}

try {
  mkdirSync(consumer);
  if (integration) {
    for (const file of ["package.json", "package-lock.json", "tsconfig.json", "index.html", "main.ts"]) {
      cpSync(join("tools/web-consumer", file), join(consumer, file));
    }
    cpSync(join(dir, "typecheck/package-usage.mts"), join(consumer, "package-usage.mts"));
    npm(consumer, "ci", "--include=dev");
  } else {
    writeFileSync(join(consumer, "package.json"), '{"private":true}');
  }
  const source = published ? name + "@" + version : pack();
  const options = [];
  if (product === "textlint-plugin-asciidoc") options.push("textlint@15.8.0", "@textlint/types@15.8.0");
  else if (!published) options.push("--offline", "--cache", join(scratch, "empty-cache"));
  npm(consumer, "install", source, ...options);
  const manifest = json(join(installed, "package.json"));
  assert.equal(manifest.version, version);
  assert.equal(manifest.name, name);
  assert.ok(read(join(installed, "THIRD_PARTY_NOTICES.adoc")).length);
  if (published) verifySignatures();
  if (product === "slides-helper") checkSlides();
  else if (integration) {
    const { checkWebApp } = await import("../web-consumer.mjs");
    await checkWebApp(consumer, installed);
  } else if (product === "wasm") await checkWasm();
  else checkTextlint();
  console.log("Verified " + source);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
