import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { join } from "node:path";

// Cargo's encoded form keeps each remapping intact even when a path contains spaces.
export function compileWasm(crate, profile, directory, extraFlags = []) {
  const target = "wasm32-unknown-unknown";
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim();
  const inherited = process.env.CARGO_ENCODED_RUSTFLAGS?.split("\x1f")
    ?? process.env.RUSTFLAGS?.split(/\s+/) ?? [];
  const flags = [
    ...inherited,
    `--remap-path-prefix=${sysroot}=rust`,
    `--remap-path-prefix=${process.cwd()}=.`,
    `--remap-path-prefix=${process.env.CARGO_HOME ?? join(homedir(), ".cargo")}=cargo-home`,
    ...extraFlags,
  ];
  execFileSync("cargo", [
    "build", "--locked", "-p", crate, "--lib", "--target", target,
    "--profile", profile, "--target-dir", directory,
  ], {
    env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.filter(Boolean).join("\x1f") },
    stdio: "inherit",
  });
  return join(directory, target, profile, crate.replaceAll("-", "_") + ".wasm");
}

if (import.meta.main) {
  const wasm = compileWasm("adocweave-wasm", "wasm", "target");
  for (const [runtime, output] of [["web", "adocweave-wasm"], ["nodejs", "adocweave-wasm-node"]]) {
    execFileSync("wasm-bindgen", [
      "--target", runtime, "--out-dir", join("target", output), wasm,
    ], { stdio: "inherit" });
  }
}
