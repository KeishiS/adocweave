# Changelog

## [0.2.1] - 2026-12-27

### Type declarations

- TypeScript declarations are generated from the Rust request and response types. Bibliography items still require a string ID, and citation formatting remains a discriminated union. The JSON protocol stays at schema 3.

## [0.2.0] - 2026-12-26

### Initial release

- AdocWeave CLI 0.62.0 uses this helper to render LaTeX as static SVG and format citations and bibliographies with CSL. Install it on the machine that builds the slides. Viewers need neither Node.js nor the helper.
- Equations and citations have independent numbering and references in the slide body and presenter notes. Footnotes support unnumbered inline math and references to equations outside footnotes in the same scope.
- Complete expressions and stretched delimiters render in a single SVG per equation. The helper bundles its runtime dependencies and returns notices for the libraries and fonts in use.

### Compatibility

Use Node.js 24.19.0 or later. If you already set `--slides-helper` or `ADOCWEAVE_SLIDES_HELPER`, point it at the 0.2.0 executable or its `bin.mjs`.

Direct callers send one JSON request with `schemaVersion: 3` and a required `extensions` array. Use `[]` for the default math features or select `color`, `cancel` and `mathtools`. A failed request returns diagnostics without partial results. See `protocol.d.mts` for the request and response types.

[0.2.0]: https://github.com/KeishiS/adocweave/tree/slides-helper/v0.2.0
