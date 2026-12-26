import { AdocWeaveClient, AdocWeaveError, defaultAssetUrls } from "@adocweave/wasm";

const entry = new URL(`${import.meta.env.BASE_URL}worker/index.mjs`, location.origin);
const client = new AdocWeaveClient(defaultAssetUrls(entry));
const source = document.querySelector("textarea");
const status = document.querySelector("output");
const preview = document.querySelector("iframe");
if (!source || !status || !preview) throw new Error("Missing preview controls");
let active: AbortController | undefined;

source.addEventListener("input", async () => {
  active?.abort();
  const controller = new AbortController();
  active = controller;
  status.value = "loading";
  try {
    const { html } = await client.analyze(
      {
        source: { text: source.value, attributes: { toc: "" } },
        products: { html: { sectionHeadingLevel: "h2" } },
      },
      { signal: controller.signal },
    );
    if (html === undefined) throw new Error("No rendered HTML");
    if (active !== controller) return;
    // Keep fragment links in the preview instead of navigating to the host page.
    preview.srcdoc = `<base href="about:srcdoc">${html}`;
    status.value = "ready";
  } catch (error) {
    if (error instanceof AdocWeaveError && error.code === "cancelled") {
      status.dataset.cancelled = "true";
    } else {
      status.value = `error: ${String(error)}`;
    }
  }
});
