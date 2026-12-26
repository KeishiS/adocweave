import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join } from "node:path";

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

export async function withStaticSite(directory, base, run) {
  const types = new Map([
    [".html", "text/html; charset=utf-8"],
    [".js", "text/javascript"],
    [".mjs", "text/javascript"],
    [".wasm", "application/wasm"],
  ]);
  const files = new Map();
  for (const path of readdirSync(directory, { recursive: true })) {
    if (types.has(extname(path))) files.set(base + path, path);
  }
  const server = createServer((req, res) => {
    const file = files.get(req.url.split("?")[0]);
    if (!file) return res.writeHead(404).end();
    res.writeHead(200, {
      "Cache-Control": "no-store",
      "Content-Type": types.get(extname(file)),
      "Content-Security-Policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'",
      "X-Content-Type-Options": "nosniff",
    });
    res.end(readFileSync(join(directory, file)));
  });
  await new Promise((ready, reject) => server.once("error", reject).listen(0, "127.0.0.1", ready));
  try {
    await withBrowser(page => run(page, "http://127.0.0.1:" + server.address().port + base));
  } finally {
    server.close();
  }
}
