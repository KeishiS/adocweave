//! Render the shared slide layout using the core HTML writer and trusted reveal.js containers.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use adocweave_core::OutputLimits;
use adocweave_core::output::diagnostics::Diagnostic;
use adocweave_core::output::html::{
    self, HtmlRegionError, HtmlRegionSelection, HtmlSlideScope, HtmlSlideSelections, RenderPolicy,
};
use adocweave_core::resolution::RenderInputs;
use adocweave_core::semantic::{self, Block, BlockId, Document, HeadingKind};
use adocweave_core::text::TextRange;
use adocweave_project::slides::{Layout, SlideGroup};

pub(crate) mod bundle;
mod data;
pub(crate) mod helper;
mod page;
mod styles;
mod svg;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    clap::ValueEnum,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Audience {
    #[default]
    Public,
    Presenter,
}

#[derive(Debug)]
pub(crate) struct Deck<'document> {
    pub(crate) document: &'document Document,
    pub(crate) groups: Vec<SlideGroup>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

#[derive(Debug)]
pub(crate) struct RenderedDeck {
    pub(crate) html: String,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

fn contains(outer: TextRange, inner: TextRange) -> bool {
    outer.start() <= inner.start() && inner.end() <= outer.end()
}

impl<'document> Deck<'document> {
    /// A note may be nested inside a body block. Resolve it before considering
    /// the enclosing block, even when the selected audience cannot see notes.
    fn scope(&self, range: TextRange) -> Option<helper::Scope> {
        let mut slides = self.groups.iter().flat_map(|group| &group.slides);
        if slides
            .clone()
            .flat_map(|slide| &slide.notes)
            .any(|id| self.block_owns_range(*id, range))
        {
            return Some(helper::Scope::Notes);
        }
        slides
            .any(|slide| {
                slide
                    .heading
                    .filter(|_| !slide.hide_title)
                    .into_iter()
                    .chain(slide.body.iter().copied())
                    .any(|id| self.block_owns_range(id, range))
            })
            .then_some(helper::Scope::Body)
    }

    fn block_owns_range(&self, id: BlockId, range: TextRange) -> bool {
        let block = self.document.block(id).expect("selected block exists");
        contains(block.range(), range)
            || block
                .metadata()
                .range
                .is_some_and(|metadata| contains(metadata, range))
    }

    pub(crate) fn compile(document: &'document Document) -> Self {
        let Layout {
            groups,
            diagnostics,
        } = Layout::compile(document);
        Self {
            document,
            groups,
            diagnostics,
        }
    }

    fn body_regions(&self) -> Vec<Vec<HtmlRegionSelection>> {
        self.groups
            .iter()
            .flat_map(|group| &group.slides)
            .map(|slide| {
                let mut heading = slide
                    .heading
                    .filter(|_| !slide.hide_title)
                    .into_iter()
                    .collect::<Vec<_>>();
                let mut selections = Vec::new();
                if let Some(columns) = slide.columns {
                    selections.push(heading);
                    selections.extend(columns.into_iter().map(|id| vec![id]));
                } else {
                    heading.extend(&slide.body);
                    selections.push(heading);
                }
                selections
                    .into_iter()
                    .enumerate()
                    .map(|(region, blocks)| HtmlRegionSelection {
                        omitted_blocks: slide.notes.iter().copied().collect(),
                        stepped_blocks: slide
                            .steps
                            .iter()
                            .filter(|(id, _)| {
                                let target = self
                                    .document
                                    .index()
                                    .block_range(**id)
                                    .expect("step exists");
                                blocks.iter().any(|id| {
                                    let range = self
                                        .document
                                        .index()
                                        .block_range(*id)
                                        .expect("region block exists");
                                    range.start() <= target.start() && target.end() <= range.end()
                                })
                            })
                            .map(|(&id, &first)| (id, first))
                            .collect(),
                        container_headings: (region == 0)
                            .then_some(slide.heading)
                            .flatten()
                            .into_iter()
                            .collect(),
                        blocks,
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn note_regions(&self) -> Vec<Vec<HtmlRegionSelection>> {
        self.groups
            .iter()
            .flat_map(|group| &group.slides)
            .map(|slide| {
                vec![HtmlRegionSelection {
                    blocks: slide.notes.clone(),
                    ..Default::default()
                }]
            })
            .collect()
    }

    pub(crate) fn reserved_ids(&self) -> BTreeSet<String> {
        self.document
            .reference_targets()
            .iter()
            .map(|target| target.id.clone())
            .chain(self.groups.iter().map(|group| group.id.clone()))
            .chain(
                self.groups
                    .iter()
                    .flat_map(|group| group.slides.iter().map(|slide| slide.id.clone())),
            )
            .collect()
    }

    pub(crate) fn render(
        &self,
        audience: Audience,
        policy: &RenderPolicy,
        body_inputs: &RenderInputs,
        note_inputs: &RenderInputs,
        limits: OutputLimits,
    ) -> Result<RenderedDeck, HtmlRegionError> {
        let selections = HtmlSlideSelections {
            body: self.body_regions(),
            notes: if audience == Audience::Presenter {
                self.note_regions()
            } else {
                Vec::new()
            },
        };
        let mut reserved = self.reserved_ids();
        let body = html::render_slide_regions(
            self.document,
            policy,
            body_inputs,
            &selections,
            HtmlSlideScope::Body,
            &reserved,
            limits,
        )?;
        reserved.extend(body.generated_ids.iter().cloned());
        let notes = if audience == Audience::Presenter {
            html::render_slide_regions(
                self.document,
                policy,
                note_inputs,
                &selections,
                HtmlSlideScope::Notes,
                &reserved,
                limits,
            )?
        } else {
            Default::default()
        };
        let mut output = String::from("<div class=\"reveal\">\n<div class=\"slides\">\n");
        let slide_count = self
            .groups
            .iter()
            .map(|group| group.slides.len())
            .sum::<usize>();
        let mut slide_index = 0;
        for group in &self.groups {
            if group.slides.len() > 1 {
                writeln!(
                    output,
                    "<section id=\"{}\" role=\"group\" aria-label=\"{}\">",
                    group.id,
                    bundle::escape(&group.slides[0].title)
                )
                .expect("writing to a String cannot fail");
            }
            for slide in &group.slides {
                let content = &body.slides[slide_index];
                debug_assert!(semantic::is_valid_anchor_id(&slide.id));
                let title_class = if slide.heading.is_some_and(|id| {
                    matches!(self.document.block(id), Some(Block::Heading(heading))
                        if heading.kind == HeadingKind::DocumentTitle)
                }) && !slide.hide_title
                {
                    " class=\"title-slide\""
                } else {
                    ""
                };
                writeln!(output, "<section id=\"{}\"{title_class}>", slide.id)
                    .expect("writing to a String cannot fail");
                output.push_str("<div class=\"slide-body\">\n<div class=\"slide-content\">\n");
                output.push_str(&content.regions[0]);
                if slide.columns.is_some() {
                    output.push_str("<div class=\"columns\">\n");
                    for column in &content.regions[1..] {
                        output.push_str("<div class=\"column\">\n");
                        output.push_str(column);
                        output.push_str("</div>\n");
                    }
                    output.push_str("</div>\n");
                }
                output.push_str("</div>\n");
                output.push_str(&content.footnotes);
                output.push_str("</div>\n");
                let note = notes.slides.get(slide_index);
                let note_html = note
                    .map(|content| content.regions.concat())
                    .unwrap_or_default();
                let footnotes = note.map(|content| content.footnotes.as_str()).unwrap_or("");
                let bibliography = (slide_index + 1 == slide_count)
                    .then_some(notes.bibliography.as_deref())
                    .flatten()
                    .unwrap_or("");
                if !note_html.is_empty() || !footnotes.is_empty() || !bibliography.is_empty() {
                    output.push_str("<aside class=\"notes\">\n");
                    // The stock notes plugin copies this finite content into
                    // its independent popup, which does not load our theme.
                    output.push_str("<link rel=\"stylesheet\" href=\"assets/content.css\">\n");
                    output.push_str(&note_html);
                    output.push_str(footnotes);
                    output.push_str(bibliography);
                    output.push_str("</aside>\n");
                }
                output.push_str("</section>\n");
                slide_index += 1;
            }
            if group.slides.len() > 1 {
                output.push_str("</section>\n");
            }
        }
        if let Some(bibliography) = &body.bibliography {
            output.push_str("<section id=\"slides-body-references\">\n");
            output.push_str("<div class=\"slide-body\">\n<div class=\"slide-content\">\n");
            output.push_str(bibliography);
            output.push_str("</div>\n</div>\n</section>\n");
        }
        output.push_str("</div>\n</div>\n");
        if output.len() > limits.max_output_bytes as usize {
            return Err(HtmlRegionError::OutputLimit {
                limit: limits.max_output_bytes,
                actual: output.len(),
            });
        }
        let mut diagnostics = self.diagnostics.clone();
        diagnostics.extend(body.diagnostics);
        diagnostics.extend(notes.diagnostics);
        adocweave_core::output::diagnostics::sort_diagnostics(&mut diagnostics);
        Ok(RenderedDeck {
            html: output,
            diagnostics,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use adocweave_core::{AnalysisOptions, Engine};

    fn render(deck: &Deck<'_>, audience: Audience) -> RenderedDeck {
        deck.render(
            audience,
            &RenderPolicy::default(),
            &RenderInputs::default(),
            &RenderInputs::default(),
            OutputLimits::default(),
        )
        .unwrap()
    }

    #[test]
    fn public_and_presenter_share_slide_ids_and_steps_without_leaking_nested_notes() {
        let analysis = Engine::new(AnalysisOptions::default()).analyze("= Talk\n\n[#method]\n== Method\n\n[%step]\n* <script>alert(1)</script>\n* Result\n\n====\nPublic text.\n\n[.notes]\n--\nPRIVATE_NOTE\nimage::private.png[Secret]\n--\n====\n\n== Evaluation\n\nVisible.\n").unwrap();
        let deck = Deck::compile(analysis.document());
        assert!(deck.diagnostics.is_empty(), "{:?}", deck.diagnostics);
        assert_eq!(deck.groups.len(), 3);
        assert_eq!(deck.groups[1].slides[0].title, "Method");
        assert_eq!(deck.groups[1].slides[0].id, "method");
        let public = render(&deck, Audience::Public);
        let presenter = render(&deck, Audience::Presenter);
        assert!(public.diagnostics.is_empty());
        assert_eq!(presenter.diagnostics.len(), 1);
        assert_eq!(
            presenter.diagnostics[0].code.as_str(),
            "unresolved-resource"
        );
        assert!(!public.html.contains("PRIVATE_NOTE"));
        assert!(!public.html.contains("private.png"));
        assert!(presenter.html.contains("<aside class=\"notes\">"));
        assert!(presenter.html.contains(
            "<aside class=\"notes\">\n<link rel=\"stylesheet\" href=\"assets/content.css\">"
        ));
        assert!(presenter.html.contains("PRIVATE_NOTE"));
        assert!(
            public
                .html
                .contains("&lt;script&gt;alert(1)&lt;/script&gt;")
        );
        assert!(!public.html.contains("<script>"));
        assert_eq!(public.html.matches("id=\"method\"").count(), 1);
        for html in [&public.html, &presenter.html] {
            assert!(html.contains("<li class=\"fragment\" data-fragment-index=\"0\">"));
            assert!(html.contains("<li class=\"fragment\" data-fragment-index=\"1\">Result"));
        }
        let ordinary = html::render(analysis.document(), &RenderPolicy::default());
        assert!(ordinary.html.contains("PRIVATE_NOTE"));
        assert!(!ordinary.html.contains("class=\"fragment\""));
        let ordinary = html::render(
            analysis.document(),
            &RenderPolicy {
                roles: html::RolePolicy {
                    allowed: BTreeSet::from(["notes".to_owned()]),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        assert!(ordinary.html.contains("class=\"open role-notes\""));
        assert!(ordinary.html.contains("PRIVATE_NOTE"));
    }

    #[test]
    fn open_steps_number_whole_blocks_and_all_output_shares_one_limit() {
        let analysis = Engine::new(AnalysisOptions::default()).analyze("= Talk\n\n== Method\n\n[%step]\n--\nWhole block.\n--\n\n[%step]\n. First\n. Second\n\n[.notes]\n--\nPrivate detail.\n--\n").unwrap();
        let deck = Deck::compile(analysis.document());
        assert!(deck.diagnostics.is_empty(), "{:?}", deck.diagnostics);
        let public = render(&deck, Audience::Public);
        let presenter = render(&deck, Audience::Presenter);
        assert!(
            public.html.contains(
                "<div class=\"fragment\" data-fragment-index=\"0\">\n<div class=\"open\">"
            )
        );
        assert!(
            public
                .html
                .contains("<li class=\"fragment\" data-fragment-index=\"1\">First")
        );
        assert!(
            public
                .html
                .contains("<li class=\"fragment\" data-fragment-index=\"2\">Second")
        );
        let limits = OutputLimits {
            max_output_bytes: public.html.len() as u32,
        };
        assert!(
            deck.render(
                Audience::Public,
                &RenderPolicy::default(),
                &RenderInputs::default(),
                &RenderInputs::default(),
                limits
            )
            .is_ok()
        );
        assert_eq!(
            deck.render(
                Audience::Presenter,
                &RenderPolicy::default(),
                &RenderInputs::default(),
                &RenderInputs::default(),
                limits
            )
            .unwrap_err(),
            HtmlRegionError::OutputLimit {
                limit: limits.max_output_bytes,
                actual: presenter.html.len()
            }
        );
    }

    #[test]
    fn misplaced_markers_and_nested_notes_report_their_original_ranges() {
        let source = "= Talk\n\n[%step]\n== Method\n\n[.columns]\n--\n[%notitle]\nA paragraph.\n\n[.column]\n====\nInner.\n====\n--\n\n[.notes]\n--\nPrivate outer.\n\n[.notes]\n====\nPrivate inner.\n====\n--\n\n[.notes]\n== Private heading\n";
        let analysis = Engine::new(AnalysisOptions::default())
            .analyze(source)
            .unwrap();
        let deck = Deck::compile(analysis.document());
        assert_eq!(
            deck.groups.len(),
            2,
            "a notes heading must not create another slide"
        );
        for code in [
            "slides-invalid-step",
            "slides-misplaced-columns",
            "slides-misplaced-column",
            "slides-misplaced-notitle",
            "slides-nested-notes",
            "slides-invalid-notes",
        ] {
            assert!(
                deck.diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code.as_str() == code),
                "{code}: {:?}",
                deck.diagnostics
            );
        }
        let public = render(&deck, Audience::Public);
        assert!(!public.html.contains("Private"));
        let presenter = render(&deck, Audience::Presenter);
        assert_eq!(presenter.html.matches("Private inner.").count(), 1);
        assert_eq!(presenter.html.matches("Private outer.").count(), 1);
        let nested = deck
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code.as_str() == "slides-nested-notes")
            .unwrap();
        assert!(
            source[nested.range.start().to_u32() as usize..nested.range.end().to_u32() as usize]
                .contains("Private inner.")
        );
    }

    #[test]
    fn vertical_slides_columns_notitle_and_deep_headings_preserve_targets() {
        let analysis = Engine::new(AnalysisOptions::default()).analyze("= Talk\n\n[#method.columns]\n== Method\n\n[.column]\n--\nLeft.\n--\n\n[.column]\n--\nRight.\n--\n\n[#result%notitle]\n=== Result\n\n[#conditions]\n==== Conditions\n\nDetails.\n\n== Conclusion\n").unwrap();
        let deck = Deck::compile(analysis.document());
        assert!(deck.diagnostics.is_empty(), "{:?}", deck.diagnostics);
        assert_eq!(deck.groups[1].slides.len(), 2);
        assert!(deck.groups[1].slides[0].columns.is_some());
        assert!(deck.groups[1].slides[1].hide_title);
        let output = render(&deck, Audience::Public);
        assert!(
            output
                .html
                .contains("<section id=\"method_stack\" role=\"group\" aria-label=\"Method\">\n<section id=\"method\">")
        );
        assert!(
            output
                .html
                .contains("<div class=\"columns\">\n<div class=\"column\">")
        );
        assert!(
            output
                .html
                .contains("<section id=\"result\">\n<div class=\"slide-body\">\n<div class=\"slide-content\">\n<h3 id=\"conditions\">Conditions</h3>")
        );
        assert!(!output.html.contains(">Result</h2>"));
        assert_eq!(output.html.matches("id=\"conditions\"").count(), 1);
    }

    #[test]
    fn slide_headings_follow_one_document_title_and_vertical_group_names_are_escaped() {
        let analysis = Engine::new(AnalysisOptions::default())
            .analyze("= Talk\n\n[#method]\n== Method \"quoted\" & <unsafe>\n\n[#child]\n=== Child\n\n==== Detail\n")
            .unwrap();
        let deck = Deck::compile(analysis.document());
        assert!(deck.diagnostics.is_empty(), "{:?}", deck.diagnostics);
        let output = render(&deck, Audience::Public);
        assert_eq!(output.html.matches("<h1").count(), 1);
        assert_eq!(output.html.matches("class=\"title-slide\"").count(), 1);
        assert_eq!(output.html.matches("<h2").count(), 2);
        assert!(output.html.contains("<h3 id=\"_detail\">Detail</h3>"));
        assert!(output.html.contains(
            "role=\"group\" aria-label=\"Method &quot;quoted&quot; &amp; &lt;unsafe&gt;\""
        ));
        let ordinary = html::render(analysis.document(), &RenderPolicy::default());
        assert!(ordinary.html.contains("<h1 id=\"method\">"));
        assert!(ordinary.html.contains("<h2 id=\"child\">"));
    }

    #[test]
    fn malformed_layout_has_source_located_diagnostics_and_private_content_stays_out() {
        let source = "= Talk\n\n=== Orphan\n\n[.columns]\n== Bad columns\n\n[.column]\n--\nOnly one.\n--\n\n[%step]\nParagraph.\n\n[.notes]\nSECRET\n";
        let analysis = Engine::new(AnalysisOptions::default())
            .analyze(source)
            .unwrap();
        let deck = Deck::compile(analysis.document());
        for code in [
            "slides-missing-horizontal-parent",
            "slides-invalid-columns",
            "slides-invalid-step",
            "slides-invalid-notes",
        ] {
            assert!(
                deck.diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code.as_str() == code),
                "{code}: {:?}",
                deck.diagnostics
            );
        }
        for diagnostic in &deck.diagnostics {
            assert!(
                source
                    .get(
                        diagnostic.range.start().to_u32() as usize
                            ..diagnostic.range.end().to_u32() as usize
                    )
                    .is_some()
            );
        }
        assert!(!render(&deck, Audience::Public).html.contains("SECRET"));
    }

    #[test]
    fn include_diagnostic_ranges_map_to_original_source_and_block_ids_are_retained() {
        use adocweave_core::preprocess::{
            EffectiveProcessingOptions, ExpandedRange, PreprocessInputs, PreprocessOptions,
            ResourceDocument, ResourceSnapshot,
        };
        let mut resources = ResourceSnapshot::default();
        resources.insert(
            "part.adoc",
            ResourceDocument {
                source_id: adocweave_core::SourceId::new("part"),
                source: "[%step]\nNot a list.\n".into(),
            },
        );
        let prepared = EffectiveProcessingOptions::new(
            AnalysisOptions::default(),
            PreprocessOptions::default(),
        )
        .unwrap()
        .preprocess_and_analyze(
            "= Talk\n\n== Method\n\ninclude::part.adoc[]\n",
            &resources,
            PreprocessInputs::default(),
        )
        .unwrap();
        let deck = Deck::compile(prepared.analysis.document());
        let diagnostic = deck
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code.as_str() == "slides-invalid-step")
            .unwrap();
        let origins = prepared
            .document
            .origins_for_range(ExpandedRange::new(diagnostic.range));
        assert_eq!(origins.len(), 1);
        assert_eq!(origins[0].source_id.as_ref().unwrap().as_str(), "part");
        let id = deck.groups[1].slides[0].body[0];
        assert_eq!(
            deck.document.index().block_range(id),
            Some(diagnostic.range)
        );
    }
}
