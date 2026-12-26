// Use Cargo's artifact record so an old file, or a successful rlib-only
// build, cannot stand in for the requested extension.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";

export function buildZed() {
  const output = execFileSync("cargo", [
    "build", "--locked", "--manifest-path", "editors/zed/Cargo.toml", "--lib",
    "--target", "wasm32-wasip2", "--message-format=json-render-diagnostics",
  ], { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  for (const line of output.trim().split("\n")) {
    const record = JSON.parse(line);
    if (record.reason !== "compiler-artifact" || record.target.name !== "adocweave_zed") continue;
    const wasm = record.filenames.find(path => path.endsWith(".wasm"));
    if (wasm && existsSync(wasm)) return wasm;
  }
  assert.fail("Cargo did not produce the AdocWeave Zed extension for wasm32-wasip2");
}

if (import.meta.main) console.log(buildZed());
