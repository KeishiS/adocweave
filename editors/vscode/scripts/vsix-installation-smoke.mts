import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import {
  downloadAndUnzipVSCode,
  resolveCliPathFromVSCodeExecutablePath,
} from "@vscode/test-electron";
import { unzipSync, zipSync } from "fflate";

import { type ExtensionManifest, readJson, supportedVSCodeFloor } from "./manifests.mts";
import { runExtensionTests, testProfile } from "./run-extension-tests.mts";

const packageJson = readJson<ExtensionManifest>("package.json");
const baseline =
  process.env.ADOCWEAVE_TEST_VSIX ??
  resolve("../../target/distrib", `adocweave-${packageJson.version}.vsix`);
const extensionId = `${packageJson.publisher}.${packageJson.name}`;
const scratch = mkdtempSync(join(tmpdir(), "adocweave-vsix-install-"));

/** The VS Code CLI and the profile used for this installation only. */
type CliArguments = readonly [string, ...string[]];

/**
 * Copies the baseline VSIX with a different version so the update and
 * rollback steps exercise the real install path without a second build.
 */
function fixtureVersion(version: string): string {
  const entries = unzipSync(readFileSync(baseline));
  const manifestEntry = entries["extension/package.json"];
  const vsixManifestEntry = entries["extension.vsixmanifest"];
  if (manifestEntry === undefined || vsixManifestEntry === undefined) {
    throw new Error("The baseline VSIX does not contain its manifests");
  }
  const manifest = JSON.parse(Buffer.from(manifestEntry).toString("utf8")) as ExtensionManifest;
  manifest.version = version;
  entries["extension/package.json"] = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`);
  const vsixManifest = Buffer.from(vsixManifestEntry).toString("utf8");
  entries["extension.vsixmanifest"] = Buffer.from(
    vsixManifest.replace(/(<Identity\b[^>]*\bVersion=")[^"]+(")/, `$1${version}$2`),
  );
  const path = join(scratch, `adocweave-${version}.vsix`);
  writeFileSync(path, zipSync(entries, { level: 9 }));
  return path;
}

function runCli(baseArguments: CliArguments, arguments_: readonly string[]): string {
  const [command, ...prefix] = baseArguments;
  const result = spawnSync(command, [...prefix, ...arguments_], {
    encoding: "utf8",
    timeout: 60_000,
    shell: process.platform === "win32",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(result.stderr || result.stdout || `VS Code CLI exited with ${result.status}`);
  }
  return result.stdout;
}

function installedVersion(baseArguments: CliArguments): string | undefined {
  const listed = runCli(baseArguments, ["--list-extensions", "--show-versions"]);
  return listed
    .split(/\r?\n/)
    .find((line) => line.toLowerCase().startsWith(`${extensionId.toLowerCase()}@`))
    ?.split("@")
    .at(-1);
}

function checkUpdates(cli: CliArguments): void {
  const [major, minor, patch] = packageJson.version.split(".").map(Number);
  if (major === undefined || minor === undefined || patch === undefined) {
    throw new Error(`The extension version is not MAJOR.MINOR.PATCH: ${packageJson.version}`);
  }
  const updateVersion = `${major}.${minor}.${patch + 1}`;
  const update = fixtureVersion(updateVersion);

  runCli(cli, ["--install-extension", update, "--force"]);
  if (installedVersion(cli) !== updateVersion) throw new Error("VSIX update failed");
  runCli(cli, ["--install-extension", baseline, "--force"]);
  if (installedVersion(cli) !== packageJson.version) throw new Error("VSIX rollback failed");
  runCli(cli, ["--uninstall-extension", extensionId]);
  if (installedVersion(cli) !== undefined) throw new Error("VSIX uninstall failed");
  if (
    readFileSync(baseline).byteLength === 0 ||
    Object.keys(unzipSync(readFileSync(baseline))).length === 0
  ) {
    throw new Error("baseline VSIX was modified");
  }
  process.stdout.write("VSIX install, update, rollback, and uninstall succeeded.\n");
}

try {
  const profile = testProfile(scratch);
  const executable = await downloadAndUnzipVSCode(supportedVSCodeFloor(packageJson));
  const cli: CliArguments = [resolveCliPathFromVSCodeExecutablePath(executable), ...profile.args];
  runCli(cli, ["--install-extension", baseline]);
  if (installedVersion(cli) !== packageJson.version) throw new Error("VSIX install failed");
  await runExtensionTests(profile, executable);
  if (!process.argv.includes("--activation-only")) checkUpdates(cli);
} finally {
  rmSync(scratch, { force: true, recursive: true });
}

// A retried VS Code download can leave helper handles alive after every
// installation check and cleanup has completed. Do not let those unrelated
// handles keep the release gate running until its job timeout.
process.exit(0);
