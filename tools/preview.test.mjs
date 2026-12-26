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

async function serve(t, directory, command, input, ...options) {
  const server = spawn(cli, [command, input, "--port", "0", ...options], {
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

test("slide SVG preserves the arrow, Japanese label and background", async t => {
  const dir = await manuscript(t, "= 図の確認\n\n== 作業の流れ\n\nimage::flow.svg[作業の流れ]\n");
  await writeFile(join(dir, "flow.svg"), `<svg xmlns="http://www.w3.org/2000/svg" width="160" height="48">
    <defs><path id="arrow" d="M130 8 L154 24 L130 40 Z"/></defs>
    <rect width="160" height="48" fill="#ffffff"/>
    <text x="8" y="30" font-size="18" fill="#000000">確認</text>
    <path stroke="#222" d="M60 24 H135"/>
    <use href="#arrow" fill="#004488"/>
  </svg>`);
  const convert = (...args) => execFileSync(cli,
    ["convert", "talk.adoc", "--to", "revealjs", ...args], { cwd: dir, maxBuffer: 50 * 1024 * 1024 });
  const file = join(dir, "single.html");
  await writeFile(file, convert("--single-file"));
  convert("--output", "deck");
  const url = await serve(t, dir, "serve", "deck");
  const preview = await serve(t, dir, "preview", "talk.adoc", "--to", "revealjs");

  await withBrowser(async page => {
    for (const source of [url, preview, pathToFileURL(file).href]) {
      await page.goto(source);
      await page.waitForFunction(() => window.Reveal?.isReady());
      await page.evaluate(() => Reveal.slide(1));
      const pixels = await page.getByAltText("作業の流れ").evaluate(async img => {
        await img.decode();
        const canvas = document.createElement("canvas");
        const ctx = canvas.getContext("2d");
        ctx.drawImage(img, 0, 0);
        return {
          arrow: [...ctx.getImageData(136, 24, 1, 1).data],
          background: [...ctx.getImageData(2, 2, 1, 1).data],
          label: ctx.getImageData(8, 5, 44, 34).data.some(value => value < 128),
        };
      });
      assert.deepEqual(pixels, { arrow: [0, 68, 136, 255], background: [255, 255, 255, 255], label: true });
    }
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
    await watchSlides(page);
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

// Register before any embedded script can complete the deck initialization.
async function watchSlides(page, blockHistory = false) {
  await page.addInitScript(blocked => {
    window.addEventListener("adocweave-slides-ready", () => { window.deckReady = true; });
    if (blocked) {
      History.prototype.replaceState = () => {
        throw new DOMException("URL updates disabled", "SecurityError");
      };
    }
  }, blockHistory);
}

async function openSlides(page, url) {
  await page.goto(url);
  await page.waitForFunction(() => window.deckReady);
}

test("slide navigation works with and without URL updates", async t => {
  const dir = await manuscript(t, `= Talk

[#method]
== Method

[%step]
* First step

[#results]
== Results

<<method,Back to method>>
`);
  const file = join(dir, "navigation.html");
  await writeFile(file, execFileSync(cli, ["convert", "talk.adoc", "--to", "revealjs", "--single-file"], { cwd: dir }));
  const url = pathToFileURL(file).href;
  await withBrowser(async page => {
    await watchSlides(page);
    await openSlides(page, url);
    await page.keyboard.press("ArrowRight");
    await page.locator("#method.present").waitFor();
    await page.keyboard.press("ArrowRight");
    await page.waitForFunction(() => location.hash === "#/method/0");
    await page.reload();
    await page.waitForFunction(() => window.deckReady && Reveal.getIndices().f === 0);
    await page.locator("#method.present .fragment.visible").waitFor();

    const restricted = await page.context().newPage();
    await watchSlides(restricted, true);
    await openSlides(restricted, url);
    assert.equal(await restricted.evaluate(() => Reveal.getConfig().hash), false);
    await restricted.keyboard.press("ArrowRight");
    await restricted.locator("#method.present").waitFor();
    await restricted.keyboard.press("ArrowRight");
    await restricted.locator("#method.present .fragment.visible").waitFor();
    await restricted.keyboard.press("ArrowRight");
    await restricted.locator("#results.present").waitFor();
    await restricted.getByRole("link", { name: "Back to method" }).click();
    await restricted.locator("#method.present").waitFor();
    assert.equal(restricted.url(), url);
    await openSlides(restricted, url + "?initial#/results");
    await restricted.locator("#results.present").waitFor();
  });
});

// Convert the computed color (including color-mix) to sRGB before measuring.
async function checkAdmonitions(container) {
  const styles = await container.locator(".admonition").evaluateAll(elements => {
    const canvas = document.createElement("canvas").getContext("2d");
    function luminance(color) {
      canvas.clearRect(0, 0, 1, 1);
      canvas.fillStyle = color;
      canvas.fillRect(0, 0, 1, 1);
      const pixel = canvas.getImageData(0, 0, 1, 1).data;
      if (pixel[3] !== 255) throw Error("Expected opaque color: " + color);
      const [r, g, b] = Array.from(pixel, value => {
        const v = value / 255;
        return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4;
      });
      return .2126 * r + .7152 * g + .0722 * b;
    }
    return elements.map(element => {
      const label = element.querySelector(".title");
      const box = getComputedStyle(element);
      const title = getComputedStyle(label);
      const bg = luminance(box.backgroundColor);
      const contrast = color => (bg + .05) / (luminance(color) + .05);
      return {
        label: label.textContent, color: title.color, weight: Number(title.fontWeight),
        border: box.borderInlineStartColor, width: parseFloat(box.borderInlineStartWidth),
        titleContrast: contrast(title.color), textContrast: contrast(getComputedStyle(element.querySelector("p")).color),
      };
    });
  });
  assert.deepEqual(styles.map(item => item.label), ["NOTE", "TIP", "IMPORTANT", "CAUTION", "WARNING"]);
  assert.equal(new Set(styles.map(item => item.color)).size, 5);
  for (const item of styles) {
    assert.equal(item.border, item.color);
    assert.ok(item.width > 0 && item.weight >= 700, JSON.stringify(item));
    assert.ok(item.titleContrast >= 4.5 && item.textContrast >= 4.5, JSON.stringify(item));
  }
}

test("slide cover and admonitions in shared, presenter, preview and print output", async t => {
  const notices = ["NOTE", "TIP", "IMPORTANT", "CAUTION", "WARNING"].map(kind => kind + ": 本文").join("\n\n");
  const organization = "大学 <研究所> & " + "Department".repeat(7);
  const dir = await manuscript(t, `= 発表
:author: 山田 太郎
:orgname: ${organization}
:slides-aspect-ratio: 16:9

[#types]
== Notices

${notices}

[.notes]
--
${notices}
--

[#details]
== Details

.補足
[TIP]
====
${"LongWord".repeat(12)}

Second paragraph
====
`);
  const convert = (...args) => execFileSync(cli, ["convert", "talk.adoc", "--to", "revealjs", ...args],
    { cwd: dir, timeout: 10_000 });
  await writeFile(join(dir, "one.html"), convert("--single-file"));
  await writeFile(join(dir, "colors.css"), ":root { --adocweave-warning: #92213d; }");
  convert("--output", "shared", "--css", "colors.css");
  convert("--audience", "presenter", "--output", "presenter");
  const one = pathToFileURL(join(dir, "one.html")).href;
  const shared = pathToFileURL(join(dir, "shared/index.html")).href;
  const presenter = await serve(t, dir, "serve", "presenter");
  const preview = await serve(t, dir, "preview", "talk.adoc", "--to", "revealjs");
  await withBrowser(async page => {
    await watchSlides(page);
    for (const url of [shared, one, presenter, preview]) {
      await openSlides(page, url);
      const cover = page.locator(".title-slide");
      assert.equal(await cover.locator(".author").textContent(), "山田 太郎");
      const org = cover.locator(".orgname");
      assert.equal(await org.textContent(), organization);
      assert.ok(await org.evaluate(el => el.scrollWidth <= el.clientWidth && el.clientHeight > parseFloat(getComputedStyle(el).lineHeight)));
      await page.keyboard.press("ArrowRight");
      await page.locator("#types.present").waitFor();
      await checkAdmonitions(page.locator("#types .slide-content"));
      if (url === shared) {
        const warning = page.locator("#types .slide-content .admonition-warning > .title");
        assert.equal(await warning.evaluate(el => getComputedStyle(el).color), "rgb(146, 33, 61)");
      }
      await page.keyboard.press("ArrowRight");
      const details = page.locator("#details.present .admonition");
      await details.waitFor();
      assert.equal(await details.locator(".title").textContent(), "補足");
      assert.equal(await details.locator("p").count(), 2);
      assert.ok(await details.evaluate(el => el.scrollWidth <= el.clientWidth));
    }
    await page.emulateMedia({ media: "print" });
    await openSlides(page, one + "?print-pdf");
    await page.locator(".pdf-page #types").waitFor();
    await checkAdmonitions(page.locator("#types .slide-content"));
    const pdf = await page.pdf({ printBackground: true, preferCSSPageSize: true });
    assert.equal(pdf.subarray(0, 5).toString(), "%PDF-");

    const restricted = await page.context().newPage();
    await watchSlides(restricted, true);
    await openSlides(restricted, presenter);
    await restricted.keyboard.press("ArrowRight");
    await restricted.locator("#types.present").waitFor();
    const popup = restricted.waitForEvent("popup");
    await restricted.evaluate(() => { Reveal.getPlugin("notes").open(); });
    const speaker = await popup;
    await speaker.waitForFunction(() => Boolean(document.querySelector(".speaker-controls-notes link[rel=stylesheet]")?.sheet));
    await checkAdmonitions(speaker.locator(".speaker-controls-notes"));
  });
});

for (const audience of ["public", "presenter"]) {
  test("slide overflow in " + audience + " preview survives errors and clears after editing", async t => {
    const header = "= Cover\n:slides-aspect-ratio: 16:9\n\n";
    const focus = "[#focus]\n== Focus\n\n[%step]\n* First\n* Second\n\n";
    // Push the vertical group beyond Reveal's view distance. Both its parent
    // stack and the overflowing child start outside the current slide.
    const spacer = Array.from({ length: 6 }, (_, i) => "== Short " + i + "\n\n").join("");
    const original = header + "Cover text.\n\n".repeat(15) + focus + spacer + `== Parent

[#tall-column.columns]
=== Columns

[.column]
--
[%step]
${"* Item\n".repeat(16)}--

[.column]
--
Short text.
--

[#tall-footnotes]
== Notes

${"footnote:[Detail.]\n".repeat(24)}
`;
    const dir = await manuscript(t, original);
    const url = await serve(t, dir, "preview", "talk.adoc", "--to", "revealjs", "--audience", audience);
    await withBrowser(async page => {
      await watchSlides(page);
      await openSlides(page, url + "#/focus/0");
      const diagnostics = page.locator(".slides-diagnostics");
      await diagnostics.filter({ hasText: "slides-overflow" }).waitFor();
      const cover = await page.locator("section.title-slide").getAttribute("id");
      const warnings = await diagnostics.innerText();
      assert.deepEqual(await page.locator(".slide-body[data-overflow]").evaluateAll(
        nodes => nodes.map(node => node.parentElement.id)), [cover, "tall-column", "tall-footnotes"]);
      for (const id of [cover, "tall-column", "tall-footnotes"]) assert.ok(warnings.includes(id), warnings);
      assert.equal(await page.locator("#tall-column").evaluate(node => node.closest(".stack").offsetHeight), 0);
      assert.equal(await page.locator("#tall-column .fragment.visible").count(), 0);
      assert.equal(await page.locator("#focus.present .fragment.visible").count(), 1);
      assert.equal(new URL(page.url()).hash, "#/focus/0");

      // A theme can reserve space for a step only once it appears.
      await page.addStyleTag({ content: "#focus .fragment.visible:last-child { min-height: 900px; }" });
      await page.keyboard.press("ArrowRight");
      await page.locator("#focus .slide-body[data-overflow]").waitFor();
      await page.keyboard.press("ArrowLeft");
      await page.locator("#focus .slide-body:not([data-overflow])").waitFor();

      // A responsive theme can change the available space without changing the source.
      await page.addStyleTag({ content: "@media (max-width: 900px) { #focus .slide-content { min-height: 900px; } }" });
      await page.setViewportSize({ width: 800, height: 600 });
      await page.locator("#focus .slide-body[data-overflow]").waitFor();
      assert.equal(await page.locator("#focus.present .fragment.visible").count(), 1);
      await page.setViewportSize({ width: 1280, height: 720 });
      await page.locator("#focus .slide-body:not([data-overflow])").waitFor();

      const path = join(dir, "talk.adoc");
      await writeFile(path, original.replace("16:9", "invalid"));
      await diagnostics.filter({ hasText: "slides-invalid-aspect-ratio" }).waitFor();
      assert.match(await diagnostics.innerText(), /slides-overflow/);
      assert.equal(await page.locator("#focus.present .fragment.visible").count(), 1);

      await writeFile(path, header + focus + "[#fixed]\n== Fits now\n");
      await page.waitForFunction(() => window.deckReady && document.getElementById("fixed"));
      await diagnostics.waitFor({ state: "hidden" });
      assert.equal(await page.locator(".slide-body[data-overflow]").count(), 0);
      assert.equal(await page.locator("#focus.present .fragment.visible").count(), 1);

      // Reveal reconstructs the slide elements on leaving the narrow scroll view.
      await page.addStyleTag({ content: "@media (max-width: 900px) { #fixed .slide-content { min-height: 900px; } }" });
      await page.setViewportSize({ width: 380, height: 720 });
      await page.waitForFunction(() => Reveal.isScrollView());
      await diagnostics.filter({ hasText: "fixed" }).waitFor();
      await page.setViewportSize({ width: 1280, height: 720 });
      await page.waitForFunction(() => !Reveal.isScrollView());
      await diagnostics.waitFor({ state: "hidden" });
      await page.setViewportSize({ width: 800, height: 720 });
      await diagnostics.filter({ hasText: "fixed" }).waitFor();
    });
  });
}

test("static slides keep all overflow content across printed PDF pages", async t => {
  const lines = Array.from({ length: 42 }, (_, i) => "ROW" + i + "END");
  const dir = await manuscript(t, "= Deck\n:slides-aspect-ratio: 16:9\n\n== Long slide\n\n"
    + lines.join("\n\n") + "\n\n[%step]\n* FINALSTEP\n\n[.notes]\n--\nPRIVATE\n--\n");
  const convert = (...args) => execFileSync(cli, ["convert", "talk.adoc", "--to", "revealjs", ...args],
    { cwd: dir, timeout: 10_000 });
  convert("--output", "deck");
  await writeFile(join(dir, "deck.html"), convert("--single-file"));
  await withBrowser(async page => {
    await watchSlides(page);
    for (const file of ["deck/index.html", "deck.html"]) {
      await openSlides(page, pathToFileURL(join(dir, file)).href);
      assert.equal(await page.locator(".slides-diagnostics, [data-overflow]").count(), 0);
    }
    await page.emulateMedia({ media: "print" });
    await openSlides(page, pathToFileURL(join(dir, "deck.html")).href + "?print-pdf");
    await page.locator(".pdf-page .fragment").waitFor();
    const pdf = await page.pdf({ printBackground: true, preferCSSPageSize: true });
    const text = execFileSync("pdftotext", ["-", "-"], { input: pdf, encoding: "utf8" });
    assert.ok(text.split("\f").filter(part => part.includes("ROW")).length > 1);
    assert.deepEqual(text.match(/ROW\d+END|FINALSTEP/g), [...lines, "FINALSTEP"]);
    assert.doesNotMatch(text, /PRIVATE|slides-overflow/);
  });
});
