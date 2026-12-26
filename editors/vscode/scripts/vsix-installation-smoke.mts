import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import {
  downloadAndUnzipVSCode,
  resolveCliPathFromVSCodeExecutablePath,
} from "@vscode/test-electron";

import { type ExtensionManifest, readJson, supportedVSCodeFloor } from "./manifests.mts";
import { runExtensionTests, testProfile } from "./run-extension-tests.mts";

const manifest = readJson<ExtensionManifest>("package.json");
const vsix =
  process.env.ADOCWEAVE_TEST_VSIX ??
  resolve("../../target/distrib", `adocweave-${manifest.version}.vsix`);
const extensionId = `${manifest.publisher}.${manifest.name}`;
const scratch = mkdtempSync(join(tmpdir(), "adocweave-vsix-install-"));

try {
  const profile = testProfile(scratch);
  const executable = await downloadAndUnzipVSCode(supportedVSCodeFloor(manifest));
  const cli = resolveCliPathFromVSCodeExecutablePath(executable);
  const run = (...args: string[]) =>
    execFileSync(cli, [...profile.args, ...args], {
      encoding: "utf8",
      timeout: 60_000,
      shell: process.platform === "win32",
    });

  run("--install-extension", vsix);
  await runExtensionTests(profile, executable);

  run("--uninstall-extension", extensionId);
  const installed = run("--list-extensions").toLowerCase().split(/\r?\n/);
  if (installed.includes(extensionId.toLowerCase())) throw new Error("VSIX uninstall failed");
  console.log("Verified VSIX installation, activation, and removal.");
} finally {
  rmSync(scratch, { force: true, recursive: true });
}

// A retried VS Code download can leave helper handles alive after every
// installation check and cleanup has completed.
process.exit(0);
