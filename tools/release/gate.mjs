import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const read = (path) => readFileSync(path, "utf8");
const execute = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8" }).trim();

export function release(product) {
  const native = product === "native";
  const editor = product === "vscode";
  assert.ok(["native", "vscode", "wasm", "textlint-plugin-asciidoc", "slides-helper"].includes(product));
  const dir = native ? "." : editor ? "editors/vscode" : join("packages", product);
  let version;
  if (native) {
    version = read("Cargo.toml").match(/^\[workspace.package\]\s*\nversion = "([^"]+)"$/m)?.[1];
  } else {
    const pkg = JSON.parse(read(join(dir, "package.json")));
    assert.equal(pkg.name, editor ? "adocweave" : "@adocweave/" + product);
    if (editor) assert.equal(pkg.publisher, "adocweave");
    version = pkg.version;
  }
  assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  const tag = (native ? "" : product + "/") + "v" + version;
  const changes = read(join(dir, "CHANGELOG.md"));
  const headings = [...changes.matchAll(/^## \[([^\]]+)\] - \d{4}-\d\d-\d\d\r?$/gm)];
  assert.equal(headings[0]?.[1], version, "First changelog entry must match manifest");
  assert.equal(headings.filter((entry) => entry[1] === version).length, 1, "Duplicate changelog entry");
  if (native) {
    const links = changes.split(/\r?\n/).filter((line) => line.startsWith("[" + version + "]: "));
    assert.equal(links.length, 1);
    assert.ok(links[0].endsWith(tag));
  }
  return { dir, tag, version };
}

export function checkRun(sha, run, jobs) {
  assert.ok(run, "No CI run for this commit");
  assert.equal(run.head_sha, sha, "CI checked another commit");
  assert.equal(run.head_branch, "main");
  assert.equal(run.event, "push");
  assert.equal(run.status, "completed", "CI is still running");
  assert.equal(run.conclusion, "success", "CI did not succeed: " + run.conclusion);
  for (const name of ["verify", "source", "audit", "integration-vscode", "integration-web"]) {
    const matches = jobs.filter((job) => job.name === name);
    assert.equal(matches.length, 1, "Expected one job named " + name);
    assert.equal(matches[0].head_sha, sha);
    assert.equal(matches[0].conclusion, "success", name + " did not succeed");
  }
}

// The preflight and the tag-triggered workflow both check the committed source.
function checkCommit(product, tag, beforeTag) {
  const git = (...args) => execute("git", ...args);
  const sha = git("rev-parse", "HEAD");
  if (process.env.GITHUB_SHA) assert.equal(process.env.GITHUB_SHA, sha);
  git("diff", "--quiet", "HEAD", "--");
  const remotes = git("remote").split(/\r?\n/);
  const remote = remotes.includes("upstream") ? "upstream" : "origin";
  git("merge-base", "--is-ancestor", sha, "refs/remotes/" + remote + "/main");
  if (product === "native" || beforeTag) {
    assert.equal(git("tag", "--list", tag), "", "Tag already exists");
  } else {
    assert.equal(git("rev-parse", "refs/tags/" + tag + "^{commit}"), sha);
  }
  const api = (path) => JSON.parse(execute("gh", "api", "repos/KeishiS/adocweave/actions/" + path));
  const [run] = api("workflows/ci.yml/runs?branch=main&event=push&head_sha=" + sha + "&per_page=1").workflow_runs;
  checkRun(sha, run, run ? api("runs/" + run.id + "/jobs?per_page=100").jobs : []);
  console.log("Verified " + tag + " at " + sha + " with " + run.html_url);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [product, requested, mode] = process.argv.slice(2);
  const { tag } = release(product);
  assert.equal(requested, tag, "Release tag does not match the manifest");
  checkCommit(product, tag, mode === "--before-tag");
}
