import * as direct from "../direct.mjs";
import {
  AdocWeaveClient,
  SourceIndex,
  AdocWeaveError,
  type AdocWeaveLifecycleErrorCode,
  type AnalyzeRequest,
  type ParsedConfig,
  type Settings,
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
    const config: ParsedConfig = await client.parseConfig('{"schemaVersion":3}', {
      signal: new AbortController().signal,
    });
    const overrides: Settings = {
      syntaxMode: "permissive",
      lint: {
        rules: { "macro-boundary": { enabled: true, severity: "warning" } },
        maxLineLength: 90, maxConsecutiveBlankLines: 2,
      },
      html: {
        documentMode: "fragment", roles: ["memo"], bibliographyLabels: true,
        renderUiMacros: true, preserveCjkMacroSpace: true,
      },
    };
    const result = await client.analyze({
      source: { text: source, id: "editor.adoc" },
      products: ["html", "diagnostics", "syntax", "document", "headerAttributes", "finalAttributes"],
      settings: config.settings,
      overrides,
      policy: {
        activeUrls: { allowedSchemes: ["http", "https"] },
        renderDocumentTitle: false, sectionHeadingLevel: "h2",
        unknownRole: "diagnostic", maxDiagnostics: 50,
      },
    });
    const { settings, projectOnly } = await direct.parseConfig('{"schemaVersion":3}');
    console.log(projectOnly, await direct.analyze({ source: { text: source }, products: ["html"], settings }));
    const local = await direct.createDirectAnalyzer();
    const localConfig: ParsedConfig = local.parseConfig('{"schemaVersion":3}');
    void localConfig;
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
// @ts-expect-error Result selection no longer embeds settings.
void client.analyze({ source: { text: "Text" }, products: { html: true } });
// @ts-expect-error The caller controls the diagnostic count, not the configuration.
void client.analyze({ source: { text: "Text" }, products: ["diagnostics"], settings: { lint: { maxDiagnostics: 1 } } });
// @ts-expect-error A request cannot select the removed syntax tree.
void client.analyze({ source: { text: "Text" }, products: ["syntax", "canonicalAst"] });
const request: AnalyzeRequest = {
  source: { text: "include::part.adoc[]" },
  products: ["html"],
  resources: { documents: { "part.adoc": "Text" } },
};
void client.analyze(request, { signal: new AbortController().signal });
const renderDefaultsRequest: AnalyzeRequest = {
  source: { text: "Text" },
  products: ["html"],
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
  products: ["diagnostics", "html"],
  policy: { protectedAttributes: undefined },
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
  products: ["html"],
};
const invalidProtectedAttribute: AnalyzeRequest = {
  source: { text: "Text" },
  products: ["diagnostics"],
  policy: {
    protectedAttributes: {
      // @ts-expect-error Protected attribute entries accept string or null, not undefined.
      invalid: undefined,
    },
  },
};
void invalidSourceAttribute;
void invalidProtectedAttribute;
console.log(PROTOCOL_SCHEMA_VERSION);
client.dispose();
