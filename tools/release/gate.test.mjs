import assert from "node:assert/strict";
import test from "node:test";
import { release, checkRun } from "./gate.mjs";

test("each distribution has a matching manifest and changelog", () => {
  for (const product of ["native", "slides-helper", "wasm", "textlint-plugin-asciidoc", "vscode"]) {
    const { tag, version } = release(product);
    assert.equal(tag, (product === "native" ? "v" : product + "/v") + version);
  }
});

const run = { head_sha: "abc", head_branch: "main", event: "push", status: "completed", conclusion: "success" };
const jobs = ["verify", "audit"].map((name) => ({ name, head_sha: "abc", conclusion: "success" }));

test("only a completed main push of the target commit qualifies", () => {
  checkRun("abc", run, jobs);
  assert.throws(() => checkRun("abc", undefined, []), /No CI run/);
  for (const fields of [
    { head_sha: "def" }, { head_branch: "other" }, { event: "pull_request" },
    { status: "in_progress" }, { conclusion: "cancelled" }, { conclusion: "failure" },
  ]) {
    assert.throws(() => checkRun("abc", { ...run, ...fields }, jobs));
  }
});

test("a missing, skipped or unsuccessful dependency audit blocks publication", () => {
  assert.throws(() => checkRun("abc", run, jobs.slice(0, 1)), /audit/);
  for (const conclusion of ["skipped", "cancelled", "failure", null]) {
    assert.throws(() => checkRun("abc", run, [jobs[0], { ...jobs[1], conclusion }]), /audit/);
  }
});
