// The browser files are bundled into the executable, outside any npm project.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { archives } = JSON.parse(readFileSync("crates/adocweave/assets/revealjs/sources.json"));
const manifest = { name: "slide-assets", version: "0.0.0", private: true, dependencies: {} };
const packages = { "": manifest };
for (const { name, version, tarball, integrity } of archives) {
  manifest.dependencies[name] = version;
  packages["node_modules/" + name] = { version, resolved: tarball, integrity };
}
const cwd = mkdtempSync(join(tmpdir(), "slides-audit-"));
try {
  writeFileSync(join(cwd, "package.json"), JSON.stringify(manifest));
  writeFileSync(join(cwd, "package-lock.json"), JSON.stringify({ lockfileVersion: 3, packages }));
  execFileSync("npm", ["audit", "--omit=dev"], { cwd, stdio: "inherit" });
} finally {
  rmSync(cwd, { recursive: true, force: true });
}
