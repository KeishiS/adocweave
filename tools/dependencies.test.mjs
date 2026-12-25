import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = path => readFileSync(path, "utf8");
const json = path => JSON.parse(read(path));
const sha256 = path => createHash("sha256").update(readFileSync(path)).digest("hex");
const allowed = new Set(["Apache-2.0", "BlueOak-1.0.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "MIT"]);

function registry(name, version, url, integrity) {
  assert.equal(url, `https://registry.npmjs.org/${name}/-/${name.split("/").at(-1)}-${version}.tgz`, name);
  assert.match(integrity, /^sha512-[A-Za-z0-9+/]{86}==$/, name);
}

test("only pinned registry archives and approved runtime licenses", () => {
  for (const dir of ["packages/wasm", "packages/textlint-plugin-asciidoc"]) {
    assert.deepEqual(json(dir + "/package.json").dependencies ?? {}, {}, dir);
  }
  for (const dir of ["editors/vscode", "packages/slides-helper"]) {
    const helper = dir === "packages/slides-helper";
    const manifest = json(dir + "/package.json");
    const { packages } = json(dir + "/package-lock.json");
    assert.equal(packages[""].version, manifest.version);
    assert.deepEqual(packages[""].dependencies, manifest.dependencies);
    const exceptions = helper ? json(dir + "/licenses/evidence.json") : {};
    if (helper) {
      assert.equal(manifest.bundleDependencies, true);
      assert.deepEqual(Object.keys(exceptions).sort(), ["@mathjax/mathjax-newcm-font", "citeproc"]);
      assert.equal(exceptions.citeproc.selectedLicense, "CPAL-1.0");
      assert.equal(exceptions["@mathjax/mathjax-newcm-font"].selectedLicense, "GUST-Font-License / LPPL-1.3c-or-later");
      for (const [name, version] of Object.entries(manifest.dependencies)) {
        assert.equal(packages["node_modules/" + name].version, version, name);
      }
    }
    for (const [path, pkg] of Object.entries(packages)) {
      if (!path || pkg.dev) continue;
      const name = pkg.name ?? path.split("node_modules/").at(-1);
      registry(name, pkg.version, pkg.resolved, pkg.integrity);
      const reviewed = exceptions[name];
      if (reviewed) {
        assert.equal(reviewed.version, pkg.version, name);
        assert.equal(reviewed.integrity, pkg.integrity, name);
        assert.equal(reviewed.metadataLicense, pkg.license, name);
        for (const [file, hash] of Object.entries(reviewed.files)) {
          assert.equal(sha256(dir + "/licenses/" + file), hash, file);
        }
      } else {
        assert.ok(allowed.has(pkg.license), name + ": " + pkg.license);
      }
      if (helper) {
        const notices = read(dir + "/THIRD_PARTY_NOTICES.adoc");
        assert.ok(notices.includes(name + " |" + pkg.version + "; " + pkg.license + " |") ||
          notices.includes(name + " " + pkg.version + " "), "Missing notice: " + name);
      }
    }
  }
});

test("vendored slide assets match the recorded archives and hashes", () => {
  const root = "crates/adocweave/assets/revealjs/";
  const { archives, assets } = json(root + "sources.json");
  for (const pkg of archives) {
    registry(pkg.name, pkg.version, pkg.tarball, pkg.integrity);
    assert.ok(assets.some(file => file.archive === pkg.name && file.path.startsWith("LICENSE.")), pkg.name);
  }
  for (const file of assets) assert.equal(sha256(root + file.path), file.sha256, file.path);
});
