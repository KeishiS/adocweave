import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { pathToFileURL } from "node:url";
import { withBrowser } from "./browser.mjs";

const cli = resolve(process.env.CARGO_TARGET_DIR ?? "target", "debug/adocweave");
const helper = resolve("packages/slides-helper/bin.mjs");

async function serve(t, directory, command, input) {
  const server = spawn(cli, [command, input, "--port", "0"], {
    cwd: directory, stdio: ["ignore", "ignore", "pipe"],
    signal: AbortSignal.timeout(60_000),
  });
  const closed = once(server, "close");
  t.after(async () => {
    server.kill();
    await closed;
  });
  const lines = createInterface({ input: server.stderr });
  let log = "";
  for await (const line of lines) {
    const url = line.match(/http:\/\/127\.0\.0\.1:\d+\//);
    if (url) return url[0];
    log += line + "\n";
  }
  throw new Error(command + " failed to start: " + log);
}

async function manuscript(t, text) {
  const directory = await mkdtemp(join(tmpdir(), "adocweave-test-"));
  t.after(() => rm(directory, { recursive: true, force: true }));
  await writeFile(join(directory, "talk.adoc"), text);
  return directory;
}

test("HTML preview reloads the rendered article after an edit", async t => {
  const dir = await manuscript(t, "= Preview\n\nBefore editing\n");
  const url = await serve(t, dir, "preview", "talk.adoc");
  await withBrowser(async page => {
    await page.goto(url);
    const article = page.frameLocator("iframe");
    await article.getByText("Before editing").waitFor();
    await writeFile(join(dir, "talk.adoc"), "= Preview\n\nAfter editing\n");
    await article.getByText("After editing").waitFor();
  });
});

test("offline slides, presenter math and private notes", async t => {
  const dir = await manuscript(t, `= Talk

== Research

latexmath:[a^2]

image::figure.svg[Plot]

[.notes]
--
PRIVATE-NOTE latexmath:[x^2]
--

== Results

Final page
`);
  const convert = (...args) => execFileSync(cli,
    ["convert", "talk.adoc", "--to", "revealjs", "--slides-helper", helper, ...args],
    { cwd: dir, timeout: 25_000, encoding: "utf8", maxBuffer: 50 * 1024 * 1024 });
  await writeFile(join(dir, "figure.svg"),
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><rect width="10" height="10"/></svg>');
  await writeFile(join(dir, "slide.css"), ":root { --offline-test: loaded; }");
  const shared = convert("--single-file", "--css", "slide.css");
  const file = join(dir, "presentation.html");
  await writeFile(file, shared);
  assert.doesNotMatch(shared, /PRIVATE-NOTE/);
  assert.match(shared, /class="math-rendered/);
  convert("--audience", "presenter", "--output", "deck");
  const url = await serve(t, dir, "serve", "deck");
  await withBrowser(async page => {
    await page.addInitScript(() => {
      window.addEventListener("adocweave-slides-ready", () => { window.deckReady = true; });
    });
    await page.context().setOffline(true);
    await page.goto(pathToFileURL(file).href);
    await page.waitForFunction(() => window.deckReady);
    await page.keyboard.press("ArrowRight");
    await page.locator(".present .math-rendered svg").first().waitFor();
    assert.ok(await page.getByAltText("Plot").evaluate(img =>
      img.currentSrc.startsWith("data:image/svg+xml;base64,") && img.naturalWidth > 0));
    assert.equal(await page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue("--offline-test").trim()), "loaded");

    await page.context().setOffline(false);
    await page.goto(url);
    await page.waitForFunction(() => window.deckReady);
    await page.keyboard.press("ArrowRight");
    await page.waitForFunction(() => Reveal.getIndices().h === 1);
    const popup = page.waitForEvent("popup");
    await page.evaluate(() => { Reveal.getPlugin("notes").open(); });
    const speaker = await popup;
    const notes = speaker.locator(".speaker-controls-notes");
    await notes.getByText("PRIVATE-NOTE", { exact: false }).first().waitFor();
    await notes.locator(".math-rendered svg").first().waitFor();
    await speaker.waitForFunction(() => Boolean(document.querySelector(".speaker-controls-notes link[rel=stylesheet]")?.sheet));
    await page.bringToFront();
    await page.keyboard.press("ArrowRight");
    await page.waitForFunction(() => Reveal.getIndices().h === 2);
  });
});
