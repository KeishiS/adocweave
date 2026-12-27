import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, renameSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { withStaticSite } from "./browser.mjs";

const base = "/reader/";
const wasm = "wasm/adocweave_wasm_bg.wasm";

async function checkPage(page, url, text) {
  const responses = new Map();
  page.on("response", response => responses.set(response.url(), response));
  await page.goto(url + "index.html");
  await page.locator("textarea").fill(text);
  const status = page.locator("output");
  await status.filter({ hasText: /ready|error/ }).waitFor();
  const result = await status.textContent();
  for (const path of ["worker/worker.mjs", "wasm/adocweave_wasm.js", wasm]) {
    const response = responses.get(url + path);
    assert.ok(response, "Missing response for " + url + path + ": " + result);
    assert.equal(response.status(), 200, "HTTP " + response.status() + " " + response.url() + ": " + result);
    const type = path === wasm ? "application/wasm" : "text/javascript";
    assert.equal(response.headers()["content-type"], type, response.url());
  }
  assert.equal(result, "ready");

  const article = page.frameLocator("iframe");
  await article.locator("h1").filter({ hasText: "読書記録" }).waitFor();
  await article.locator("kbd").filter({ hasText: "Ctrl+C" }).waitFor();
  assert.deepEqual(await article.locator("h2").allTextContents(), ["本の 感想", "本の 感想"]);
  for (const id of ["first", "second"]) {
    await article.locator('.toc a[href="#' + id + '"]').click();
    await article.locator("h2#" + id + ":target").waitFor();
  }

  // Submit the replacement before the old Worker can send a response.
  await page.locator("textarea").evaluate(async source => {
    for (const title of ["古い記事", "最新の記事"]) {
      source.value = "= " + title;
      source.dispatchEvent(new Event("input"));
      await Promise.resolve();
    }
  });
  await article.locator("h1").filter({ hasText: "最新の記事" }).waitFor();
  assert.equal(await status.getAttribute("data-cancelled"), "true");
  assert.equal(await status.textContent(), "ready");
}

export async function checkWebApp(consumer, installed) {
  const { articleRequest } = await import(pathToFileURL(join(installed, "example/article.mjs")));
  for (const dir of ["worker", "wasm"]) {
    cpSync(join(installed, dir), join(consumer, "public", dir), { recursive: true });
  }
  const run = (...args) => execFileSync("npm", ["run", ...args], {
    cwd: consumer, stdio: "inherit", timeout: 120_000,
  });
  run("check");
  run("build", "--", "--base", base);
  const dist = join(consumer, "dist");
  const text = articleRequest.source.text + "\n操作は kbd:[Ctrl+C]。";
  const check = () => withStaticSite(dist, base, (page, url) => checkPage(page, url, text));
  await check();

  // A fresh browser must catch an incomplete production deployment.
  renameSync(join(dist, wasm), join(consumer, "missing.wasm"));
  await assert.rejects(check, error => {
    assert.ok(error.message.startsWith("HTTP 404 "), error.message);
    assert.ok(error.message.includes(base + wasm + ": error: "), error.message);
    console.log("Detected missing asset:", error.message.split("\n")[0]);
    return true;
  });
}
