import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const read = (path) => readFileSync(path, "utf8");
const json = (path) => JSON.parse(read(path));

function cargo(...args) {
  return execFileSync("cargo", args, { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 });
}

function rustPackages(product, target) {
  const metadata = JSON.parse(cargo("metadata", "--locked", "--format-version=1", "--filter-platform", target));
  const tree = cargo("tree", "--locked", "--package", product, "--target", target,
    "--edges", "normal", "--prefix", "none", "--format", "{p}");
  const included = new Set(tree.split(/\r?\n/).map((line) => line.split(" ").slice(0, 2).join(" ")));
  return metadata.packages.filter((pkg) =>
    !metadata.workspace_members.includes(pkg.id) && included.has(pkg.name + " v" + pkg.version));
}

function extensionPackages() {
  const { packages } = json("editors/vscode/package-lock.json");
  return Object.entries(packages)
    .filter(([path, pkg]) => path !== "" && !pkg.dev)
    .map(([path, pkg]) => ({ ...pkg, name: path.split("node_modules/").at(-1) }));
}

function slideLicenses() {
  const dir = "crates/adocweave/assets/";
  const { archives, assets } = json(dir + "revealjs/sources.json");
  const licenses = archives.map(({ name, version, tarball }) => {
    const license = assets.find((asset) => asset.archive === name && asset.path.startsWith("LICENSE."));
    return "== " + name + " " + version + "\n\n" + tarball + "\n\n----\n"
      + read(dir + "revealjs/" + license.path).trimEnd() + "\n----";
  });
  licenses.push("== CSL locales\n\n----\n" + read(dir + "slides/NOTICE.csl-locales.txt")
    + "\n" + read(dir + "slides/LICENSE.csl-locales.txt").trimEnd() + "\n----");
  return licenses.join("\n\n");
}

export function notices(product, target, path) {
  const packages = product === "vscode" ? extensionPackages() : rustPackages(product, target);
  if (!packages.length) throw new Error("No runtime dependencies found");
  const lines = packages.map(({ name, version, license }) => {
    if (!license) throw new Error("Missing license for " + name);
    return "* " + name + " " + version + " (" + license + ")";
  });
  writeFileSync(path, "= Third-party notices\n\n" + lines.sort().join("\n") + "\n"
    + (product === "adocweave" ? "\n" + slideLicenses() + "\n" : ""));
}

if (import.meta.main) {
  const [product, path, target] = process.argv.slice(2);
  notices(product, target, resolve(path));
}
