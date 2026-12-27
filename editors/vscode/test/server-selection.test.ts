import assert from "node:assert/strict";
import { resolve } from "node:path";
import test from "node:test";

import {
  selectServer,
  type SelectionDependencies,
  type SelectionOptions,
} from "../src/server-selection.js";

const storageDirectory = resolve("storage");
const options: SelectionOptions = { storageDirectory };

function dependencies(overrides: Partial<SelectionDependencies> = {}): SelectionDependencies {
  return {
    findOnPath: async () => undefined,
    downloadServer: async () => {
      throw new Error("downloadServerを呼んではいけません");
    },
    log: () => undefined,
    ...overrides,
  };
}

test("設定した絶対パスを優先し、設定を外すと自動取得せずにPATHから選びます", async () => {
  const configuredPath = resolve("explicit-adocweave");
  const pathCandidate = resolve("path-adocweave");
  let pathSearches = 0;
  const installed = dependencies({
    findOnPath: async () => {
      pathSearches += 1;
      return pathCandidate;
    },
  });

  assert.deepEqual(await selectServer({ configuredPath, storageDirectory }, installed), {
    command: configuredPath,
    source: "configured",
  });
  assert.equal(pathSearches, 0);
  assert.deepEqual(await selectServer(options, installed), {
    command: pathCandidate,
    source: "path",
  });
});

test("相対設定pathは取得へ倒さず拒否します", async () => {
  await assert.rejects(
    selectServer({ configuredPath: "relative/adocweave", storageDirectory }, dependencies()),
    /configured-server-path-not-absolute/,
  );
});

test("PATH上の相対候補は採用せず、取得へ進みます", async () => {
  const downloaded = resolve("storage", "adocweave");
  assert.deepEqual(
    await selectServer(
      options,
      dependencies({
        findOnPath: async () => "relative/adocweave",
        downloadServer: async () => downloaded,
      }),
    ),
    { command: downloaded, source: "downloaded" },
  );
});

test("どちらにも見つからない場合だけ自動取得へ進みます", async () => {
  const downloaded = resolve("storage", "adocweave-0.47.0-target", "adocweave");
  let requested: string | undefined;

  assert.deepEqual(
    await selectServer(
      { storageDirectory },
      dependencies({
        downloadServer: async (directory) => {
          requested = directory;
          return downloaded;
        },
      }),
    ),
    { command: downloaded, source: "downloaded" },
  );
  assert.equal(requested, storageDirectory);
});
