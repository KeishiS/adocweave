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
const jobs = ["verify", "source", "audit", "integration-vscode", "integration-web"].map((name) => ({ name, head_sha: "abc", conclusion: "success" }));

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

test("each required job must succeed on the exact commit", () => {
  for (const expected of jobs) {
    const rest = jobs.filter(job => job !== expected);
    const rejects = (...extra) => assert.throws(
      () => checkRun("abc", run, [...rest, ...extra]),
      undefined,
      expected.name,
    );
    rejects();
    rejects(expected, expected);
    rejects({ ...expected, head_sha: "def" });
    for (const conclusion of ["skipped", "cancelled", "failure", null]) {
      rejects({ ...expected, conclusion });
    }
  }
});
