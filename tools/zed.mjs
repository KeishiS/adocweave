// Exercise Zed's actual extension host. Only the fixture and the two pinned
// extensions are visible in this temporary profile.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import {
  copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";

import { buildZed } from "./build-zed.mjs";

const target = resolve(process.env.CARGO_TARGET_DIR ?? "target");
const extension = buildZed();
const server = join(target, "debug/adocweave");
const source = readFileSync("fixtures/zed/manual.adoc", "utf8");

function nixPackage(name) {
  return execFileSync("nix", [
    "build", "--inputs-from", ".", "--no-link", "--print-out-paths", "nixpkgs#" + name,
  ], { encoding: "utf8" }).trim();
}

execFileSync("cargo", ["build", "--locked", "--target-dir", target, "--bin", "adocweave"], { stdio: "inherit" });
const zed = join(nixPackage("zed-editor"), "bin/zeditor");
const driver = join(nixPackage("mesa"), "share/vulkan/icd.d/lvp_icd.x86_64.json");
const asciiDoc = execFileSync("nix-prefetch-url", [
  "--print-path", "https://api.zed.dev/extensions/asciidoc/0.6.0/download",
  "41b92c3ad44d0db32704385f4ca577b61883bdeb53aa434ee6864e533db270eb",
], { encoding: "utf8" }).trim().split("\n").at(-1);

function prepare(root) {
  const installed = join(root, "profile/extensions/installed");
  const dev = join(root, "extension");
  for (const path of ["home", "work", "run", "profile/config", "bin", dev, join(installed, "asciidoc")]) {
    mkdirSync(resolve(root, path), { recursive: true, mode: 0o700 });
  }
  execFileSync("tar", ["-xzf", asciiDoc, "-C", join(installed, "asciidoc")]);
  copyFileSync("editors/zed/extension.toml", join(dev, "extension.toml"));
  copyFileSync(extension, join(dev, "extension.wasm"));
  symlinkSync(dev, join(installed, "adocweave-lsp"));
  writeFileSync(join(root, "work/manual.adoc"), source);
  writeFileSync(join(root, "profile/config/settings.json"), JSON.stringify({
    auto_install_extensions: { html: false },
    auto_update_extensions: { asciidoc: false },
    telemetry: { diagnostics: false, metrics: false },
    session: { trust_all_worktrees: true },
    languages: { AsciiDoc: { language_servers: ["adocweave"] } },
  }));

  // Intercept the executable selected by the extension via PATH. Overriding
  // lsp.binary in settings would bypass its choice of command and arguments.
  symlinkSync(server, join(root, "server"));
  writeFileSync(join(root, "bin/adocweave"), `#!/usr/bin/env bash
set -euo pipefail
[[ "$#" == 1 && "$1" == lsp ]]
root="$(dirname "$0")/.."
tee "$root/requests" | "$root/server" "$@" | tee "$root/responses"
`, { mode: 0o700 });
}

// A snapshot can end in the middle of a header or a UTF-8 payload.
function messages(file) {
  if (!existsSync(file)) return [];
  const bytes = readFileSync(file);
  const result = [];
  let start = 0;
  while (start < bytes.length) {
    const end = bytes.indexOf("\r\n\r\n", start);
    if (end === -1) break;
    const length = bytes.toString("ascii", start, end).match(/^Content-Length: *(\d+)/im);
    assert.ok(length, "Invalid LSP header");
    start = end + 4;
    const next = start + Number(length[1]);
    if (next > bytes.length) break;
    result.push(JSON.parse(bytes.toString("utf8", start, next)));
    start = next;
  }
  return result;
}

function waitingFor(root, uri) {
  const requests = messages(join(root, "requests"));
  const responses = messages(join(root, "responses"));
  const init = requests.find(m => m.method === "initialize");
  if (!init) return "initialize request";
  const reply = responses.find(m => m.id === init.id && !m.method);
  if (!reply) return "initialize response";
  assert.ok(reply.result?.capabilities, "Language Server initialization failed");
  const open = requests.find(m => m.method === "textDocument/didOpen" && m.params.textDocument.uri === uri);
  if (!open) return "didOpen for manual.adoc";
  assert.equal(open.params.textDocument.languageId, "asciidoc");
  assert.equal(open.params.textDocument.text, source);
  const reported = responses.some(m => m.method === "textDocument/publishDiagnostics"
    && m.params.uri === uri && m.params.diagnostics.some(d =>
      d.source === "adocweave" && d.code === "heading-marker-space" && d.range.start.line === 6));
  if (!reported) return "heading-marker-space diagnostic on line 7";
}

async function check(root) {
  const workspace = join(root, "work");
  const document = join(workspace, "manual.adoc");
  const child = spawn("xvfb-run", ["-a", zed, "--user-data-dir", join(root, "profile"),
    "--foreground", workspace, document], {
    cwd: workspace,
    detached: true,
    stdio: "inherit",
    env: {
      HOME: join(root, "home"),
      XDG_RUNTIME_DIR: join(root, "run"),
      SHELL: process.env.SHELL,
      PATH: join(root, "bin") + ":" + process.env.PATH,
      FONTCONFIG_FILE: process.env.BROWSER_FONTS,
      VK_DRIVER_FILES: driver,
      LANG: "C.UTF-8",
    },
  });
  await once(child, "spawn");
  const exit = once(child, "exit");
  const controller = new AbortController();
  const interrupt = () => controller.abort();
  process.once("SIGINT", interrupt);
  process.once("SIGTERM", interrupt);
  try {
    const deadline = Date.now() + 45_000;
    while (true) {
      const pending = waitingFor(root, pathToFileURL(document).href);
      if (!pending) break;
      if (child.exitCode !== null || child.signalCode) throw Error("Zed exited before " + pending);
      if (Date.now() > deadline) throw Error("Zed timed out waiting for " + pending);
      await delay(200, null, { signal: controller.signal });
    }
    console.log("Zed opened manual.adoc and received the expected AdocWeave diagnostic.");
  } finally {
    process.off("SIGINT", interrupt);
    process.off("SIGTERM", interrupt);
    const signal = name => {
      try { process.kill(-child.pid, name); } catch (error) { if (error.code !== "ESRCH") throw error; }
    };
    signal("SIGTERM");
    await Promise.race([exit, delay(3000, null, { ref: false })]);
    signal("SIGKILL");
  }
}

const root = mkdtempSync("/tmp/adocweave-zed-");
try {
  prepare(root);
  await check(root);
} catch (error) {
  const log = join(root, "profile/logs/Zed.log");
  if (existsSync(log)) console.error(readFileSync(log, "utf8").split("\n")
    .filter(line => /extension_host|lsp|adocweave|worktree|Vulkan/i.test(line)).slice(-15).join("\n"));
  throw error;
} finally {
  rmSync(root, { recursive: true, force: true, maxRetries: 3 });
}
