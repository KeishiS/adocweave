import assert from "node:assert/strict";
import { createRequire } from "node:module";

export async function withBrowser(run) {
  const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE);
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM,
    // Chromium's profile socket must fit the Unix socket path limit.
    env: { ...process.env, TMPDIR: "/tmp", FONTCONFIG_FILE: process.env.BROWSER_FONTS },
    timeout: 20_000,
  });
  try {
    const context = await browser.newContext();
    context.setDefaultTimeout(15_000);
    const errors = [];
    context.on("weberror", event => errors.push(event.error().message));
    await run(await context.newPage());
    assert.deepEqual(errors, [], "Uncaught browser errors: " + errors.join("\n"));
  } finally {
    await browser.close();
  }
}
