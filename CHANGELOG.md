# Changelog

This changelog covers the native `adocweave` executable and the public Rust APIs. See the
separate changelogs for the
[WebAssembly package](https://github.com/KeishiS/adocweave/blob/main/packages/wasm/CHANGELOG.md),
[textlint plugin](https://github.com/KeishiS/adocweave/blob/main/packages/textlint-plugin-asciidoc/CHANGELOG.md),
[slides helper](https://github.com/KeishiS/adocweave/blob/main/packages/slides-helper/CHANGELOG.md),
[VS Code extension](https://github.com/KeishiS/adocweave/blob/main/editors/vscode/CHANGELOG.md), and
[Zed extension](https://github.com/KeishiS/adocweave/blob/main/editors/zed/CHANGELOG.md).

## [0.62.0] - 2026-11-05

### Main changes

- Check slide layout without rendering via `adocweave check --to revealjs`. The document header `:adocweave-target: revealjs` opts a manuscript into the same structural diagnostics for check and the language server.
- Public HTML conformance examples now cover repeated footnote and manual bibliography links, plus figure captions and alternative text.
- `convert --to revealjs` produces a local reveal.js slide directory. The existing CLI also previews manuscripts and serves generated directories; no separate build command or executable is required.
- `convert --to revealjs --single-file` writes a self-contained public presentation to standard output. Redirect it to an HTML file to distribute scripts, styles, validated images, and dependency notices together. It excludes presenter notes, supports browser PDF export, and cannot be combined with `--output` or `--audience presenter`.
- The slide cover uses the document header's `author` when there is no author line and displays `orgname` separately. Body attributes cannot change the cover.
- The default slide theme and speaker notes distinguish five kinds of admonitions by their labels, borders and colors.
- Slides support horizontal and vertical groups, two columns, fragments, images, cross-references, and presenter notes. Public output removes notes before collecting resources or processing their equations and citations. Body content and presenter notes have independent equation, footnote, and citation scopes.
- LaTeX equations render to static SVG with original TeX retained. CSL citations and bibliographies use the independently versioned `@adocweave/slides-helper` 0.2.0 and helper protocol 3. Documents without LaTeX or CSL citations do not start the helper. Browsers do not load MathJax or a citation processor.
- `math.extensions` selects the bundled `color`, `cancel`, and `mathtools` extensions for slide equations. Omitted or empty settings enable no additional extensions; unknown and duplicate entries are rejected. Named CSS colors and hexadecimal colors remain in validated SVG, while arbitrary CSS functions and external references remain unsupported. Preview reflects configuration changes.
- CSL citations need only `--bibliography`: the CLI embeds a numeric citation style and the full CSL `en-US` locale. `--csl-style` and `--csl-locale` override these defaults independently; invalid explicit files remain errors. CSL inputs and visible hand-written bibliography entries cannot be combined.
- Slides include an offline theme with locally installed Japanese Mincho fonts, bottom-aligned footnotes, and consistent equation, figure, table, and reference styling. Local CSS can customize the theme. Footnote equations are unnumbered inline math; references to equations outside footnotes remain supported within the same scope.
- Slides use the initial screen aspect ratio by default, with a 16:9 fallback. The document-header attribute `slides-aspect-ratio` selects `auto` or a fixed positive-integer `WIDTH:HEIGHT` ratio between 1:4 and 4:1. Presenter previews use the main presentation's dimensions. A fixed ratio keeps distributed slides consistent across screens.
- Live slide previews flag slides whose content and footnotes exceed the available height with the current fonts and aspect ratio. These warnings do not appear in exported slides or PDFs.
- Slides opened with `?print-pdf` support Chrome/Chromium's built-in PDF export. All fragment stages appear together; content exceeding the slide height can continue across multiple pages. Browser printing uses the slide aspect ratio and retains backgrounds, equations, figures, and footnotes.
- SVG diagnostics identify the referenced file, rejected markup or CSS and its location when available. The slide guide describes how to prepare Mermaid diagrams with external tools.
- Saved slides include bundled browser assets, dependency notices, and a manifest. Updates protect unknown or modified files and remove obsolete managed assets, including notes when switching to public output. Serving verifies registered files and never serves unregistered files.

### Fixed

- In documents without a title, a section heading or math block now ends the header. Leave a blank line before a following body attribute.
- When the browser refuses history updates, slides start without URL synchronization. Navigation, fragments and speaker notes still work. Reloading cannot restore moves made while URL updates were disabled.
- Updated Rust dependencies used for URL handling, JSON processing and filesystem operations.
- The native executable requires a Tokio version containing the I/O safety fix for RUSTSEC-2026-0386.
- HTML and terminal output omit a single space or a soft line break separating CJK prose from a following inline macro, including `pass:` and `stem:`. Hard breaks and source offsets are unchanged.
- HTML and terminal output retain titles on ordinary paragraphs, lists, unstyled quote containers, and other supported content blocks. Slide body and presenter-note titles use the same content rendering rules.
- Source, listing, and literal captions render inline formatting, links, references, footnotes, citations, and formulas. Title references and their footnote backlinks now point to rendered elements.
- Verse paragraph titles are displayed before their paragraphs. Paragraph-only verse bodies preserve their line breaks; verse blocks containing other block kinds use ordinary block rendering. Unstyled quote containers retain explicit IDs and allowed roles even without a title.
- Comment titles do not execute counters or contribute references, footnotes, citations, or formulas to the document.
- Slide equations preserve clipping for stretched braces and delimiters while retaining overflow needed by equation bodies and numbers.
- The default slide theme emphasizes definition-list terms and places each description on the following line with a one-em indent.
- Ordinary HTML preview permits same-origin update polling under its Content Security Policy. Preview also detects regeneration between the initial HTML response and first notification; diagnostics match their generation, and failed slide rebuilds retain the last successful output.
- On Unix, interrupting slide conversion cancels its helper and reaps its process group through the existing cancellation path. Incompatible helper responses identify the required protocol and helper version.
- `convert` reports HTML rendering diagnostics on standard error at the original document or include position. Rendering errors produce exit code 1; warning-only output succeeds.
- Math block styles can share a metadata line with an ID, role, or option. Explicit `asciimath` notation is recognized alongside `latexmath`.
- Slides diagnose unsupported note forms, unsupported reveal.js attributes, and misplaced `slides-aspect-ratio` attributes. Empty and note-only decks are rejected. Page titles use resolved heading text; generated footnote and citation IDs do not disclose private note sizes.

### Rust API

- `DelimitedBlockKind::Comment` blocks in `semantic::Document` expose `metadata.title == None`. The source text and syntax tree retain the authored title; semantic processing excludes it.
- `adocweave_project::MathExtension`, `ProjectConfig::math_extensions()`, and `ProjectConfigErrorCode::InvalidMathExtension` expose the finite slide-math extension setting and its diagnostics. Update exhaustive error-code matches accordingly.
- `MathLanguage` adds `AsciiMath`. `InlineFormula` adds `uses_stem_attribute`, and math block `range` includes preceding metadata while `content_range` identifies the formula text. Update exhaustive matches and struct literals accordingly.
- Validated SVG and finite citation content can be passed through output inputs. Validation rejects unsupported XML, external references, missing or duplicated helper results, and processing-limit violations before rendering.
- `RenderInputs::with_embedded_images` maps resolved image URLs to host-verified base64 image data URLs. The original URL still needs to pass the active URL policy. Authored links and references keep their existing restrictions.
- `render_regions`, `render_slide_regions`, `HtmlRegions`, `HtmlRegionSelection`, `HtmlRegionError`, `HtmlSlideScope`, `HtmlSlideSelections`, and `HtmlSlideRegions` expose selected body-region rendering. Slide regions group rendered content and footnotes by source slide, preserving the existing escaping and URL policy while separating body and presenter-note references.
- `RenderInputDomain` adds `Math` and `RichCitation`; update exhaustive matches.
- `adocweave_project::ProjectObservationKind` adds `BinaryContentsNoSymlinks` for bounded local resource reads; update exhaustive matches.
- Set `RenderPolicy.bibliography_labels` to show bracketed manual reference labels in ordinary HTML. Use `false` in existing struct literals to keep the default output.
- `RenderPolicy.section_heading_level` controls headings in embedded HTML. Use `SectionHeadingLevel::H2` to shift sections, parts and discrete headings down one level, independently of `render_document_title`. Explicit struct literals must supply the field or use `..RenderPolicy::default()` to retain `H1`.
- `output::projection::heading_text(&Heading)` exposes resolved plain heading text using the existing inline-text rules. It does not run host math or citation processing.

### Migration

- To print matching labels on automatic references and manual bibliography entries, set `bibliography-labels = true` in the `[html]` section of the project configuration.
- Update complete Rust struct literals for `HtmlOptions`, `ProductRequest`, `AnalyzeResult` and `StructuredHeading` in `adocweave-wasm`. Remove the `canonical_ast` field from `ProductRequest` and `AnalyzeResult`. Use matching WebAssembly, JavaScript and generated types for protocol schema 19.
- Update CSS selectors for titled paragraphs, lists, math, passthrough, and unstyled quote containers: their titles and bodies are grouped in `div.titled-block`. Authored IDs and allowed role classes belong to that wrapper; structural classes such as `lead` and `callout-list` belong to the inner body element. Titled literal paragraphs use `figure.literal-block` with a `figcaption`.
- Unstyled quote containers without titles now carry explicit IDs and allowed roles on a `div` without a fixed kind class. Account for that wrapper when styling these containers.
- Source, listing, and literal `figcaption` content now contains rendered inline elements. Consumers must not assume these captions contain only plain text; document-structure title strings remain plain text.
- Generic `stem` notation now follows the `stem` attribute at its source position, including fixed attributes and include-local changes. `latexmath`, `latex`, and `tex` select LaTeX; other values, empty values, and an unset attribute select AsciiMath. Set `:stem: latexmath` or use explicit `latexmath:[...]` / `[latexmath]` where a document relied on implicit LaTeX. Slides accept LaTeX and diagnose unsupported notation.
- To use the new slide output with LaTeX or CSL citations, install `@adocweave/slides-helper` 0.2.0. Check any entry selected by `--slides-helper` or `ADOCWEAVE_SLIDES_HELPER` as well. Native 0.62.0 and the helper must use protocol 3 with the required `extensions` array; protocols 1 and 2 are rejected.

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

[0.62.0]: https://github.com/KeishiS/adocweave/compare/v0.58.0...v0.62.0
[0.58.0]: https://github.com/KeishiS/adocweave/compare/v0.57.0...v0.58.0
[0.57.0]: https://github.com/KeishiS/adocweave/compare/v0.56.5...v0.57.0
[0.56.5]: https://github.com/KeishiS/adocweave/compare/v0.56.4...v0.56.5
[0.56.4]: https://github.com/KeishiS/adocweave/compare/v0.56.3...v0.56.4
[0.56.3]: https://github.com/KeishiS/adocweave/releases/tag/v0.56.3
