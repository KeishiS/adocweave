import { execFileSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { runTests } from "@vscode/test-electron";

import { type ExtensionManifest, readJson, supportedVSCodeFloor } from "./manifests.mts";

if (process.platform === "linux" && process.env.GITHUB_ACTIONS === "true") {
  delete process.env.LD_LIBRARY_PATH;
}

const extensionRoot = resolve(fileURLToPath(new URL("../", import.meta.url)));
const manifest = readJson<ExtensionManifest>(join(extensionRoot, "package.json"));
const sourceServer =
  process.env.ADOCWEAVE_TEST_SERVER ??
  resolve(
    extensionRoot,
    "../../target/debug",
    process.platform === "win32" ? "adocweave.exe" : "adocweave",
  );

/** Command lines of every running process, one per line. */
function runningProcesses(): string {
  if (process.platform === "win32") {
    return execFileSync(
      "powershell.exe",
      [
        "-NoProfile",
        "-Command",
        "Get-CimInstance Win32_Process | Select-Object -ExpandProperty CommandLine",
      ],
      { encoding: "utf8" },
    );
  }
  return execFileSync("ps", ["-eo", "args="], { encoding: "utf8" });
}

// VS Code requires a development path to run tests. Only this empty test
// extension is loaded that way. AdocWeave must come from the installation.
function createTestExtension(scratch: string): string {
  const probe = join(scratch, "probe");
  mkdirSync(probe);
  writeFileSync(
    join(probe, "package.json"),
    JSON.stringify({
      name: "installed-extension-test",
      publisher: "local",
      version: "0.0.0",
      engines: manifest.engines,
    }),
  );
  return probe;
}

function reportHostLogs(userData: string): void {
  const logs = join(userData, "logs");
  if (!existsSync(logs)) return;
  for (const file of readdirSync(logs, { recursive: true, encoding: "utf8" })) {
    if (/(?:exthost|AdocWeave)\.log$/i.test(file)) {
      console.error(file, readFileSync(join(logs, file), "utf8").slice(-4000));
    }
  }
}

/** Use exactly the same installation and settings in the CLI and the test host. */
export function testProfile(scratch: string) {
  const userData = join(scratch, "user-data");
  const extensions = join(scratch, "extensions");
  mkdirSync(extensions);
  mkdirSync(join(userData, "User"), { recursive: true });
  return {
    scratch,
    userData,
    extensions,
    args: ["--extensions-dir", extensions, "--user-data-dir", userData],
  };
}

export async function runExtensionTests(
  profile: ReturnType<typeof testProfile>,
  installedExecutable?: string,
): Promise<void> {
  const { scratch, userData, extensions } = profile;
  const server = join(
    scratch,
    process.platform === "win32" ? "adocweave-test.exe" : "adocweave-test",
  );
  const completed = join(scratch, "completed");
  copyFileSync(sourceServer, server);
  if (process.platform !== "win32") chmodSync(server, 0o755);
  // The suite edits the workspace and its documents. Keep these changes local.
  const fixtures = join(scratch, "fixtures");
  cpSync(join(extensionRoot, "test", "fixtures"), fixtures, { recursive: true });
  writeFileSync(
    join(userData, "User", "settings.json"),
    JSON.stringify({
      "adocweave.server.path": server,
      "extensions.autoUpdate": false,
      "extensions.autoCheckUpdates": false,
    }),
  );
  try {
    await runTests({
      vscodeExecutablePath: installedExecutable,
      extensionDevelopmentPath: installedExecutable ? createTestExtension(scratch) : extensionRoot,
      extensionTestsPath: join(extensionRoot, "dist-test", "test", "suite", "index.js"),
      extensionTestsEnv: {
        ADOCWEAVE_EXPECTED_SERVER: server,
        ADOCWEAVE_INSTALLED_DIR: installedExecutable ? extensions : "",
        ADOCWEAVE_EXPECTED_VERSION: manifest.version,
        ADOCWEAVE_TEST_COMPLETE: completed,
      },
      launchArgs: [
        ...(installedExecutable ? [] : ["--disable-extensions"]),
        "--disable-gpu",
        "--disable-telemetry",
        ...profile.args,
        join(fixtures, "adocweave.code-workspace"),
      ],
      version: supportedVSCodeFloor(manifest),
    });
    if (!existsSync(completed)) throw new Error("VS Code exited before the test suite finished");
  } catch (error) {
    reportHostLogs(userData);
    throw error;
  }
  const serverNeedle = server.toLocaleLowerCase("en-US");
  if (
    runningProcesses()
      .split(/\r?\n/)
      .some((line) => line.toLocaleLowerCase("en-US").includes(serverNeedle))
  ) {
    throw new Error("A Language Server process is still running after the extension host exited");
  }
}

if (import.meta.main) {
  const scratch = mkdtempSync(join(tmpdir(), "adocweave-vscode-host-"));
  try {
    await runExtensionTests(testProfile(scratch));
  } finally {
    rmSync(scratch, { force: true, recursive: true });
  }
}
