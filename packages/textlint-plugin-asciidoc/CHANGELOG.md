# Changelog

## [0.54.2] - 2026-12-26

### Fixed

- Prose rules now skip explicit AsciiMath formulas and math blocks whose style shares a line with an ID, role or option. Inline formulas keep their original ranges in `Code` nodes.
- Titles on comment blocks no longer participate in prose linting or affect footnotes, references or counters. The Processor still receives the original text of lint-control comments.

The Processor API and TxtAST types are unchanged.

## [0.54.0] - 2026-08-30

### Breaking changes

- Releases now use independent `textlint-plugin-asciidoc/vX.Y.Z` tags and publish directly to npm instead of using the native GitHub Release.

### Maintenance

- `package.json` and this changelog now define the package version and release history independently of the Cargo workspace.
