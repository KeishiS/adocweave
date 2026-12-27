# Changelog

## [0.59.0] - 2026-12-27

### Breaking changes and migration

Upgrade the Worker, WASM files and TypeScript declarations together. The public schema changes from 20 to 22 and the Worker protocol from 3 to 4.

- List the results you want in `products`. The old object form, empty arrays, duplicate names and unknown names are rejected. The response still contains only the requested results.
- Move `source.syntaxMode` to `settings.syntaxMode`, diagnostic rules to `settings.lint.rules` and shared HTML options to `settings.html`. Replace `roles.allowed` with `settings.html.roles`. Invalid role names are rejected.
- Use `overrides` for a single request. Set `enabled: true` explicitly to enable a disabled rule. Changing severity alone preserves the existing enablement.
- Move `maxDiagnostics`, `protectedAttributes`, `authoredUrls`, `safeMode`, `allowedSchemes`, `includes` and host-specific HTML options such as `renderDocumentTitle` and `sectionHeadingLevel` to `policy`. Use `policy.unknownRole` for the former `roles.unknown`.

### Shared settings

Pass the original text of a version 3 `.adocweave.json` file to `parseConfig` in Node.js or `client.parseConfig` in the browser. The returned `settings` can be reused. `projectOnly` lists native settings by name. Parsing the configuration does not open files or fetch URLs.

```js
import { analyze, parseConfig } from "@adocweave/wasm/direct";

const { settings } = await parseConfig('{"schemaVersion":3,"settings":{"html":{"roles":["memo"]}}}');
const { html, diagnostics } = await analyze({
  source: { text: "[.memo]\nUse kbd:[Ctrl+C]." },
  products: ["html", "diagnostics"],
  settings,
  overrides: { html: { renderUiMacros: true } }
});
```

### HTML and input handling

- Enable `settings.html.renderUiMacros` for `kbd`, `span.button` and `span.menu` with the full menu path. Enable `settings.html.preserveCjkMacroSpace` to retain an explicit space before an inline macro after CJK text. Both default to `false`.
- Read `data-checked` on `span.checklist-marker` for the strings `"true"` and `"false"`. The markers remain static and keep their visible symbols.
- Both public clients capture the request when `analyze` is called. Supply plain objects and string enum values. Sparse arrays and arrays in place of objects are rejected with `invalid-request`. Use the package entry points for all requests.

## [0.56.1] - 2026-12-27

### Fixed

- When `html` and `diagnostics` report the same unresolved local reference or malformed reference, the analysis rule now controls the single diagnostic. Rendering-only issues, including references that need host resolution, remain separate.
- `maxDiagnostics` now caps the combined result in source order, including render-only diagnostics. Set it to `0` to return an empty array while still generating HTML. The Worker and `direct` entry points keep protocol schema 20.

## [0.56.0] - 2026-12-26

### Breaking changes and migration

- The public protocol now uses schema 20. When upgrading from 0.54.1 (schema 16) or development builds using schemas 17–19, replace `worker/` and `wasm/` together and rebuild your app with the matching TypeScript declarations.
- Remove `canonicalAst` from `products`, even if set to `false`. Both Worker and direct calls reject the entire request with `invalid-request` if this key is present. Use `document` for headings and references, `attributeOccurrences` for attribute definitions, or `syntax` for a text description of syntax and token ranges. The full JSON tree of nested blocks and inline nodes has no WebAssembly equivalent.
- Handle `"asciimath"` in `MathLanguage`. Generic `stem` uses the attribute value at each formula. An unset or empty value selects AsciiMath. Use `:stem: latexmath` or `latexmath:[x^2]` for LaTeX. The `sourceRange` of a block formula now includes its metadata. Use `contentRange` for the expression alone.
- Update CSS selectors for titled paragraphs, lists, math, passthrough blocks and unstyled quotes. Their IDs and allowed role classes now belong to `div.titled-block`. Untitled unstyled quotes with an ID or allowed role gain a plain `div`. Titled literal paragraphs use `figure.literal-block` and `figcaption`.

For a table of contents, look up each heading by ID. Include `displayTitle` when constructing `StructuredHeading` values.

```javascript
import { analyze } from "@adocweave/wasm/direct";

const { document } = await analyze({
  source: { text: "= Notes\n\n== First *draft*" },
  products: { document: true },
});
const labels = new Map(document.structure.headings.map(h => [h.id, h.displayTitle]));
console.log(labels.get(document.structure.toc[0].id)); // First draft
```

### Added

- Set `products.html` to `{ renderDocumentTitle: false, sectionHeadingLevel: "h2" }` to embed an article. Add `bibliographyLabels: true` to show bracketed labels on manual entries and their automatic references. All three settings are optional.
- Request `headerAttributes` and `finalAttributes` for resolved name/value pairs at the end of the header and document. Pass each result to `new Map()`. See `example/article.mjs` for a complete page.
- Both entry points export `SourceIndex`. Use `new SourceIndex(text).positionAt(byteOffset)` to get a zero-based line and UTF-16 column, or pass `"utf-8"` as the second argument for a byte column.

### Fixed

- Block titles retain their inline links, footnotes, citations and formulas. Captions can contain inline elements. Comment titles no longer affect counters or references. Verse paragraphs keep their line breaks when the body contains only paragraphs.
- HTML omits a single space or soft line break before inline macros following CJK text, including `pass:` and `stem:`.
- Math blocks recognize styles combined with IDs, roles and options. A section heading or math block ends a titleless document header. Leave a blank line before a following body attribute.

## [0.54.1] - 2026-08-30

### Breaking changes

- The Worker and direct entry points now use one `analyze({ source, products, resources? })` request and result contract. Results contain only the requested products.
- `projection` is renamed to `document`, whose result type is `DocumentView`. The former `products`, `parse`, and `renderDiagnostics` result fields are removed.
- The former `process` and separate `preprocess` entry points are removed. `AnalyzeRequest` requires a `source` object and a non-empty `products` object; unknown fields, invalid enum values, `null`, and `false` product values are rejected.
- Worker cancellation and all other Worker or direct-entry failures now use `AdocWeaveError`. Cancellation no longer uses `DOMException`, and errors are no longer thrown as JSON strings.
- The public `WASM_PACKAGE_VERSION` export has been removed. Read the installed package version from package metadata when needed; it is not a runtime compatibility signal.
- WebAssembly package releases now use their own `wasm/vX.Y.Z` tags and are published directly to npm instead of being attached to the native GitHub Release.

### Migration

Replace the former top-level fields with the structured request: move `sourceId` to `source.id`, syntax settings to `source`, diagnostic settings to `products.diagnostics`, HTML settings to `products.html`, and resolved inputs to `resources`.

Before:

```javascript
const result = await analyze({
  sourceId: "guide.adoc",
  source,
  products: { html: true, projection: true },
  renderPolicy: { documentMode: "fragment" },
});
```

After:

```javascript
const result = await analyze({
  source: { id: "guide.adoc", text: source },
  products: {
    html: { documentMode: "fragment" },
    document: true,
  },
});
```

Check whether a requested product field exists before reading it, and catch `AdocWeaveError` for cancellation and other failures.

### Maintenance

- Package sources now live under `packages/wasm` together with the package manifest, README, and changelog.
