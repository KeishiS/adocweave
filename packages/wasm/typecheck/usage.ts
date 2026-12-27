import {
  AdocWeaveClient,
  SourceIndex,
  AdocWeaveError,
  type AdocWeaveLifecycleErrorCode,
  type AnalyzeRequest,
  PROTOCOL_SCHEMA_VERSION,
  defaultAssetUrls,
  isAdocWeaveLifecycleError,
} from "../index.mjs";

const lifecycleCodes = {
  "cancelled": true,
  "analysis-in-progress": true,
  "disposed": true,
  "unsupported-worker-protocol": true,
  "wasm-trapped": true,
  "worker-failed": true,
} satisfies Record<AdocWeaveLifecycleErrorCode, true>;
void lifecycleCodes;

declare const unknownError: unknown;
if (isAdocWeaveLifecycleError(unknownError)) {
  const lifecycleCode: AdocWeaveLifecycleErrorCode = unknownError.code;
  void lifecycleCode;
}

const client = new AdocWeaveClient({
  ...defaultAssetUrls(new URL("../worker/index.mjs", import.meta.url)),
});

async function render(source: string) {
  const index = new SourceIndex(source);
  try {
    const result = await client.analyze({
      source: { text: source, id: "editor.adoc" },
      products: {
        html: {
          activeUrls: { allowedSchemes: ["http", "https"] },
          documentMode: "fragment",
          renderDocumentTitle: false,
          bibliographyLabels: true,
          renderUiMacros: true,
          preserveCjkMacroSpace: true,
          sectionHeadingLevel: "h2",
        },
        diagnostics: true,
        syntax: true,
        document: true,
        headerAttributes: true,
        finalAttributes: true,
      },
    });
    for (const issue of result.diagnostics ?? []) {
      console.log(index.positionAt(issue.range.start), issue.message);
    }
    console.log(result.syntax, result.html, result.document?.formulas[0]?.source, result.diagnostics);
    // @ts-expect-error The old syntax tree is no longer returned.
    void result.canonicalAst;
    const attributes = new Map(result.headerAttributes);
    console.log(attributes.get("category"), result.document?.structure.headings[0]?.displayTitle);
  } catch (error) {
    if (error instanceof AdocWeaveError) console.error(error.code);
  }
}

void render("= Typed");
// @ts-expect-error A request cannot select the removed syntax tree.
void client.analyze({ source: { text: "Text" }, products: { syntax: true, canonicalAst: true } });
const request: AnalyzeRequest = {
  source: { text: "include::part.adoc[]" },
  products: { html: true },
  resources: { documents: { "part.adoc": "Text" } },
};
void client.analyze(request, { signal: new AbortController().signal });
const renderDefaultsRequest: AnalyzeRequest = {
  source: { text: "Text" },
  products: { html: true },
  resources: {
    references: [{
      sourceStart: 0,
      sourceEnd: 1,
      outcome: { status: "resolved", href: "https://example.test" },
    }],
    assets: [{
      sourceStart: 1,
      sourceEnd: 2,
      outcome: {
        status: "resolved",
        href: "https://example.test/a",
        mediaType: "text/plain",
        byteLength: 42,
      },
    }],
    citations: [{ sourceStart: 2, sourceEnd: 3, outcome: { status: "resolved" } }],
    bibliography: { title: "References" },
  },
};
void client.analyze(renderDefaultsRequest);
const explicitUndefinedRequest: AnalyzeRequest = {
  source: { text: "Text", attributes: undefined },
  products: { diagnostics: { protectedAttributes: undefined }, html: true },
  resources: {
    references: [{
      sourceStart: 0,
      sourceEnd: 1,
      outcome: {
        status: "resolved",
        href: "https://example.test",
        notices: undefined,
      },
    }],
    citations: [{
      sourceStart: 1,
      sourceEnd: 2,
      outcome: { status: "resolved", segments: undefined },
    }],
    bibliography: { title: "References", entries: undefined },
  },
};
void client.analyze(explicitUndefinedRequest);
const invalidSourceAttribute: AnalyzeRequest = {
  source: {
    text: "Text",
    attributes: {
      // @ts-expect-error Attribute map entries accept string or null, not undefined.
      invalid: undefined,
    },
  },
  products: { html: true },
};
const invalidProtectedAttribute: AnalyzeRequest = {
  source: { text: "Text" },
  products: {
    diagnostics: {
      protectedAttributes: {
        // @ts-expect-error Protected attribute entries accept string or null, not undefined.
        invalid: undefined,
      },
    },
  },
};
void invalidSourceAttribute;
void invalidProtectedAttribute;
console.log(PROTOCOL_SCHEMA_VERSION);
client.dispose();
