//! Slide layout and structural checks shared by conversion, check and the language server.
//! Layout refers to existing semantic blocks. It never loads assets or starts a renderer.

use adocweave_core::output::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticId, Severity};
use adocweave_core::preprocess::{
    ExpandedRange, OriginRange, PreprocessedAnalysis, ProjectedDiagnostic, SourceOrigin,
};
use adocweave_core::semantic::{
    self, Block, BlockId, BlockMetadata, DelimitedBlockKind, Document, HeadingKind, ListKind,
    SemanticNode,
};
use adocweave_core::text::TextRange;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct Slide {
    pub id: String,
    pub title: String,
    pub heading: Option<BlockId>,
    pub body: Vec<BlockId>,
    pub notes: Vec<BlockId>,
    pub columns: Option<[BlockId; 2]>,
    pub steps: BTreeMap<BlockId, u32>,
    pub hide_title: bool,
}

#[derive(Clone, Debug)]
pub struct SlideGroup {
    /// A separate identity for the vertical stack, never the first slide's ID.
    pub id: String,
    pub slides: Vec<Slide>,
}

#[derive(Debug)]
pub struct Layout {
    pub groups: Vec<SlideGroup>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Accumulate structural checks for one project request. The same file may
/// be an explicit target and be included by another target at the same time.
#[derive(Default)]
pub(crate) struct Diagnostics {
    seen: BTreeSet<(
        Option<adocweave_core::SourceId>,
        TextRange,
        DiagnosticCode,
        String,
    )>,
}

impl Diagnostics {
    /// Only an explicit CLI selection or a document header opts in. Ordinary
    /// documents can use roles called "columns" and "notes" without constraints.
    pub(crate) fn check(
        &mut self,
        input: &PreprocessedAnalysis,
        force: bool,
    ) -> Vec<ProjectedDiagnostic> {
        let analysis = &input.analysis;
        let header_end = analysis.document().header().end;
        if !force
            && !analysis
                .attribute_environment()
                .resolve_at("adocweave-target", header_end)
                .is_some_and(|attr| attr.binding.is_some() && attr.value == Ok(Some("revealjs")))
        {
            return Vec::new();
        }
        let mut diagnostics = Layout::compile(analysis.document()).diagnostics;
        if let Err(message) = resolve_aspect_ratio(analysis, &mut diagnostics) {
            // An external attribute has no authored declaration to underline.
            problem(
                &mut diagnostics,
                "slides-invalid-aspect-ratio",
                message,
                TextRange::new(Default::default(), Default::default()).expect("zero range"),
            );
        }
        adocweave_core::output::diagnostics::sort_diagnostics(&mut diagnostics);
        let mut projected = Vec::new();
        for diagnostic in diagnostics {
            let mut origins = input
                .document
                .origins_for_range(ExpandedRange::new(diagnostic.range));
            if origins.is_empty() && diagnostic.range.is_empty() {
                // Even a completely empty deck must identify its root document.
                origins.push(SourceOrigin {
                    source_id: analysis.source_id().cloned(),
                    range: OriginRange::new(diagnostic.range),
                });
            }
            origins.retain(|origin| {
                self.seen.insert((
                    origin.source_id.clone(),
                    origin.range.text_range(),
                    diagnostic.code.clone(),
                    diagnostic.message.clone(),
                ))
            });
            if !origins.is_empty() {
                projected.push(ProjectedDiagnostic {
                    diagnostic,
                    origins,
                    related: Vec::new(),
                    fixes: Vec::new(),
                });
            }
        }
        projected
    }
}

fn has_role(metadata: &BlockMetadata, role: &str) -> bool {
    metadata.role_names().any(|(name, _)| name == role)
}

fn has_option(metadata: &BlockMetadata, option: &str) -> bool {
    metadata.options.iter().any(|value| value.value == option)
        || metadata.attributes.iter().any(|attribute| {
            attribute.name.as_deref() == Some("options")
                && attribute
                    .value
                    .split(',')
                    .any(|value| value.trim() == option)
        })
}

pub fn unsupported_fragment_name(name: &str) -> bool {
    matches!(
        name,
        "fragment"
            | "step"
            | "fade-in"
            | "fade-out"
            | "fade-up"
            | "fade-down"
            | "fade-left"
            | "fade-right"
            | "grow"
            | "shrink"
            | "highlight-red"
            | "highlight-green"
            | "highlight-blue"
            | "fade-in-then-out"
            | "fade-in-then-semi-out"
            | "current-visible"
            | "semi-fade-out"
    )
}

fn unsupported_slide_option(name: &str) -> bool {
    matches!(
        name,
        "auto-animate" | "auto-animate-restart" | "auto-animate-unmatched"
    )
}

pub fn problem(diagnostics: &mut Vec<Diagnostic>, code: &str, message: &str, range: TextRange) {
    diagnostics.push(Diagnostic {
        id: DiagnosticId::new(format!(
            "{code}@{}:{}",
            range.start().to_u32(),
            range.end().to_u32()
        )),
        code: DiagnosticCode::new(code),
        severity: Severity::Error,
        message: message.to_owned(),
        range,
        related: Vec::new(),
        fixes: Vec::new(),
    });
}

fn fresh_id(base: &str, used: &mut BTreeSet<String>) -> String {
    let mut id = base.to_owned();
    let mut suffix = 2;
    while !used.insert(id.clone()) {
        id = format!("{base}_{suffix}");
        suffix += 1;
    }
    id
}

fn contains(outer: TextRange, inner: TextRange) -> bool {
    outer.start() <= inner.start() && inner.end() <= outer.end()
}

/// Retain references only to blocks and child lists; inline trees stay in core.
fn content_by_root(document: &Document) -> BTreeMap<BlockId, Vec<SemanticNode<'_>>> {
    let mut roots = BTreeMap::<_, Vec<_>>::new();
    let mut current = None;
    semantic::walk(document, |node| match node {
        SemanticNode::Block(block) => {
            let id = document
                .index()
                .block_id_at(block.range())
                .expect("block is indexed");
            if document.index().top_level_ordinal(id).is_some() {
                current = Some(id);
            }
            roots
                .entry(current.expect("block has a top-level parent"))
                .or_default()
                .push(node);
        }
        SemanticNode::List(list) if document.index().block_id_at(list.range).is_none() => {
            roots
                .entry(current.expect("list has a top-level parent"))
                .or_default()
                .push(node);
        }
        _ => {}
    });
    roots
}

impl Layout {
    pub fn compile(document: &Document) -> Self {
        let mut deck = Self {
            groups: Vec::new(),
            diagnostics: Vec::new(),
        };
        let heading_ids = document
            .heading_ids()
            .into_iter()
            .map(|heading| (heading.range, heading.id))
            .collect::<BTreeMap<_, _>>();
        let mut used = document
            .reference_targets()
            .iter()
            .map(|target| target.id.clone())
            .collect::<BTreeSet<_>>();
        let mut horizontal: Option<usize> = None;
        for (&id, block) in document
            .index()
            .top_level_blocks()
            .iter()
            .zip(document.blocks())
        {
            let boundary = match block {
                Block::Heading(heading) if heading.well_formed => match heading.kind {
                    HeadingKind::DocumentTitle => Some((heading, false)),
                    HeadingKind::Section { level: 1 } => Some((heading, false)),
                    HeadingKind::Section { level: 2 } => Some((heading, true)),
                    _ => None,
                },
                _ => None,
            };
            if let Some((heading, vertical)) =
                boundary.filter(|_| !has_role(block.metadata(), "notes"))
            {
                let slide = Slide {
                    id: heading_ids
                        .get(&heading.text_range)
                        .expect("semantic headings have IDs")
                        .clone(),
                    title: adocweave_core::output::projection::heading_text(heading),
                    heading: Some(id),
                    body: Vec::new(),
                    notes: Vec::new(),
                    columns: None,
                    steps: BTreeMap::new(),
                    hide_title: has_option(&heading.metadata, "notitle"),
                };
                if vertical && horizontal.is_none() {
                    problem(
                        &mut deck.diagnostics,
                        "slides-missing-horizontal-parent",
                        "a vertical slide requires a preceding level-one slide",
                        heading.range,
                    );
                }
                if vertical && let Some(group) = horizontal {
                    deck.groups[group].slides.push(slide);
                } else {
                    let group = deck.groups.len();
                    let group_id = fresh_id(&format!("{}_stack", slide.id), &mut used);
                    deck.groups.push(SlideGroup {
                        id: group_id,
                        slides: vec![slide],
                    });
                    horizontal =
                        matches!(heading.kind, HeadingKind::Section { level: 1 }).then_some(group);
                }
                continue;
            }
            if deck.groups.is_empty() {
                let id = fresh_id("_preamble", &mut used);
                let group_id = fresh_id(&format!("{id}_stack"), &mut used);
                deck.groups.push(SlideGroup {
                    id: group_id,
                    slides: vec![Slide {
                        id,
                        title: String::new(),
                        heading: None,
                        body: Vec::new(),
                        notes: Vec::new(),
                        columns: None,
                        steps: BTreeMap::new(),
                        hide_title: false,
                    }],
                });
            }
            let current = deck
                .groups
                .last_mut()
                .expect("a current group exists")
                .slides
                .last_mut()
                .expect("a current slide exists");
            if has_role(block.metadata(), "notes") {
                current.notes.push(id);
                if !matches!(block, Block::Delimited(block) if block.kind == DelimitedBlockKind::Open && block.presentation.is_none())
                {
                    problem(
                        &mut deck.diagnostics,
                        "slides-invalid-notes",
                        "speaker notes require a plain open block",
                        block.range(),
                    );
                }
            } else {
                current.body.push(id);
            }
        }
        // A leading notes block belongs to the first real slide. It must not
        // introduce a public slide or change body placement identities.
        if deck.groups.len() > 1 {
            let first = &deck.groups[0].slides[0];
            if first.heading.is_none() && first.body.is_empty() {
                let mut preamble = deck.groups.remove(0);
                let notes = &mut deck.groups[0].slides[0].notes;
                let mut leading = std::mem::take(&mut preamble.slides[0].notes);
                leading.append(notes);
                *notes = leading;
            }
        }
        if deck.groups.is_empty()
            || deck
                .groups
                .iter()
                .flat_map(|group| &group.slides)
                .all(|slide| slide.heading.is_none() && slide.body.is_empty())
        {
            problem(
                &mut deck.diagnostics,
                "slides-empty-deck",
                "a slide deck requires visible body content or a heading",
                document.blocks().first().map_or_else(
                    || TextRange::new(Default::default(), Default::default()).expect("zero range"),
                    Block::range,
                ),
            );
        }
        let content = content_by_root(document);
        deck.classify_nested_content(document, &content);
        deck.validate_layout(document, &content);
        semantic::walk(document, |node| {
            if let SemanticNode::Block(Block::Heading(heading)) = node {
                for attribute in &heading.metadata.attributes {
                    if let Some(name) = attribute.name.as_deref() {
                        if matches!(name, "transition" | "transition-speed" | "state")
                            || name.starts_with("background-")
                            || (name.starts_with("data-") && name != "data-fragment-index")
                        {
                            problem(
                                &mut deck.diagnostics,
                                "slides-unsupported-option",
                                &format!("reveal.js slide attribute `{name}` is not supported"),
                                attribute.range,
                            );
                        }
                        if name == "options" {
                            for option in attribute
                                .value
                                .split(',')
                                .map(str::trim)
                                .filter(|name| unsupported_slide_option(name))
                            {
                                problem(
                                    &mut deck.diagnostics,
                                    "slides-unsupported-option",
                                    &format!("reveal.js slide option `{option}` is not supported"),
                                    attribute.range,
                                );
                            }
                        }
                    }
                }
                for option in heading
                    .metadata
                    .options
                    .iter()
                    .filter(|option| unsupported_slide_option(&option.value))
                {
                    problem(
                        &mut deck.diagnostics,
                        "slides-unsupported-option",
                        &format!("reveal.js slide option `{}` is not supported", option.value),
                        option.range,
                    );
                }
            }
            let SemanticNode::Metadata(metadata) = node else {
                return;
            };
            for (name, range) in metadata.role_names().filter(|(name, _)| {
                matches!(*name, "stretch" | "r-fit-text" | "r-stretch" | "r-stack")
            }) {
                problem(
                    &mut deck.diagnostics,
                    "slides-unsupported-option",
                    &format!("reveal.js display role `{name}` is not supported"),
                    range,
                );
            }
            for (name, range) in metadata
                .role_names()
                .filter(|(name, _)| matches!(*name, "speaker" | "aside"))
            {
                problem(
                    &mut deck.diagnostics,
                    "slides-invalid-notes",
                    &format!(
                        "speaker note role `{name}` is not supported; use the notes role on a plain open block"
                    ),
                    range,
                );
            }
            for (name, range) in metadata
                .role_names()
                .filter(|(name, _)| unsupported_fragment_name(name))
            {
                let _ = name;
                problem(
                    &mut deck.diagnostics,
                    "slides-unsupported-fragment",
                    "fragment roles and effects are not supported; use the step option on a plain list or open block",
                    range,
                );
            }
            for option in metadata
                .options
                .iter()
                .filter(|option| option.value != "step" && unsupported_fragment_name(&option.value))
            {
                problem(
                    &mut deck.diagnostics,
                    "slides-unsupported-fragment",
                    "fragment effects are not supported",
                    option.range,
                );
            }
            for attribute in metadata.attributes.iter().filter(|attribute| {
                attribute.name.as_deref().is_some_and(|name| {
                    matches!(
                        name,
                        "fragment-index"
                            | "data-fragment-index"
                            | "fragment"
                            | "step"
                            | "effect"
                            | "widths"
                    ) || name.starts_with("revealjs_")
                })
            }) {
                problem(
                    &mut deck.diagnostics,
                    "slides-unsupported-fragment",
                    "explicit fragment ordering, effects and column widths are not supported",
                    attribute.range,
                );
            }
        });
        for attribute in document.attribute_occurrences() {
            if attribute.name.starts_with("revealjs_") || attribute.name == "notitle" {
                problem(
                    &mut deck.diagnostics,
                    "slides-unsupported-attribute",
                    "this presentation attribute is not supported",
                    attribute.range,
                );
            }
        }
        adocweave_core::output::diagnostics::sort_diagnostics(&mut deck.diagnostics);
        deck
    }

    fn classify_nested_content(
        &mut self,
        document: &Document,
        content: &BTreeMap<BlockId, Vec<SemanticNode<'_>>>,
    ) {
        for group in &mut self.groups {
            for slide in &mut group.slides {
                let mut roots = slide
                    .body
                    .iter()
                    .chain(&slide.notes)
                    .copied()
                    .collect::<Vec<_>>();
                roots.sort_by_key(|id| {
                    document
                        .index()
                        .block_range(*id)
                        .expect("root exists")
                        .start()
                });
                let nodes = roots
                    .iter()
                    .flat_map(|id| &content[id])
                    .copied()
                    .collect::<Vec<_>>();
                for node in &nodes {
                    let SemanticNode::Block(block) = node else {
                        continue;
                    };
                    if !has_role(block.metadata(), "notes") {
                        continue;
                    }
                    let id = document
                        .index()
                        .block_id_at(block.range())
                        .expect("semantic block is indexed");
                    if slide.notes.contains(&id) {
                        continue;
                    }
                    if slide.notes.iter().any(|note| {
                        let range = document.index().block_range(*note).expect("note exists");
                        contains(range, block.range())
                    }) {
                        problem(
                            &mut self.diagnostics,
                            "slides-nested-notes",
                            "speaker notes cannot be nested",
                            block.range(),
                        );
                        continue;
                    }
                    if !matches!(block, Block::Delimited(block) if block.kind == DelimitedBlockKind::Open && block.presentation.is_none())
                    {
                        problem(
                            &mut self.diagnostics,
                            "slides-invalid-notes",
                            "speaker notes require a plain open block",
                            block.range(),
                        );
                    }
                    slide.notes.push(id);
                }
                slide.notes.sort_by_key(|id| {
                    document
                        .index()
                        .block_range(*id)
                        .expect("note exists")
                        .start()
                });
                let mut first = 0u32;
                let mut accepted = Vec::<TextRange>::new();
                for node in nodes {
                    let (metadata, range) = match node {
                        SemanticNode::Block(block) => (block.metadata(), block.range()),
                        SemanticNode::List(list) => (&list.metadata, list.range),
                        _ => unreachable!("content contains only blocks and child lists"),
                    };
                    if !has_option(metadata, "step") {
                        continue;
                    }
                    if slide.notes.iter().any(|id| {
                        contains(
                            document.index().block_range(*id).expect("note exists"),
                            range,
                        )
                    }) {
                        problem(
                            &mut self.diagnostics,
                            "slides-invalid-step",
                            "step presentation is not supported inside speaker notes",
                            range,
                        );
                        continue;
                    }
                    let SemanticNode::Block(block) = node else {
                        problem(
                            &mut self.diagnostics,
                            "slides-invalid-step",
                            "step presentation is not supported on a child list",
                            range,
                        );
                        continue;
                    };
                    if accepted.iter().any(|range| contains(*range, block.range())) {
                        problem(
                            &mut self.diagnostics,
                            "slides-nested-step",
                            "step blocks cannot be nested inside another step block",
                            block.range(),
                        );
                        continue;
                    }
                    let count = match block {
                        Block::List(list)
                            if matches!(list.kind, ListKind::Unordered | ListKind::Ordered) =>
                        {
                            list.items.len()
                        }
                        Block::Delimited(block)
                            if block.kind == DelimitedBlockKind::Open
                                && block.presentation.is_none() =>
                        {
                            1
                        }
                        _ => {
                            problem(
                                &mut self.diagnostics,
                                "slides-invalid-step",
                                "step presentation requires a plain unordered or ordered list or an open block",
                                block.range(),
                            );
                            continue;
                        }
                    };
                    let id = document
                        .index()
                        .block_id_at(block.range())
                        .expect("step block exists");
                    slide.steps.insert(id, first);
                    first += u32::try_from(count).expect("analysis bounds list items");
                    accepted.push(block.range());
                }
            }
        }
    }

    fn validate_layout(
        &mut self,
        document: &Document,
        content: &BTreeMap<BlockId, Vec<SemanticNode<'_>>>,
    ) {
        for group in &mut self.groups {
            for slide in &mut group.slides {
                if let Some(id) = slide.heading {
                    let Block::Heading(heading) = document.block(id).expect("slide heading exists")
                    else {
                        unreachable!()
                    };
                    if heading.text == "!" || has_option(&heading.metadata, "conceal") {
                        problem(
                            &mut self.diagnostics,
                            "slides-unsupported-title",
                            "use the notitle option to hide a slide heading",
                            heading.range,
                        );
                    }
                    if slide.hide_title {
                        semantic::walk_inlines(&heading.inlines, |node| {
                            if let SemanticNode::Inline(semantic::Inline::Macro(node)) = node
                                && matches!(
                                    node.kind,
                                    semantic::StandardMacroKind::Anchor
                                        | semantic::StandardMacroKind::BibliographyAnchor
                                )
                            {
                                problem(
                                    &mut self.diagnostics,
                                    "slides-hidden-heading-anchor-unsupported",
                                    "inline anchors in hidden slide headings are not supported; use [#id%notitle] on the heading",
                                    node.range,
                                );
                            }
                        });
                    }
                    if has_option(&heading.metadata, "step") {
                        problem(
                            &mut self.diagnostics,
                            "slides-invalid-step",
                            "step presentation is not supported on a slide heading",
                            heading.range,
                        );
                    }
                    if has_role(&heading.metadata, "column") {
                        problem(
                            &mut self.diagnostics,
                            "slides-misplaced-column",
                            "a column role requires a plain open block in a columns slide",
                            heading.range,
                        );
                    }
                    if has_role(&heading.metadata, "columns") {
                        let columns = slide
                            .body
                            .iter()
                            .copied()
                            .filter(|id| {
                                document
                                    .block(*id)
                                    .is_some_and(|block| has_role(block.metadata(), "column"))
                            })
                            .collect::<Vec<_>>();
                        let valid = columns.len() == 2 && slide.body.len() == 2 && columns.iter().all(|id| matches!(document.block(*id), Some(Block::Delimited(block)) if block.kind == DelimitedBlockKind::Open && block.presentation.is_none()));
                        if valid {
                            slide.columns = Some([columns[0], columns[1]]);
                        } else {
                            problem(
                                &mut self.diagnostics,
                                "slides-invalid-columns",
                                "a columns slide requires exactly two plain column open blocks and no other body blocks",
                                heading.range,
                            );
                        }
                    }
                }
                for node in slide.body.iter().flat_map(|id| &content[id]) {
                    let (metadata, range, id) = match node {
                        SemanticNode::Block(block) => (
                            block.metadata(),
                            block.range(),
                            document.index().block_id_at(block.range()),
                        ),
                        SemanticNode::List(list) => (&list.metadata, list.range, None),
                        _ => unreachable!("content contains only blocks and child lists"),
                    };
                    if slide.notes.iter().any(|id| {
                        contains(
                            document.index().block_range(*id).expect("note exists"),
                            range,
                        )
                    }) {
                        continue;
                    }
                    if has_role(metadata, "column")
                        && !id.is_some_and(|id| {
                            slide.columns.is_some_and(|columns| columns.contains(&id))
                        })
                    {
                        problem(
                            &mut self.diagnostics,
                            "slides-misplaced-column",
                            "a column block requires a valid columns slide",
                            range,
                        );
                    }
                    if has_role(metadata, "columns") {
                        problem(
                            &mut self.diagnostics,
                            "slides-misplaced-columns",
                            "columns is only supported on slide headings",
                            range,
                        );
                    }
                    if has_option(metadata, "notitle") {
                        problem(
                            &mut self.diagnostics,
                            "slides-misplaced-notitle",
                            "notitle is only supported on slide headings",
                            range,
                        );
                    }
                }
            }
        }
    }
}

fn parse_aspect_ratio(value: &str) -> Option<String> {
    let (width, height) = value.trim().split_once(':')?;
    let width = width.trim().parse::<u32>().ok()?;
    let height = height.trim().parse::<u32>().ok()?;
    if width == 0 || height == 0 || !(0.25..=4.0).contains(&(width as f64 / height as f64)) {
        return None;
    }
    let (mut divisor, mut remainder) = (width, height);
    while remainder != 0 {
        (divisor, remainder) = (remainder, divisor % remainder);
    }
    Some(format!("{}:{}", width / divisor, height / divisor))
}

pub fn resolve_aspect_ratio(
    analysis: &adocweave_core::Analysis,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Option<String>, &'static str> {
    let header_end = analysis.document().header().end;
    for attribute in analysis.document_attribute_occurrences() {
        if attribute.name == "slides-aspect-ratio" && attribute.range.start() >= header_end {
            problem(
                diagnostics,
                "slides-misplaced-aspect-ratio",
                "slides-aspect-ratio must be set or unset in the document header, before the first blank line",
                attribute.range,
            );
        }
    }
    let Some(attribute) = analysis
        .attribute_environment()
        .resolve_at("slides-aspect-ratio", header_end)
    else {
        return Ok(None);
    };
    if matches!(attribute.value, Ok(None)) {
        return Ok(None);
    }
    if let Ok(Some(value)) = attribute.value {
        if value.trim() == "auto" {
            return Ok(None);
        }
        if let Some(ratio) = parse_aspect_ratio(value) {
            return Ok(Some(ratio));
        }
    }
    let message = "slides-aspect-ratio must be auto or WIDTH:HEIGHT, using positive integers and a ratio between 1:4 and 4:1";
    if let Some(binding) = attribute.binding {
        problem(
            diagnostics,
            "slides-invalid-aspect-ratio",
            message,
            binding.occurrence().range,
        );
        Ok(None)
    } else {
        Err(message)
    }
}
