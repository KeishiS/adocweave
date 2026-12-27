# Changelog

This changelog covers the native `adocweave` executable and the public Rust APIs. See the
separate changelogs for the
[WebAssembly package](https://github.com/KeishiS/adocweave/blob/main/packages/wasm/CHANGELOG.md),
[textlint plugin](https://github.com/KeishiS/adocweave/blob/main/packages/textlint-plugin-asciidoc/CHANGELOG.md),
[slides helper](https://github.com/KeishiS/adocweave/blob/main/packages/slides-helper/CHANGELOG.md),
[VS Code extension](https://github.com/KeishiS/adocweave/blob/main/editors/vscode/CHANGELOG.md), and
[Zed extension](https://github.com/KeishiS/adocweave/blob/main/editors/zed/CHANGELOG.md).

## [0.65.0] - 2026-12-27

### Main changes

- Conversion and checks analyze the expanded document without first analyzing unused source text. Formatting validates includes but only analyzes the original. Cancellation also reaches the analysis after expansion.
- JSON diagnostics now include `sourceId` for related locations and edits. A fix with `applicable: false` cannot be applied directly to the original source. Multi-file JSON and SARIF are assembled once per command.
- Preview respects reference diagnostics configured by analysis. Slide preview uses the same audience selection as conversion before opening images, styles or helper inputs. Use `check --project-root .` to inspect links throughout the source.
- Preview can recover when a missing authorized directory or asset appears. A valid local path and a malformed reference to the same path are checked independently.

### Rust API and migration

- Replace `ProjectRequest.apply_safe_fixes` and `ProjectResourceSelection` with `ProjectRequest.purpose`. Match `ProjectAnalysis` for the requested result. `Inspect` retains the original analysis when expansion fails. Use `ProjectExpandedAnalysis::diagnostics()` for mapped diagnostics and local targets. Slide checks are part of project processing.
- Prepare `HtmlSlideSelections` against the document, then pass the resulting `HtmlSlidePlan` to `render_slide_regions`. Pass an observation vector to `ProjectAuthority::read_binary_resources` to retain the dependencies acquired before a failure.

## [0.64.0] - 2026-12-27

### Breaking changes and migration

- The CLI and language server now load the nearest `.adocweave.json`. Replace `.adocweave.toml` with strict JSON containing `"schemaVersion": 3`. Old filenames are no longer discovered. The CLI still supports `--config FILE` and `--no-config`.
- Put `syntaxMode`, `lint` and `html` under `settings`. Use camelCase names and `html.documentMode` with `"fragment"` or `"complete"`. These settings also work in WebAssembly. Omitting either rule field preserves its current value.
- Move attributes, resource restrictions, local targets, formatting, terminal colors, stylesheets and math extensions under `project`. Use `project.maxLintDiagnostics` for the native lint limit. See the [configuration examples](https://github.com/KeishiS/adocweave/blob/v0.64.0/docs/user-guide/project-configuration.adoc).
- `config show` now groups effective values under `settings` and `project`. Attribute values remain redacted. Rust callers should handle `ProjectConfigErrorCode::InvalidJson` in place of `InvalidToml` and can validate JSON text with `adocweave_settings::parse` without filesystem access.

## [0.63.0] - 2026-12-27

### Main changes

- Run `adocweave check --project-root . --check-xref-anchors README.adoc docs` to check IDs in other AsciiDoc files selected by the same command. Missing IDs are warnings. Targets outside the selection are reported as unchecked. No additional documents are loaded.
- Regular HTML exposes the state of each static checklist marker as `data-checked="true"` or `data-checked="false"`. The symbols and class names are unchanged.
- Under `[html]`, set `render-ui-macros = true` to distinguish keyboard shortcuts, buttons and menu paths from ordinary code. Set `preserve-cjk-macro-space = true` to keep an explicit space before an inline macro after CJK text. Both default to `false`. Soft wraps, forced breaks, terminal output and slides keep their existing behavior.

### Rust API

- Struct literals for `RenderPolicy` now require `preserve_cjk_macro_space`. Set it to `false` or use `..RenderPolicy::default()` to keep the previous behavior.

### Migration

- Project settings still use schema version 2. Upgrade the CLI and the executable used by your editor before adding the new settings. Older versions reject the new keys even when set to `false`.

## [0.62.1] - 2026-12-27

### Fixed

- `adocweave config show` now includes the effective HTML role allowlist in `html.roles`. For example, `memo` appears as `memo` even though the generated CSS class is `role-memo`. The array is empty when no roles are allowed. Attribute values remain redacted.

## [0.62.0] - 2026-12-26

### Main changes

AdocWeave can now turn an AsciiDoc manuscript into an offline reveal.js presentation. The same executable provides the CLI and the language server.

```console
adocweave check --to revealjs talk.adoc
adocweave preview --to revealjs talk.adoc
adocweave convert --to revealjs talk.adoc --output dist/talk
adocweave convert --to revealjs talk.adoc --single-file > talk.html
```

- **Sharing slides.** Preview defaults to the presenter view. Conversion defaults to public slides and removes speaker notes before collecting their images, equations and citations. Use `--audience public` to preview what you will share. Keep presenter directories private. Single-file output is always public.
- **Authoring.** Arrange slides horizontally or vertically, use two columns and reveal steps, and link to slides by ID. The cover uses the author line or the `author` attribute, followed by `orgname`. The default theme distinguishes five kinds of admonitions in both slides and speaker notes.
- **Checking.** Use `check --to revealjs` to check structure without rendering. Add `:adocweave-target: revealjs` to the document header to enable the same checks in the editor and in ordinary `check` runs. Preview also flags pages that overflow with the current fonts and aspect ratio. These warnings stay out of exported slides and PDFs.
- **Equations and references.** LaTeX renders to static SVG. Supply local CSL-JSON with `--bibliography` to format citations and generate a bibliography. The default numeric style and US English locale can be changed with `--csl-style` and `--csl-locale`. Keep hand-written and generated bibliographies separate. Body and notes use independent numbering.
- **Display and printing.** Use `:slides-aspect-ratio: 16:9` for a fixed shape or omit it to use the screen ratio. Open the public HTML with `?print-pdf` in Chromium to print all steps together. Long content continues onto additional pages. See the [slide guide](https://github.com/KeishiS/adocweave/blob/v0.62.0/docs/user-guide/slides.adoc) for examples, local CSS and SVG preparation.
- **Output directories.** Use a dedicated directory for each audience. Updates remove obsolete managed assets and protect unknown or modified files. `adocweave serve` verifies the saved presentation and serves only its registered files.
- **Ordinary HTML.** Set `bibliography-labels = true` in `[html]` to print the same bracketed labels on automatic references and their hand-written bibliography entries.

### Migration

- **Installing from Nix.** The flake now provides only the development shell on x86-64 Linux. For users of `nix run`, `nix profile install` or the Nix package previously cached on Cachix, [install the ZIP for your platform](https://github.com/KeishiS/adocweave/blob/v0.62.0/docs/user-guide/release-installation.adoc) or build with `cargo build --locked -p adocweave`. Keep the previous executable until you have updated `PATH` and any explicit editor paths and verified `adocweave --version`.
- **Project settings.** The configuration schema stays at version 2. Upgrade the CLI and the executable used by your editor before adding `[math]` or `html.bibliography-labels`. Remove these additions before returning to 0.58.0.
- **Math notation.** Generic `stem` follows the attribute at the formula's source position, including changes in included files. `latexmath`, `latex` and `tex` select LaTeX. An unset, empty or other value selects AsciiMath. If you relied on implicit LaTeX, set `:stem: latexmath` or use `latexmath:[...]` or `[latexmath]` explicitly. Slides require LaTeX.
- **Optional slide helper.** Only authors using LaTeX or CSL on slides need Node.js 24.19.0 or later and `@adocweave/slides-helper@0.2.0`. Install it with `npm install --global --ignore-scripts @adocweave/slides-helper@0.2.0`. Update any `--slides-helper` or `ADOCWEAVE_SLIDES_HELPER` override. The CLI requires helper protocol 3. The `math.extensions` setting can enable `color`, `cancel` and `mathtools`. Viewers need no helper.
- **Stylesheets.** For titled paragraphs, lists, math, passthroughs and unstyled quote containers, target `div.titled-block` for the title, ID and allowed roles. Structural classes such as `lead` remain on the inner body. Untitled unstyled quotes with an ID or role gain a plain `div`. Titled literal paragraphs use `figure.literal-block`. Captions can contain inline elements.
- **Scripts.** `convert` now reports HTML rendering diagnostics on standard error with the original file and position. Rendering errors exit with status 1. Warnings alone still succeed.
- **WebAssembly.** The separately distributed [WebAssembly package](https://github.com/KeishiS/adocweave/blob/v0.62.0/packages/wasm/CHANGELOG.md) moves from schema 16 in 0.54.1 to schema 20 in 0.56.0. Update the Worker, WebAssembly and TypeScript declarations together. Remove `products.canonicalAst`, including any `false` value.

### Fixed

- A section heading or math block ends the header in a document without a title. Leave a blank line before a following body attribute. Math styles now work alongside IDs, roles and options.
- HTML and terminal output preserve block titles and omit a single separating space or soft line break before inline macros following CJK text, including `pass:` and `stem:`. Hard breaks and source offsets are unchanged.
- Captions retain links, footnotes, citations and formulas. Paragraph-only verse bodies keep their line breaks. Comment titles no longer affect counters or references.
- HTML preview can poll for updates under its content security policy. Failed slide rebuilds keep the last successful presentation visible. Slide navigation works when the browser blocks URL updates, but a reload cannot restore a move that was never recorded.
- SVG diagnostics identify rejected markup or CSS and its location when available. On Unix, interrupting conversion also stops the helper's process group. The native build includes the Tokio fix for RUSTSEC-2026-0386.

### Rust API

- For explicit `RenderPolicy` literals, add `bibliography_labels: false` and `section_heading_level: SectionHeadingLevel::H1` or use `..RenderPolicy::default()`. Use `H2` to shift headings down one level independently of `render_document_title`. `output::projection::heading_text` returns the resolved plain heading text.
- Update exhaustive matches for `MathLanguage::AsciiMath`, `RenderInputDomain::{Math, RichCitation}`, `ProjectConfigErrorCode::InvalidMathExtension` and `ProjectObservationKind::BinaryContentsNoSymlinks`. `InlineFormula` gains `uses_stem_attribute`. Math block `range` includes the metadata, while `content_range` covers the formula alone.
- `semantic::Document` provides an index, block access and footnote bodies. Comment blocks expose `metadata.title == None`. The source and syntax tree still retain the title.
- Use `render_regions` and `render_slide_regions` for selected content and scoped footnotes. `RenderInputs` accepts validated math and citation data. `with_embedded_images` accepts host-verified image data while retaining the original URL policy.
- `adocweave_project::slides` shares layout and diagnostics between callers. `open_managed_bundle` and `save_managed_bundle` handle saved presentations. Use `ProjectConfig::math_extensions()` for enabled extensions.
- In `adocweave-wasm`, update struct literals for `HtmlOptions`, `ProductRequest`, `AnalyzeResult` and `StructuredHeading`. Remove `canonical_ast` from requests and results. Headings include `display_title`, and clients can request header and final attributes.

## [0.58.0] - 2026-09-20

### Main changes

- `adocweave view` renders an AsciiDoc document for reading in a terminal. Headings, paragraphs, lists, tables, admonitions, quotations, and source blocks are laid out for the width of the page, with indentation, markers, and rules that read without any color. Standard input is accepted as `-`.
- `view` takes the wrap width from `--width`, then `COLUMNS`, then the terminal, and falls back to 80 columns when standard output is not a terminal.
- What a terminal cannot show is named rather than dropped: a picture, a video, and a sound become a short placeholder, a formula is shown as its source, a link is followed by its address, and a note carries a number that leads to its text at the end of the page.
- Human-readable color now honors `NO_COLOR`. With `--color auto`, `view`, `check`, and `format --diff` produce plain output when `NO_COLOR` is set to a non-empty value. `--color always` still produces color.
- Output whose reader closes early, as `adocweave view manual.adoc | head` does, now exits successfully instead of reporting a write failure.
- `view` hands a page longer than the screen to a pager. The pager is the one named by `PAGER`, or `less` with the flags that pass style through and leave a short page where it is. `--pager always` and `--pager never` decide it outright, and a pager that cannot be started leaves the page on standard output.
- `view` writes links a terminal can follow. The text itself leads to the address, so the address is no longer written beside it, except where it cannot be followed and would otherwise be lost. `--hyperlinks` decides it outright, and output that is not read on a terminal keeps the written address.
- `view` shows the page in the palette written for the background it is read on. `--theme light` and `--theme dark` choose it, `[terminal] theme` says which one a project reads on, and `[terminal.colors]` chooses the color of a single role, such as `heading` or `link`.
- `view` colors a source block by the language the author named on it, telling comments, text, numbers, keywords, and names apart in the colors of the palette. A language it has no rules for keeps the one color a code block has.

### Rust API

- `adocweave_core::output::terminal` lays a document out for a terminal. `render` and `render_with_inputs` return a `TerminalOutput` whose `TerminalDocument` holds `TerminalLine` values built from `TerminalSpan` values. A span carries a `TerminalRole` and a `TerminalStyle` rather than escape sequences, so a host chooses its own encoding.
- `TerminalPolicy` selects the width, the treatment of ambiguous East Asian width, indentation, list markers, table borders, link and media presentation, math presentation, the text of an unresolved reference, and which addresses may become active. `LinkPresentation::TextWhenFollowable` writes an address only where the host cannot lead the reader to it.
- `display_width` measures text in terminal columns.
- `TerminalSpan::language` carries the language an author named on a source block, so a host that can color code by its language has it. `TerminalRole::name` and `TerminalRole::NAMES` give every role a name a host configuration can use.

### Migration

- A host that colored `check` or `format --diff` output and does not want `NO_COLOR` honored passes `--color always`.
- A caller that treated a broken pipe as a failure of `adocweave` now sees exit code 0. The output is incomplete by the reader's own choice.

## [0.57.0] - 2026-08-31

### Rust API

- `AnalysisCacheKey`, `AnalysisRequest::cache_key`, and `AnalysisResult::cache_key` are removed. Core analysis no longer computes an unused SHA-256 cache key.
- `ReferenceResolver`, `ResourceResolver`, their future aliases, and the unused resolver-only `ResolutionCacheKey`, `DocumentCandidate`, and `ReverseReference` types are removed. Host resolution now uses the existing owned query and result values.
- The unused `preprocess_and_analyze` and `preprocess_and_analyze_with` free functions are removed. `EffectiveProcessingOptions` is now the only combined preprocessing and analysis entry point, and `PreprocessedAnalysisError::Options` is removed because option validation occurs when that value is constructed.
- The unused `PRODUCT_NAME` constant is removed from `adocweave-core`.
- The unused `EffectiveProcessingOptions::same_contract`, `EffectiveProcessingOptions::with_source_id`, `AttributeEnvironment::expand_at_event`, `PreprocessedDocument::origin_at`, and `PreprocessedDocument::origin_for_range` methods are removed.

### Migration

- Applications that cache analysis results must build a cache key from the source, `SourceId`, `AnalysisOptions`, and any external inputs that affect the result.
- Replace resolver trait implementations by reading `Analysis::reference_queries()` and `Analysis::resource_queries()`, resolving them in application-owned code, and passing `ResolvedReference` and `ResolvedResource` values through `RenderInputs`.
- Construct `EffectiveProcessingOptions` from `AnalysisOptions` and `PreprocessOptions`, handle `ProcessingOptionsError` at construction, and call `EffectiveProcessingOptions::preprocess_and_analyze`. Applications that displayed `PRODUCT_NAME` must own their product display name.
- Use `PreprocessedDocument::origins_for_range` when mapping an expanded range to its source pieces. Use `AttributeEnvironment::expand_at` for expansion at a source offset, or resolve attributes with `resolve_at_event` when an event position is required.

## [0.56.5] - 2026-08-30

### Fixed

- Tokenless Cachix verification now pins the cache public key and confirms that the AdocWeave store path is available from Cachix. It uses `cache.nixos.org` alongside Cachix for shared Nixpkgs dependencies while local builds remain disabled.

## [0.56.4] - 2026-08-30

### Fixed

- Cachix publication now runs directly in the Release workflow, so the protected `cachix-publish` environment supplies its token only to the publishing job. Missing authentication is reported before the Nix package is built.

## [0.56.3] - 2026-08-30

### Main changes

- The CLI and Language Server now use a single `adocweave` executable. Start the Language Server with `adocweave lsp`; the former `adocweave-lsp` executable is removed.
- CLI commands, options, English help, argument errors, and shell completions now come from one `clap` definition. On Unix, file arguments no longer need to be valid UTF-8.
- `adocweave rules` replaces `check --list-rules`. Use `--format json` instead of `check --json`, `format --diff` or `check --fix --diff` instead of `--dry-run`, and `--stdin-base` instead of `--base-dir` for standard input.
- `check --project-root` now enables local-reference validation within that root. The redundant `--local-targets` option is removed.
- Multi-file `format --write` and `check --fix` prepare every change before replacing files. A replacement never leaves a partial file; if a later replacement fails, earlier completed replacements are not rolled back.
- Live preview now uses the same project request as one-shot CLI commands for documents, includes, stylesheets, configuration, limits, and cancellation.
- Native GitHub Releases contain only four cargo-dist archives, their individual SHA-256 files, `sha256.sum`, the standard manifest, and attestations. Cachix is the only external publication started by the native Release workflow.
- The Language Server analyzes open documents and their transitive include and local-reference targets instead of scanning every AsciiDoc file below workspace folders.
- Workspace folders define configuration-search and filesystem-authority roots. The innermost containing folder wins; a file workspace folder uses its parent directory as authority.
- The `workspace.scan` setting and the former scan, recovery, generation, journal, and duplicate workspace-resource state are removed. File notifications reanalyze only affected open documents.
- Language Server analysis now consumes one owned `ProjectRequest` per document revision. Open primary documents and include files use the captured editor contents, while closed includes return to filesystem contents.
- Primary-source language features remain available when include expansion fails. Non-file document URIs are rejected as `unsupported-uri` without filesystem access.
- Project source identifiers are opaque values mapped to LSP URIs only at the protocol boundary. Diagnostics, navigation, hover, completion, formatting, symbols, links, rename, and semantic tokens share the same adopted project result.
- Language Server project results and errors pass through the same document-generation and filesystem-observation checks. Analysis state, diagnostics, and watched references are adopted together, so stale workers cannot partially update the active document.
- Include, local-target, and project-configuration observations are owned per open document. File notifications reanalyze only affected documents, while oversized notifications reanalyze each open document once without scanning the workspace.
- `adocweave-project` now owns project configuration, bounded local-file access, explicit target discovery, safe replacement, and one-shot processing. Paths are normalized before configuration search and authority checks. The separate `adocweave-config`, `adocweave-host`, and `adocweave-workspace` crates are removed.
- CLI process exit codes now belong to the CLI. The Language Server reports protocol or runtime failures without depending directly on `adocweave-host`.
- The environment-independent Rust library is renamed from `adocweave` to `adocweave-core`. The CLI package is renamed from `adocweave-cli` to `adocweave`; the installed executable remains `adocweave`.
- A successful project result retains primary-source analysis when include expansion fails. Expanded contents and their source mapping are available only from the separate expansion result.

### Rust API

- `ProjectTarget::Workspace` is removed. Use `ProjectTarget::Directory` or `ProjectTarget::Glob` when a caller explicitly requests multi-file discovery.
- `ConfigSelection` and `ProjectOverrides` are replaced by `ProjectConfigSelection` and `ProjectConfigOverrides`.
- `ProjectConfig` is the effective configuration type. `ResolvedProjectConfig`, `ConfigSelection::Resolved`, `ProjectScopeId`, and `AnalysisSnapshotBudget` are removed without compatibility aliases.
- `ProjectLimits` stores file count and size ceilings in `ProjectResourceLimits`, the same type returned by `ProjectConfig::resource_limits`.
- `ProjectResourceResult.requested_at` identifies the source and optional source range that requested a related resource.
- `HostReferenceIndex`, `HostReferenceRequest`, `NoHostReferenceIndex`, and `run_with_host_index` are removed from `adocweave-lsp`.
- `Workspace`, `WorkspaceSnapshot`, workspace analysis drafts, resource revisions, generations, dependency graphs, and retained-resource budgets from `adocweave-workspace` are removed without compatibility aliases.
- `adocweave_host::ExitStatus` is removed. The CLI uses its private `CliExitCode`; `adocweave_lsp::StdioError::kind` returns `StdioErrorKind::Protocol` or `StdioErrorKind::Runtime`.
- `ProjectObservationSession` is replaced by `ProjectObserver`, and `ProjectObservationAccess::session` is replaced by `observer`. Project source identifiers use `adocweave_core::SourceId`; the former `LogicalSourceId` and all `adocweave-host` APIs are removed without compatibility aliases.
- The `adocweave` library crate and its `adocweave::` Rust path are removed. Use the `adocweave-core` package and the `adocweave_core::` Rust path. No dependency alias or compatibility re-export is provided.
- The former `adocweave-cli` package is removed. The `adocweave` package now owns the CLI and the `adocweave` executable.
- `ProjectTargetResult.analysis` contains a `ProjectAnalysis` with unexpanded analysis in `primary` and a separate `expanded` result. Primary parse failures use `ProjectTargetError::Parse`; expansion failures use `ProjectExpansionError`, while request cancellation remains `ProjectError::Cancelled`.
- `adocweave-project` owns authority, limits, usage, resource observations, configuration, and error contracts. Requests use `adocweave_core::SourceId`, support editor overlays and pathless input, accept a `CancellationCheck`, and can resolve configuration without analyzing a document.
- `ProjectRequest` is consumed by each stateless processing call. `ProjectAuthority::observation_access` and `ProjectError::repair_candidate` identify related filesystem changes so a caller can decide when to retry.
- `ProjectTarget::PathNoSymlinks` rejects symbolic links in an explicitly selected path.
- `adocweave-wasm` accepts the public Serde `AnalyzeRequest` directly and returns `AnalyzeResult`. The old `Wasm*` request types, normalization layer, and separate preprocessing request are removed.
- The core output API no longer exports WASM-only serializers, test-only conformance helpers, CLI-only diagnostic renderers, HTML allowlists, internal text-role classifiers, or a duplicate `ResolvedReference`. Use `adocweave_core::resolution::ResolvedReference`.

### Migration

- Replace direct `adocweave-lsp` invocations with `adocweave lsp`. Replace Nix uses of `apps.${system}.adocweave-lsp` or `nix run ...#adocweave-lsp` with the default app followed by `-- lsp`.
- Download the native executable from the `v0.56.3` Release instead of the former `adocweave-cli/vX.Y.Z` and `adocweave-lsp/vX.Y.Z` Releases. Each platform archive now contains only `adocweave`.
- Pin Rust workspace APIs with `v0.56.3` instead of the former `adocweave-lib/vX.Y.Z` tag.
- Replace `check --list-rules` with `rules`, `check --json` with `check --format json`, `format --write --dry-run` with `format --diff`, and `check --fix --dry-run` with `check --fix --diff`. Replace `--base-dir` with `--stdin-base` when reading standard input; for file input, remove `--base-dir` because includes resolve from each document's parent directory. Remove `--local-targets`; specifying `--project-root` enables local-reference validation.
- Remove `[workspace.scan]` from `.adocweave.toml`. There is no replacement because the Language Server no longer performs a workspace scan.
- Replace `ProjectTarget::Workspace` with an explicit file, directory, glob, or in-memory source target.
- Construct `ProjectResourceResult` with `requested_at`. Use `None` for resources without a requesting source, and use `ProjectSourceLocation.range = None` when no authored position exists.
- Use `adocweave_lsp::run` or `adocweave_lsp::run_stdio` to start the Language Server. Product-specific reference indexes must be implemented outside the Language Server protocol adapter.
- Replace `ConfigSelection` with `ProjectConfigSelection` and `ProjectOverrides` with `ProjectConfigOverrides`. Remove callers which construct or inject `ResolvedProjectConfig`; project processing now obtains configuration through `ProjectConfigSelection` and `ProjectAuthority`.
- Move the `max_files`, `max_read_bytes`, and `max_resource_bytes` fields of `ProjectLimits` into `ProjectLimits::resources`, renaming `max_read_bytes` to `max_total_bytes`.
- Replace `adocweave-workspace` usage with an owned `adocweave_project::ProjectRequest`. Language Server integrations should keep open-document revisions and adopted dependencies in their session instead of introducing a shared workspace state manager.
- Replace `StdioError::exit_status` with `StdioError::kind` when embedding the Language Server. Process exit-code policy belongs to the embedding executable.
- Replace `ProjectObservationSession` with `ProjectObserver` and call `ProjectObservationAccess::observer`. Replace `LogicalSourceId` with `adocweave_core::SourceId`. Remove direct `adocweave-host` dependencies; local filesystem access is performed as part of `ProjectRequest` processing.
- Replace Rust dependencies on `adocweave` with `adocweave-core` and imports from `adocweave::` with `adocweave_core::`. APIs formerly exported only for WASM, CLI, tests, or core internals have no compatibility re-export; use `adocweave_core::resolution::ResolvedReference` for resolved references. Replace workspace commands such as `cargo build -p adocweave-cli` with `cargo build -p adocweave`; the executable and `adocweave lsp` command remain unchanged.
- Replace `target.outcome` with `target.analysis` and `.source` with `.primary`. Read `.preprocessed`, `.source_mapping`, and `.local_target_diagnostics` from the `.expanded` result. Match primary parse failures as `ProjectTargetError::Parse`, expansion failures as `ProjectExpansionError`, and cancellation as `ProjectError::Cancelled`.

```rust
let analysis = target.analysis?;
use_primary(&analysis.primary);
if let Ok(expanded) = analysis.expanded {
    use_preprocessed(&expanded.preprocessed);
    use_source_mapping(&expanded.source_mapping);
    use_local_target_diagnostics(&expanded.local_target_diagnostics);
}
```

[0.65.0]: https://github.com/KeishiS/adocweave/compare/v0.64.0...v0.65.0
[0.64.0]: https://github.com/KeishiS/adocweave/compare/v0.63.0...v0.64.0
[0.63.0]: https://github.com/KeishiS/adocweave/compare/v0.62.1...v0.63.0
[0.62.1]: https://github.com/KeishiS/adocweave/compare/v0.62.0...v0.62.1
[0.62.0]: https://github.com/KeishiS/adocweave/compare/v0.58.0...v0.62.0
[0.58.0]: https://github.com/KeishiS/adocweave/compare/v0.57.0...v0.58.0
[0.57.0]: https://github.com/KeishiS/adocweave/compare/v0.56.5...v0.57.0
[0.56.5]: https://github.com/KeishiS/adocweave/compare/v0.56.4...v0.56.5
[0.56.4]: https://github.com/KeishiS/adocweave/compare/v0.56.3...v0.56.4
[0.56.3]: https://github.com/KeishiS/adocweave/releases/tag/v0.56.3
