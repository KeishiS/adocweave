import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { release } from "./gate.mjs";

const [target] = process.argv.slice(2);
const { version } = release("native");
const plan = JSON.parse(process.env.DIST_PLAN);
const name = "adocweave-" + target + ".zip";
const artifact = plan.artifacts[name];
assert.equal(plan.releases.length, 1);
assert.equal(plan.releases[0].app_version, version);
assert.equal(artifact.kind, "executable-zip");
assert.deepEqual(artifact.target_triples, [target]);
assert.equal(process.arch, target.startsWith("aarch64-") ? "arm64" : "x64");
assert.equal(process.platform, target.includes("-linux-") ? "linux" : target.includes("-apple-") ? "darwin" : "win32");
const zip = resolve("target/distrib", name);
const sha256 = createHash("sha256").update(readFileSync(zip)).digest("hex");
assert.equal(readFileSync(zip + ".sha256", "utf8").trim().split(/\s+/)[0], sha256);
const scratch = mkdtempSync(join(tmpdir(), "adocweave-smoke-"));
const binary = join(scratch, process.platform === "win32" ? "adocweave.exe" : "adocweave");
const run = (command, args, input) => execFileSync(command, args, {
  cwd: scratch, input, encoding: "utf8", timeout: 60_000,
});

function checkExecutable() {
  if (process.platform === "linux") {
    const elf = run("readelf", ["-h", binary]);
    assert.match(elf, process.arch === "arm64" ? /AArch64/ : /X86-64/);
    assert.doesNotMatch(run("readelf", ["-d", binary]), /\(NEEDED\)/);
  } else if (process.platform === "darwin") {
    assert.match(run("file", [binary]), /Mach-O.*arm64/);
    assert.match(run("otool", ["-l", binary]), /minos 14\.0\b/);
    for (const line of run("otool", ["-L", binary]).trim().split("\n").slice(1)) {
      assert.match(line.trim(), /^\/(System\/Library|usr\/lib)\//);
    }
  } else {
    const exe = readFileSync(binary);
    assert.equal(exe.readUInt16LE(exe.readUInt32LE(0x3c) + 4), 0x8664);
    const imports = run(process.env.ADOCWEAVE_DUMPBIN, ["/DEPENDENTS", binary]);
    assert.match(imports, /kernel32.dll/i);
    assert.doesNotMatch(imports, /(msvcp|vcruntime)\d+.*\.dll/i);
  }
}

function checkLsp() {
  const requests = [
    { id: 1, method: "initialize", params: { processId: null, rootUri: null, capabilities: {} } },
    { method: "initialized", params: {} },
    { id: 2, method: "shutdown" },
    { method: "exit" },
  ];
  const stream = requests.map((request) => {
    const body = JSON.stringify({ jsonrpc: "2.0", ...request });
    return "Content-Length: " + Buffer.byteLength(body) + "\r\n\r\n" + body;
  }).join("");
  const replies = run(binary, ["lsp"], stream).split(/Content-Length: \d+\r\n\r\n/i)
    .filter(Boolean).map((body) => JSON.parse(body));
  assert.ok(replies.find(({ id }) => id === 1)?.result?.capabilities);
  assert.equal(replies.find(({ id }) => id === 2)?.result, null);
}

try {
  // The Windows runner ships bsdtar, which can read ZIP files without Git Bash.
  const windowsTar = process.platform === "win32" && join(process.env.SystemRoot, "System32", "tar.exe");
  const listing = windowsTar ? run(windowsTar, ["-tf", zip]) : run("unzip", ["-Z1", zip]);
  const entries = listing.trim().split(/\r?\n/);
  assert.deepEqual(entries.sort(), artifact.assets.map(({ path }) => path).sort());
  for (const expected of ["README.adoc", "LICENSE-APACHE", "LICENSE-MIT", "THIRD_PARTY_NOTICES.adoc"]) {
    assert.ok(entries.includes(expected));
  }
  if (windowsTar) run(windowsTar, ["-xf", zip]);
  else run("unzip", ["-q", zip]);
  const notices = readFileSync(join(scratch, "THIRD_PARTY_NOTICES.adoc"), "utf8");
  for (const marker of ["reveal.js", "CSL locales", "serde "]) assert.ok(notices.includes(marker));
  checkExecutable();
  assert.equal(JSON.parse(run(binary, ["--version", "--json"])).packageVersion, version);
  writeFileSync(join(scratch, "fixture.adoc"), "= Title\n\nText.\n");
  run(binary, ["check", "fixture.adoc"]);
  assert.match(run(binary, ["convert", "fixture.adoc"]), /<h1/);
  checkLsp();
} finally {
  rmSync(scratch, { recursive: true, force: true, maxRetries: 5 });
}
