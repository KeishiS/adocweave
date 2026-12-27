use std::collections::BTreeSet;

use super::{
    ALLOWED_ATTRIBUTES, ALLOWED_CLASSES, ALLOWED_ELEMENTS, ExternalLinkPresentation,
    HtmlDocumentMode, MathLanguagePolicy, RenderPolicy, ResourceCapabilities, SourceLanguagePolicy,
    StylesheetPolicy, StylesheetSource, UnknownSourceLanguage, UnresolvedReferencePresentation,
};
use crate::block_model::AstBlock;
use crate::diagnostic::{Diagnostic, Severity};
use crate::inline_model::Inline;
use crate::parser::parse;
use crate::reference::ReferenceKey;
use crate::render::RenderInputs;
use crate::resolution::{GeneratedBibliography, GeneratedBibliographyEntry, ResolvedReference};
use crate::resource::{MediaType, ResolvedResource};
use crate::url::{UrlDecision, UrlProvenance};

fn render(document: &crate::block_model::AstDocument, policy: &RenderPolicy) -> super::HtmlOutput {
    super::render_with_inputs_ast(document, policy, &RenderInputs::default())
}

fn render_with_inputs(
    document: &crate::block_model::AstDocument,
    policy: &RenderPolicy,
    inputs: &RenderInputs,
) -> super::HtmlOutput {
    super::render_with_inputs_ast(document, policy, inputs)
}

fn analyze(source: &str) -> crate::core::Analysis {
    crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze(source)
        .expect("analysis")
}

fn echo_resource_inputs(document: &crate::block_model::AstDocument) -> RenderInputs {
    let mut resources = Vec::new();
    crate::walker::walk_ast(document, |node| {
        if let crate::walker::SemanticNode::Inline(Inline::Macro(node)) = node {
            for reference in crate::resource::ResourceReference::from_macro(node) {
                let media_type = match reference.purpose() {
                    crate::resource::ResourcePurpose::Image
                    | crate::resource::ResourcePurpose::Icon
                    | crate::resource::ResourcePurpose::VideoPoster => "image/png",
                    crate::resource::ResourcePurpose::Audio => "audio/ogg",
                    crate::resource::ResourcePurpose::Video => "video/mp4",
                };
                resources.push(ResolvedResource::resolved(
                    reference.range(),
                    reference.target(),
                    media_type.parse().expect("test media type"),
                    None,
                ));
            }
        }
    });
    RenderInputs::default().with_resources(resources)
}

#[test]
fn html_renderer_renders_paragraphs_and_folds_source_lines() {
    let parsed = parse("first line\nsecond line\n\nlast").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>first line second line</p>\n<p>last</p>\n"
    );
}

#[test]
fn combined_and_separate_math_ids_are_shared_with_local_references() {
    for metadata in [
        "[latexmath#energy]",
        "[#energy]\n[latexmath]",
        "[latexmath]\n[#energy]",
    ] {
        let source = format!("{metadata}\n++++\nE = mc^2\n++++\n\nSee xref:#energy[].\n");
        let parsed = parse(&source).expect("math ID");
        let output = render(&parsed.ast, &RenderPolicy::default());
        assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
        assert!(
            output
                .html
                .contains("<pre id=\"energy\" class=\"math-latex\""),
            "{}",
            output.html
        );
        assert!(output.html.contains("href=\"#energy\""), "{}", output.html);
    }
}

#[test]
fn positional_stem_languages_are_preserved_by_raw_html_output() {
    let analysis = analyze(
        ":stem: unknown-document-engine\n\n[stem#latex,tex]\n++++\nx < y\n++++\n\n:stem: latexmath\n\n[stem#ascii,asciimath]\n++++\nx < y\n++++\n",
    );
    let output = super::render(analysis.document(), &RenderPolicy::default());
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(output.html.contains("<pre id=\"latex\" class=\"math-latex\" data-math-language=\"latexmath\" data-math-display=\"block\"><code>x &lt; y\n</code></pre>"), "{}", output.html);
    assert!(output.html.contains("<pre id=\"ascii\" class=\"math-asciimath\" data-math-language=\"asciimath\" data-math-display=\"block\"><code>x &lt; y\n</code></pre>"), "{}", output.html);
}

#[test]
fn asciimath_is_escaped_raw_math_under_the_default_html_policy() {
    let parsed =
        parse("asciimath:[x < y] latexmath:[x < y]\n\n[asciimath#energy]\n++++\nx < y\n++++\n")
            .expect("math");
    let output = render(&parsed.ast, &RenderPolicy::default());
    assert!(output.diagnostics.is_empty());
    assert!(output.html.contains(
        "class=\"math-asciimath\" data-math-language=\"asciimath\" data-math-display=\"inline\""
    ));
    assert!(output.html.contains("<pre id=\"energy\" class=\"math-asciimath\" data-math-language=\"asciimath\" data-math-display=\"block\"><code>x &lt; y\n</code></pre>"), "{}", output.html);
    assert!(!output.html.contains("<script"));
}

/// The specification turns a line break inside a paragraph into a space.
/// Between two characters of a script written without word spaces, that
/// space is one the sentence never asked for, so it is not written.
#[test]
fn wrapped_lines_join_without_a_space_between_cjk_characters() {
    let parsed = parse("これは日本語の段落です。\n行を折り返しています。").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>これは日本語の段落です。行を折り返しています。</p>\n"
    );
}

/// A wrap that meets Latin text keeps its space, because a space belongs
/// between a Latin word and its neighbour.
#[test]
fn wrapped_lines_keep_the_space_where_a_line_meets_latin_text() {
    let parsed = parse("日本語とEnglish\nmixed の場合。").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>日本語とEnglish mixed の場合。</p>\n"
    );
}

/// A formatting pair keeps the spaces beside it. The unconstrained form
/// removes the need for them, so a space there was chosen by the author
/// rather than demanded by the syntax.
#[test]
fn formatting_pairs_keep_the_spaces_the_author_wrote() {
    let parsed = parse("日本語は *強調* です。\n\n日本語は**強調**です。").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>日本語は <strong>強調</strong> です。</p>\n<p>日本語は<strong>強調</strong>です。</p>\n"
    );
}

#[test]
fn constrained_formatting_keeps_its_spaces_in_latin_text() {
    let parsed = parse("English *bold* here.").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>English <strong>bold</strong> here.</p>\n"
    );
}

#[test]
fn japanese_macro_boundaries_affect_rendering_only() {
    let input = include_str!("../../../../fixtures/macros/japanese-spacing.adoc");
    let expected = include_str!("../../../../fixtures/macros/japanese-spacing.html");
    for source in [input.to_owned(), input.replace('\n', "\r\n")] {
        let analysis = analyze(&source);
        let output = render(analysis.ast(), &RenderPolicy::default());
        assert_eq!(output.html, expected);
        assert_eq!(analysis.syntax().reconstruct(), source);
    }
}

#[test]
fn keeping_explicit_macro_spaces_leaves_soft_and_forced_breaks_unchanged() {
    let policy = RenderPolicy {
        preserve_cjk_macro_space: true,
        ..RenderPolicy::default()
    };
    let input = include_str!("../../../../fixtures/macros/japanese-spacing.adoc");
    let expected = include_str!("../../../../fixtures/macros/japanese-spacing.html")
        .replace("日本語A", "日本語 A")
        .replace("日本語<code", "日本語 <code");
    for source in [input.to_owned(), input.replace('\n', "\r\n")] {
        let analysis = analyze(&source);
        assert_eq!(render(analysis.ast(), &policy).html, expected);
        assert_eq!(analysis.syntax().reconstruct(), source);
    }

    let analysis =
        analyze("注は footnote:[例]、式は stem:[x]、リンクは https://example.org/[例]です。");
    for (options, space) in [(&RenderPolicy::default(), ""), (&policy, " ")] {
        let html = render(analysis.ast(), options).html;
        assert!(html.contains(&format!("注は{space}<sup")));
        assert!(html.contains(&format!("式は{space}<code")));
        assert!(html.contains(&format!("リンクは{space}<a")));
    }
}

#[test]
fn macro_spacing_preserves_deliberate_spaces_and_literal_plus_delimiters() {
    let source =
        "日本語 +A+ と ++B++ と +++C+++ です。\n\n日本語  pass:[X] 後\n\nLatin\npass:[Y]\n";
    let output = render(analyze(source).ast(), &RenderPolicy::default());
    assert_eq!(
        output.html,
        "<p>日本語 A と B と C です。</p>\n<p>日本語  X 後</p>\n<p>Latin Y</p>\n"
    );
}

#[test]
fn an_inline_macro_drops_the_space_that_let_it_be_written() {
    let parsed = parse("本文は link:https://example.com[ラベル] です。").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>本文は<a href=\"https://example.com\">ラベル</a> です。</p>\n"
    );
}

/// The label decides nothing. What is examined is the running text before
/// the space, so a Latin label loses the space just the same.
#[test]
fn a_latin_label_does_not_change_the_decision() {
    let parsed = parse("本文は link:https://example.com[Rust] です。").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>本文は<a href=\"https://example.com\">Rust</a> です。</p>\n"
    );
}

/// The space follows from the macro being written, not from what it turns
/// into. A macro the host renders as plain text demanded its space all the
/// same, so the result does not depend on how the host was configured.
#[test]
fn a_macro_the_host_renders_as_text_still_gives_back_its_space() {
    let parsed = parse("画像は image:a.png[図] です。").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>画像は図 です。</p>\n"
    );
}

#[test]
fn resolved_block_titles_render_inline_semantics_for_captions_and_admonitions() {
    let parsed = parse(
        "= Title\n:product: AdocWeave\n\n.The *bold* {product} caption\n|===\n|cell\n|===\n\n.*Important* {product}\n[NOTE]\n====\nbody\n====\n",
    )
    .expect("parse");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<h1 class=\"document-title\" id=\"_title\">Title</h1>\n<table class=\"table-frame-all table-grid-all table-stripes-none\">\n<caption>Table 1. The <strong>bold</strong> AdocWeave caption</caption>\n<tbody>\n<tr>\n<td class=\"table-align-left table-valign-top\">cell</td>\n</tr>\n</tbody>\n</table>\n<div class=\"admonition admonition-note\"><div class=\"title\"><strong>Important</strong> AdocWeave</div>\n<p>body</p>\n</div>\n"
    );
}

#[test]
fn appendix_class_comes_from_the_shared_document_structure() {
    let parsed = parse("= Book\n:doctype: book\n\n[appendix]\n== Reference\n").expect("parse");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<h1 class=\"document-title\" id=\"_book\">Book</h1>\n<h1 class=\"appendix\" id=\"_reference\">Reference</h1>\n"
    );
}

#[test]
fn toc_and_section_numbers_render_from_document_presentation_layout() {
    let parsed = parse(
        "= Book\n:toc:\n:toclevels: 1\n:sectnums:\n\n== First\n=== Hidden child\n\n== Second\n",
    )
    .expect("parse");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<h1 class=\"document-title\" id=\"_book\">Book</h1>\n<div class=\"toc\">\n<ul>\n<li><a href=\"#_first\">1. First</a></li>\n<li><a href=\"#_second\">2. Second</a></li>\n</ul>\n</div>\n<h1 id=\"_first\">1. First</h1>\n<h2 id=\"_hidden_child\">1.1. Hidden child</h2>\n<h1 id=\"_second\">2. Second</h1>\n"
    );
}

#[test]
fn book_parts_and_appendices_keep_presentation_numbers_without_changing_ids() {
    let parsed = parse(
        "= Book\n:doctype: book\n:toc:\n:sectnums:\n\n= Part\n\n== Chapter\n\n[appendix]\n== Reference\n",
    )
    .expect("parse");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<h1 class=\"document-title\" id=\"_book\">Book</h1>\n<div class=\"toc\">\n<ul>\n<li><a href=\"#_part\">1. Part</a><ul>\n<li><a href=\"#_chapter\">1.1. Chapter</a></li>\n<li><a href=\"#_reference\">1.2. Reference</a></li>\n</ul>\n</li>\n</ul>\n</div>\n<h1 id=\"_part\">1. Part</h1>\n<h1 id=\"_chapter\">1.1. Chapter</h1>\n<h1 class=\"appendix\" id=\"_reference\">1.2. Reference</h1>\n"
    );
}

#[test]
fn cite_keeps_every_key_in_source_order_and_follows_the_unresolved_policy() {
    let source = "See cite:[smith2024, tanaka2025] and cite:[a, locator=\"p. 12\"].\n";
    let parsed = parse(source).expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default()).html;

    assert!(output.contains("<span class=\"citation\">smith2024</span>"));
    assert!(output.contains("<span class=\"citation\">tanaka2025</span>"));
    assert!(
        output.find("smith2024").expect("first key")
            < output.find("tanaka2025").expect("second key")
    );
    // A named attribute describes the citation and is not a key.
    assert!(!output.contains("p. 12"));

    let hidden = render(
        &parsed.ast,
        &RenderPolicy {
            unresolved_references: UnresolvedReferencePresentation::Hidden,
            ..RenderPolicy::default()
        },
    )
    .html;
    assert!(!hidden.contains("citation"));
}

#[test]
fn a_host_resolved_citation_replaces_the_keys_with_the_supplied_text() {
    let source = "= References\n\n[bibliography]\n== Sources\n\n* bibanchor:smith2024[] Entry\n\nSee cite:[smith2024, tanaka2025].\n";
    let analysis = analyze(source);
    let citation = &analysis.citations()[0];
    let inputs =
        RenderInputs::default().with_citations(vec![crate::citation::ResolvedCitation::resolved(
            citation.range,
            vec![
                crate::citation::CitationSegment::text("("),
                crate::citation::CitationSegment::linked("Smith 2024", "smith2024"),
                crate::citation::CitationSegment::text("; Tanaka 2025)"),
            ],
        )]);
    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);

    assert!(
        output
            .html
            .contains("(<a href=\"#smith2024\">Smith 2024</a>; Tanaka 2025)</span>")
    );
    // The host's text replaces the keys rather than joining them.
    assert!(!output.html.contains("tanaka2025"));
    assert!(output.diagnostics.is_empty());

    // The entry links back to the citation, so the landing point must exist
    // even though the host's text replaced the key that carried it.
    let backref = output
        .html
        .split("class=\"bibliography-backref\" href=\"#")
        .nth(1)
        .expect("back reference")
        .split('"')
        .next()
        .expect("back reference target");
    assert!(output.html.contains(&format!("<span id=\"{backref}\">")));
}

#[test]
fn a_resolved_citation_is_data_and_never_markup_or_a_dead_link() {
    let source = "See cite:[smith2024].\n";
    let analysis = analyze(source);
    let citation = &analysis.citations()[0];
    let inputs =
        RenderInputs::default().with_citations(vec![crate::citation::ResolvedCitation::resolved(
            citation.range,
            vec![crate::citation::CitationSegment::linked(
                "<b>Smith</b> & Co",
                "never_defined",
            )],
        )]);
    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);

    // The supplied text is escaped, and the unknown anchor leaves plain text
    // behind instead of a link that goes nowhere.
    assert!(
        output
            .html
            .contains("<span class=\"citation\">&lt;b&gt;Smith&lt;/b&gt; &amp; Co</span>")
    );
    assert!(!output.html.contains("href=\"#never_defined\""));
    assert_eq!(
        output
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect::<Vec<_>>(),
        ["unknown-citation-anchor"]
    );
}

#[test]
fn generated_bibliography_is_plain_text_and_links_both_directions() {
    let analysis = analyze("See cite:[cpp] and cite:[cpp].\n");
    let inputs =
        RenderInputs::default().with_generated_bibliography(GeneratedBibliography::new(
            "References\nfrom library",
            vec![GeneratedBibliographyEntry::new(
                "cpp",
                "Effective C++ and More Effective C++; <b>& {author} pass:[x] +x+ ++x++ +++x+++",
            )
            .with_label("C++")],
        ));

    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(output.html.matches("href=\"#cpp\">C++</a>").count(), 2);
    assert!(output.html.contains(
        "Effective C++ and More Effective C++; &lt;b&gt;&amp; {author} pass:[x] +x+ ++x++ +++x+++"
    ));
    assert!(!output.html.contains("<b>"));
    assert!(output.html.contains("<h2>References from library</h2>"));
    assert_eq!(
        output
            .html
            .matches("class=\"bibliography-backref\"")
            .count(),
        2
    );
    for target in output
        .html
        .split("class=\"bibliography-backref\" href=\"#")
        .skip(1)
        .map(|suffix| suffix.split('"').next().expect("back reference target"))
    {
        assert!(output.html.contains(&format!("id=\"{target}\"")));
    }
}

#[test]
fn resolved_citation_can_link_to_a_generated_bibliography_entry() {
    let analysis = analyze("See cite:[smith2024].\n");
    let citation = &analysis.citations()[0];
    let inputs = RenderInputs::default()
        .with_citations(vec![crate::citation::ResolvedCitation::resolved(
            citation.range,
            vec![crate::citation::CitationSegment::linked(
                "Smith (2024)",
                "smith2024",
            )],
        )])
        .with_generated_bibliography(GeneratedBibliography::new(
            "References",
            vec![GeneratedBibliographyEntry::new("smith2024", "Smith. Book.")],
        ));

    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(
        output
            .html
            .contains("<a href=\"#smith2024\">Smith (2024)</a>")
    );
    assert!(
        output
            .html
            .contains("<span id=\"smith2024\" class=\"bibliography-anchor\"></span>Smith. Book.")
    );
}

#[test]
fn generated_bibliography_reports_invalid_duplicate_shadowed_and_unused_entries() {
    let analysis = analyze(
        "[bibliography]\n== Sources\n\n* bibanchor:local[] Local\n\nSee cite:[used, local].\n",
    );
    let inputs = RenderInputs::default().with_generated_bibliography(GeneratedBibliography::new(
        "References",
        vec![
            GeneratedBibliographyEntry::new("", "invalid"),
            GeneratedBibliographyEntry::new("used", "used"),
            GeneratedBibliographyEntry::new("used", "duplicate"),
            GeneratedBibliographyEntry::new("local", "shadowed"),
            GeneratedBibliographyEntry::new("unused", "unused"),
        ],
    ));

    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);
    let codes = output
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect::<BTreeSet<_>>();

    assert_eq!(
        codes,
        BTreeSet::from([
            "duplicate-generated-bibliography-entry",
            "invalid-generated-bibliography-entry",
            "shadowed-generated-bibliography-entry",
            "unused-generated-bibliography-entry",
        ])
    );
    assert_eq!(output.html.matches("id=\"used\"").count(), 1);
    assert_eq!(output.html.matches("id=\"local\"").count(), 1);
    assert!(!output.html.contains("duplicate"));
    assert!(!output.html.contains("shadowed"));
}

fn numbered_bibliography_render(numbers: &[Option<u32>]) -> super::HtmlOutput {
    let analysis = analyze("See cite:[one], cite:[two] and cite:[three].\n");
    let keys = ["one", "two", "three"];
    let entries = keys
        .iter()
        .zip(numbers)
        .map(|(key, number)| {
            let entry = GeneratedBibliographyEntry::new(*key, format!("Entry {key}."));
            match number {
                Some(number) => entry.with_number(*number),
                None => entry,
            }
        })
        .collect();
    let inputs = RenderInputs::default()
        .with_generated_bibliography(GeneratedBibliography::new("References", entries));

    render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs)
}

fn numbering_diagnostic(output: &super::HtmlOutput) -> &Diagnostic {
    output
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "invalid-generated-bibliography-numbering")
        .unwrap_or_else(|| panic!("numbering diagnostic, got {:?}", output.diagnostics))
}

#[test]
fn a_bibliography_numbered_from_one_becomes_an_ordered_list() {
    let output = numbered_bibliography_render(&[Some(1), Some(2), Some(3)]);

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(output.html.contains("<ol>"));
    assert!(output.html.contains("</ol>"));
    assert!(!output.html.contains("<ul>"));
}

#[test]
fn a_bibliography_without_numbers_stays_an_unordered_list() {
    let output = numbered_bibliography_render(&[None, None, None]);

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(output.html.contains("<ul>"));
    assert!(!output.html.contains("<ol>"));
}

#[test]
fn numbering_only_some_entries_leaves_the_bibliography_unrendered() {
    let output = numbered_bibliography_render(&[Some(1), None, Some(3)]);

    let diagnostic = numbering_diagnostic(&output);
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(diagnostic.message.contains("only 2 of its 3 entries"));
    assert!(!output.html.contains("References"));
}

#[test]
fn a_repeated_number_leaves_the_bibliography_unrendered() {
    let output = numbered_bibliography_render(&[Some(1), Some(1), Some(3)]);

    let diagnostic = numbering_diagnostic(&output);
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(diagnostic.message.contains("`two` is numbered 1 where 2"));
    assert!(!output.html.contains("References"));
}

#[test]
fn numbers_that_do_not_start_at_one_leave_the_bibliography_unrendered() {
    let output = numbered_bibliography_render(&[Some(4), Some(5), Some(6)]);

    let diagnostic = numbering_diagnostic(&output);
    assert!(diagnostic.message.contains("`one` is numbered 4 where 1"));
    assert!(!output.html.contains("References"));
}

#[test]
fn a_gap_left_by_a_dropped_entry_leaves_the_bibliography_unrendered() {
    let analysis = analyze(
        "[bibliography]\n== Sources\n\n* bibanchor:local[] Local\n\nSee cite:[one, local, three].\n",
    );
    let inputs = RenderInputs::default().with_generated_bibliography(GeneratedBibliography::new(
        "References",
        vec![
            GeneratedBibliographyEntry::new("one", "First.").with_number(1),
            GeneratedBibliographyEntry::new("local", "Shadowed.").with_number(2),
            GeneratedBibliographyEntry::new("three", "Third.").with_number(3),
        ],
    ));

    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);

    let diagnostic = numbering_diagnostic(&output);
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(diagnostic.message.contains("`three` is numbered 3 where 2"));
    assert!(!output.html.contains("References"));
}

#[test]
fn a_citation_resolution_that_matches_nothing_is_reported_as_an_unused_input() {
    let analysis = analyze("See cite:[smith2024].\n");
    let elsewhere = analysis.references().first().map_or_else(
        || analysis.citations()[0].keys[0].range,
        |reference| reference.range,
    );
    let inputs =
        RenderInputs::default().with_citations(vec![crate::citation::ResolvedCitation::resolved(
            elsewhere,
            vec![crate::citation::CitationSegment::text("(Smith 2024)")],
        )]);
    let output = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);

    assert!(
        output
            .diagnostics
            .iter()
            .any(
                |diagnostic| diagnostic.code.as_str() == "unused-render-input"
                    && diagnostic.message.contains("citation")
            )
    );
    // Without a matching resolution the key follows the unresolved policy.
    assert!(
        output
            .html
            .contains("<span class=\"citation\">smith2024</span>")
    );
}

#[test]
fn cite_links_keys_defined_by_this_document_and_earns_a_back_reference() {
    let parsed = parse(
        "= References\n\n[bibliography]\n== Sources\n\n* bibanchor:ref[] Entry\n\nSee cite:[ref, absent].\n",
    )
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default()).html;

    // The document defines `ref`, so the citation links to the entry and the
    // entry links back.
    assert!(output.contains("<a class=\"citation\" id=\"_bibliography_ref_"));
    assert!(output.contains("href=\"#ref\">ref</a>"));
    assert_eq!(output.matches("class=\"bibliography-backref\"").count(), 1);
    // `absent` belongs to a library outside the document and stays unresolved.
    assert!(output.contains("<span class=\"citation\">absent</span>"));
}

#[test]
fn cite_and_cross_reference_back_references_are_numbered_in_source_order() {
    let parsed = parse(
        "[bibliography]\n== Sources\n\n* bibanchor:ref[] Entry\n\nFirst cite:[ref] then <<ref>> then cite:[ref].\n",
    )
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default()).html;

    // Two citations and one cross reference cite the same entry.
    assert_eq!(output.matches("class=\"bibliography-backref\"").count(), 3);
    // Back reference targets follow the order the reader meets the citing
    // sites, regardless of which pass collected them.
    let targets = output
        .match_indices("href=\"#_bibliography_ref_")
        .map(|(index, _)| {
            output[index..]
                .split('"')
                .nth(1)
                .expect("href value")
                .trim_start_matches("#_bibliography_ref_")
                .parse::<u32>()
                .expect("generated offset")
        })
        .collect::<Vec<_>>();
    let mut sorted = targets.clone();
    sorted.sort_unstable();
    assert_eq!(targets, sorted);
}

#[test]
fn empty_manual_labels_use_the_id_at_each_end_of_the_link() {
    let analysis = analyze(
        "= T\n\nSee <<book>> and cite:[book].\n\n[bibliography]\n== Works\n\n* [[[book,]]] Title.\n",
    );
    let output = render(
        analysis.ast(),
        &RenderPolicy {
            bibliography_labels: true,
            ..RenderPolicy::default()
        },
    );
    assert_eq!(output.html.matches("[book]").count(), 3);
}

#[test]
fn manual_bibliography_labels_keep_explicit_text_and_all_link_destinations() {
    let analysis = analyze(include_str!(
        "../../../../fixtures/macros/bibliography-labels.adoc"
    ));
    let default = render(analysis.ast(), &RenderPolicy::default());
    let labeled = render(
        analysis.ast(),
        &RenderPolicy {
            bibliography_labels: true,
            ..RenderPolicy::default()
        },
    );
    assert!(labeled.diagnostics.is_empty(), "{:?}", labeled.diagnostics);
    assert!(
        default
            .html
            .contains(r#"<span id="item" class="bibliography-anchor"></span>"#)
    );
    assert_eq!(labeled.html.matches(">[A &amp; &lt;B&gt;]</a>").count(), 3);
    assert!(labeled.html.contains(">custom</a>"));
    assert_eq!(
        labeled
            .html
            .matches("class=\"bibliography-backref\"")
            .count(),
        6
    );
    // Removing only the additional text must recover every ID, href and backlink.
    let mut unlabelled = labeled.html;
    for label in ["A &amp; &lt;B&gt;", "plain", "47"] {
        let definition = format!(">[{label}]</span>");
        let link = format!(">[{label}]</a>");
        assert!(unlabelled.contains(&definition));
        assert!(unlabelled.contains(&link));
        unlabelled = unlabelled
            .replace(&definition, "></span>")
            .replace(&link, &format!(">{label}</a>"));
    }
    assert_eq!(unlabelled, default.html);
}

#[test]
fn manual_label_setting_does_not_decorate_generated_bibliographies() {
    let analysis = analyze("See cite:[work].");
    let inputs = RenderInputs::default().with_generated_bibliography(GeneratedBibliography::new(
        "References",
        vec![
            GeneratedBibliographyEntry::new("work", "A book")
                .with_number(1)
                .with_label("1"),
        ],
    ));
    let default = render_with_inputs(analysis.ast(), &RenderPolicy::default(), &inputs);
    let labeled = render_with_inputs(
        analysis.ast(),
        &RenderPolicy {
            bibliography_labels: true,
            ..RenderPolicy::default()
        },
        &inputs,
    );
    assert!(labeled.diagnostics.is_empty(), "{:?}", labeled.diagnostics);
    assert!(labeled.html.contains("<ol>"));
    assert_eq!(labeled.html, default.html);
}

#[test]
fn bibliography_section_uses_catalog_entries_for_citation_back_references() {
    let parsed = parse(
        "= References\n\n[bibliography]\n== Sources\n\n* bibanchor:ref[] Entry\n\nSee <<ref,Entry>>.\n",
    )
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default()).html;

    assert!(output.contains("<span id=\"ref\" class=\"bibliography-anchor\"></span>"));
    assert!(output.contains("class=\"bibliography-backref\""));
    assert!(output.contains("id=\"_bibliography_ref_"));
    assert!(output.contains("href=\"#_bibliography_ref_"));
}

#[test]
fn bibliography_back_references_are_scoped_to_bibliography_sections() {
    let parsed = parse(
        "* bibanchor:outside[] Outside\n\nSee <<outside>>.\n\n[bibliography]\n== Sources\n\n* bibanchor:inside[] Inside\n\nSee <<inside>>.\n\n== After\n\n* bibanchor:after[] After\n\nSee <<after>>.\n",
    )
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default()).html;

    assert_eq!(output.matches("class=\"bibliography-backref\"").count(), 1);
    assert!(output.contains("href=\"#_bibliography_ref_"));
}

#[test]
fn bibliography_scope_survives_child_sections() {
    let parsed = parse(
        "= References\n\n[bibliography]\n== Sources\n\n=== Primary\n\n* bibanchor:ref[] Entry\n\nSee <<ref>>.\n\n== After\n",
    )
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default()).html;

    assert_eq!(output.matches("class=\"bibliography-backref\"").count(), 1);
}

#[test]
fn inline_regression_keeps_plain_text_html_output_unchanged() {
    let parsed = parse("plain <text>\nnext").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>plain &lt;text&gt; next</p>\n"
    );
}

#[test]
fn multiline_inline_spans_fold_source_endings_without_losing_markup() {
    let source = "before *strong\n日本語* and ``mono\r\ncode`` https://example.org[label\n続き]";
    let parsed = parse(source).expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>before <strong>strong 日本語</strong> and <code>mono code</code> <a href=\"https://example.org\">label 続き</a></p>\n"
    );
}

#[test]
fn monospace_html_escapes_code_content() {
    let parsed = parse("use `<tag>` now").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p>use <code>&lt;tag&gt;</code> now</p>\n"
    );
}

#[test]
fn strong_html_renders_nested_inlines() {
    let parsed = parse("*bold and `code`*").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p><strong>bold and <code>code</code></strong></p>\n"
    );
}

#[test]
fn emphasis_html_renders_nested_inlines() {
    let parsed = parse("_italic and *bold*_").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<p><em>italic and <strong>bold</strong></em></p>\n"
    );
}

#[test]
fn literal_block_html_escapes_content_without_inline_parsing() {
    let parsed = parse("....\n<tag> & *strong*\n....\n").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<pre>&lt;tag&gt; &amp; *strong*\n</pre>\n"
    );
}

#[test]
fn source_block_html_escapes_code_and_sanitizes_language_class() {
    let parsed = parse("[source, Rust<script>]\n----\n<&>\n----\n").expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        "<pre><code class=\"language-rust-script-\">&lt;&amp;&gt;\n</code></pre>\n"
    );
}

#[test]
fn source_block_presentation_matches_the_shared_fixture() {
    let source = include_str!("../../../../fixtures/conformance/source-block-presentation.adoc");
    let expected = include_str!("../../../../fixtures/conformance/source-block-presentation.html");
    let parsed = parse(source).expect("valid source");

    assert_eq!(render(&parsed.ast, &RenderPolicy::default()).html, expected);
}

#[test]
fn html_renderer_escapes_all_special_characters_and_raw_html() {
    let source = include_str!("../../../../fixtures/plain/escaping.adoc");
    let parsed = parse(source).expect("valid source");

    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        include_str!("../../../../fixtures/plain/escaping.html")
    );
}

#[test]
fn html_renderer_is_deterministic() {
    let parsed = parse("same input").expect("valid source");
    let options = RenderPolicy::default();

    assert_eq!(render(&parsed.ast, &options), render(&parsed.ast, &options));
}

#[test]
fn html_renderer_can_wrap_a_complete_document() {
    let parsed = parse("paragraph").expect("valid source");

    assert_eq!(
        render(
            &parsed.ast,
            &RenderPolicy {
                document_mode: HtmlDocumentMode::Complete,
                ..RenderPolicy::default()
            }
        )
        .html,
        concat!(
            "<!doctype html>\n",
            "<html lang=\"\">\n",
            "<head>\n",
            "<meta charset=\"utf-8\">\n",
            "<title>AdocWeave document</title>\n",
            "</head>\n",
            "<body>\n",
            "<p>paragraph</p>\n",
            "</body>\n",
            "</html>\n"
        )
    );
}

#[test]
fn complete_document_title_is_non_empty_and_escaped() {
    let policy = RenderPolicy {
        document_mode: HtmlDocumentMode::Complete,
        ..RenderPolicy::default()
    };
    let titled = parse("= <script> & title").expect("valid source");
    let formatted = parse("= *Formatted* title").expect("valid source");
    let untitled = parse("paragraph").expect("valid source");

    assert!(
        render(&titled.ast, &policy)
            .html
            .contains("<title>&lt;script&gt; &amp; title</title>")
    );
    assert!(
        render(&formatted.ast, &policy)
            .html
            .contains("<title>*Formatted* title</title>")
    );
    assert!(
        render(&untitled.ast, &policy)
            .html
            .contains("<title>AdocWeave document</title>")
    );
}

fn stylesheet_policy(sources: Vec<StylesheetSource>) -> RenderPolicy {
    RenderPolicy {
        document_mode: HtmlDocumentMode::Complete,
        stylesheets: StylesheetPolicy {
            sources,
            ..StylesheetPolicy::default()
        },
        ..RenderPolicy::default()
    }
}

#[test]
fn stylesheets_render_into_the_complete_document_head_in_host_order() {
    let parsed = parse(include_str!(
        "../../../../fixtures/html/head-stylesheets.adoc"
    ))
    .expect("valid source");
    let output = render(
        &parsed.ast,
        &stylesheet_policy(vec![
            StylesheetSource::External("https://example.com/a.css?a=1&b=2".to_owned()),
            StylesheetSource::Inline("p { margin: 0; }".to_owned()),
            StylesheetSource::External("https://example.com/a.css?a=1&b=2".to_owned()),
        ]),
    );

    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/html/head-stylesheets.complete.html")
    );
    assert!(output.diagnostics.is_empty());
}

#[test]
fn stylesheets_are_not_mixed_into_fragment_output() {
    let parsed = parse("paragraph").expect("valid source");
    let output = render(
        &parsed.ast,
        &RenderPolicy {
            stylesheets: StylesheetPolicy {
                sources: vec![StylesheetSource::Inline("p {}".to_owned())],
                ..StylesheetPolicy::default()
            },
            ..RenderPolicy::default()
        },
    );

    assert_eq!(output.html, "<p>paragraph</p>\n");
    assert!(
        output
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "stylesheet-not-applicable")
    );
}

#[test]
fn inline_css_cannot_terminate_the_style_element() {
    let parsed = parse("paragraph").expect("valid source");
    for css in [
        "p {}</style><script>alert(1)</script>",
        "p {}</STYLE ><script>x</script>",
        "p {}<!-- boo",
        "p {}\u{0}",
    ] {
        let output = render(
            &parsed.ast,
            &stylesheet_policy(vec![StylesheetSource::Inline(css.to_owned())]),
        );

        assert!(!output.html.contains("<style"), "css {css:?} was emitted");
        assert!(!output.html.contains("script"));
        assert!(
            output
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code.as_str() == "invalid-stylesheet-content"),
            "css {css:?} was not rejected"
        );
    }
}

#[test]
fn stylesheet_urls_are_checked_by_the_active_urls_and_escaped() {
    let parsed = parse("paragraph").expect("valid source");
    for url in [
        "javascript:alert(1)",
        "data:text/css,p{}",
        "../theme.css",
        "//evil.example/theme.css",
    ] {
        let output = render(
            &parsed.ast,
            &stylesheet_policy(vec![StylesheetSource::External(url.to_owned())]),
        );

        assert!(!output.html.contains("<link"), "url {url:?} was emitted");
        assert!(
            output
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code.as_str() == "invalid-stylesheet-url"),
            "url {url:?} was not rejected"
        );
    }

    let output = render(
        &parsed.ast,
        &stylesheet_policy(vec![StylesheetSource::External(
            "https://example.com/a.css?x=\"1\"".to_owned(),
        )]),
    );
    assert!(!output.html.contains("<link"));
}

#[test]
fn stylesheet_limits_reject_oversized_and_excess_sources() {
    let parsed = parse("paragraph").expect("valid source");
    let policy = RenderPolicy {
        document_mode: HtmlDocumentMode::Complete,
        stylesheets: StylesheetPolicy {
            sources: vec![
                StylesheetSource::Inline("p { margin: 0; }".to_owned()),
                StylesheetSource::Inline("q { margin: 0; }".to_owned()),
                StylesheetSource::Inline("body { margin: 0; }".to_owned()),
            ],
            max_inline_bytes: 16,
            max_sources: 1,
            ..StylesheetPolicy::default()
        },
        ..RenderPolicy::default()
    };
    let output = render(&parsed.ast, &policy);

    assert_eq!(output.html.matches("<style>").count(), 1);
    assert!(output.html.contains("p { margin: 0; }"));
    assert!(
        output
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "stylesheet-limit-exceeded")
    );
    assert!(!output.html.contains("body { margin: 0; }"));
}

#[test]
fn html_contract_golden_covers_fragment_and_complete_document() {
    let parsed =
        parse(include_str!("../../../../fixtures/html/contract.adoc")).expect("valid source");
    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        include_str!("../../../../fixtures/html/contract.fragment.html")
    );
    assert_eq!(
        render(
            &parsed.ast,
            &RenderPolicy {
                document_mode: HtmlDocumentMode::Complete,
                ..RenderPolicy::default()
            }
        )
        .html,
        include_str!("../../../../fixtures/html/contract.complete.html")
    );
}

#[test]
fn render_policy_allows_only_configured_safe_schemes() {
    let mut policy = RenderPolicy::default();
    assert_eq!(
        policy.classify_url("https://example.com", UrlProvenance::Authored),
        UrlDecision::Allowed
    );
    assert_eq!(
        policy.classify_url("HTTP://example.com", UrlProvenance::Authored),
        UrlDecision::Allowed
    );
    assert_eq!(
        policy.classify_url("javascript:alert(1)", UrlProvenance::Authored),
        UrlDecision::Rejected
    );
    assert_eq!(
        policy.classify_url("java%0ascript:alert(1)", UrlProvenance::Authored),
        UrlDecision::Rejected
    );
    assert_eq!(
        policy.classify_url("relative.adoc", UrlProvenance::Authored),
        UrlDecision::Rejected
    );
    assert_eq!(
        policy.classify_url("/absolute", UrlProvenance::Authored),
        UrlDecision::Rejected
    );
    assert_eq!(
        policy.classify_url("data:text/html,x", UrlProvenance::Authored),
        UrlDecision::Rejected
    );

    policy
        .active_urls
        .allowed_schemes
        .insert("mailto".to_owned());
    policy.active_urls.allow_authored_relative = true;
    assert!(policy.allows_url("mailto:user@example.com", UrlProvenance::Authored));
    assert!(policy.allows_url("relative.adoc", UrlProvenance::Authored));
    assert!(!policy.allows_url("../outside.adoc", UrlProvenance::Authored));

    let parsed = parse("link:relative.adoc[relative]").expect("parse");
    assert_eq!(
        render(&parsed.ast, &policy).html,
        "<p><a href=\"relative.adoc\">relative</a></p>\n"
    );
}

#[test]
fn external_link_attributes_are_fixed_and_do_not_apply_to_xrefs() {
    let analysis = crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze("https://example.com/[External] xref:note:123[Internal]")
        .expect("analysis");
    let policy = RenderPolicy {
        external_links: ExternalLinkPresentation::NewContext { noreferrer: true },
        ..RenderPolicy::default()
    };
    let output = render_with_inputs(
        analysis.ast(),
        &policy,
        &RenderInputs::default().with_references(vec![ResolvedReference::resolved(
            analysis.references()[0].range,
            "https://app.example/notes/123",
        )]),
    );

    assert!(
        output.html.contains(
            "href=\"https://example.com/\" target=\"_blank\" rel=\"noopener noreferrer\""
        )
    );
    assert!(
        output
            .html
            .contains("<a href=\"https://app.example/notes/123\">Internal</a>")
    );
}

#[test]
fn source_math_reference_and_resource_policies_fail_closed() {
    let source = "[source,python]\n----\nprint(1)\n----\n\nstem:[x] xref:note:secret[] image:https://example/x.png[alt]";
    let analysis = crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze(source)
        .expect("analysis");
    let image = analysis.resource_queries()[0].reference.range();
    let policy = RenderPolicy {
        source_languages: SourceLanguagePolicy {
            allowed: Some(["rust".to_owned()].into_iter().collect()),
            unknown: UnknownSourceLanguage::Diagnostic,
        },
        math_languages: MathLanguagePolicy {
            allowed: std::collections::BTreeSet::new(),
        },
        unresolved_references: UnresolvedReferencePresentation::LabelOnly,
        resources: ResourceCapabilities {
            images: false,
            media: false,
        },
        ..RenderPolicy::default()
    };
    let output = render_with_inputs(
        analysis.ast(),
        &policy,
        &RenderInputs::default().with_resources(vec![ResolvedResource::resolved(
            image,
            "https://cdn.example/x.png",
            "image/png".parse().expect("media type"),
            None,
        )]),
    );

    assert!(!output.html.contains("language-python"));
    assert!(!output.html.contains("math-latex"));
    assert!(!output.html.contains("note:secret"));
    assert!(!output.html.contains("<img"));
    let codes = output
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect::<Vec<_>>();
    assert!(codes.contains(&"source-language-not-allowed"));
    assert!(codes.contains(&"math-language-not-allowed"));
    assert!(codes.contains(&"resource-capability-disabled"));
}

#[test]
fn resolved_reference_notices_are_projected_as_render_diagnostics() {
    let analysis = crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze("xref:note:123#missing[Note]")
        .expect("analysis");
    let output = render_with_inputs(
        analysis.ast(),
        &RenderPolicy::default(),
        &RenderInputs::default().with_references(vec![
            ResolvedReference::resolved(
                analysis.references()[0].range,
                "https://app.example/notes/123",
            )
            .with_notices(vec![crate::reference::ResolutionNotice {
                kind: crate::reference::ResolutionNoticeKind::Fallback,
            }]),
        ]),
    );

    assert_eq!(
        output.diagnostics[0].code.as_str(),
        "reference-resolution-fallback"
    );
}

#[test]
fn kind_only_reference_failure_uses_a_fixed_diagnostic() {
    let analysis = crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze("xref:record:private[Public label]")
        .expect("analysis");
    let output = render_with_inputs(
        analysis.ast(),
        &RenderPolicy::default(),
        &RenderInputs::default().with_references(vec![ResolvedReference::failed(
            analysis.references()[0].range,
            crate::reference::ResolverFailure {
                kind: crate::reference::ResolutionFailureKind::MissingTarget,
            },
        )]),
    );

    assert_eq!(output.html, "<p>Public label</p>\n");
    assert_eq!(
        output.diagnostics[0].code.as_str(),
        "missing-reference-target"
    );
    assert_eq!(output.diagnostics[0].message, "reference resolution failed");
}

#[test]
fn resolved_display_text_is_plain_text_and_only_fills_an_empty_label() {
    let analysis = crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze(
            "xref:note:01800000-0000-7000-8000-000000000001[]\n\n\
             xref:note:01800000-0000-7000-8000-000000000002[Authored *label*]",
        )
        .expect("analysis");
    let inputs = RenderInputs::default().with_references(vec![
        ResolvedReference::resolved(
            analysis.references()[0].range,
            "/notes/01800000-0000-7000-8000-000000000001",
        )
        .with_display_text("公開 <タイトル> & *not markup*"),
        ResolvedReference::resolved(
            analysis.references()[1].range,
            "/notes/01800000-0000-7000-8000-000000000002",
        )
        .with_display_text("Resolver title must not replace the authored label"),
    ]);

    let output = render_with_inputs(
        analysis.ast(),
        &RenderPolicy {
            active_urls: crate::url::ActiveUrlPolicy {
                allow_resolved_root_relative: true,
                ..crate::url::ActiveUrlPolicy::default()
            },
            ..RenderPolicy::default()
        },
        &inputs,
    );

    assert_eq!(
        output.html,
        "<p><a href=\"/notes/01800000-0000-7000-8000-000000000001\">公開 &lt;タイトル&gt; &amp; *not markup*</a></p>\n\
         <p><a href=\"/notes/01800000-0000-7000-8000-000000000002\">Authored <strong>label</strong></a></p>\n"
    );
}

#[test]
fn failed_empty_label_hides_the_target_in_label_only_mode() {
    let analysis = crate::core::Engine::new(crate::core::AnalysisOptions::default())
        .analyze("xref:note:private[]")
        .expect("analysis");
    let inputs = RenderInputs::default().with_references(vec![ResolvedReference::failed(
        analysis.references()[0].range,
        crate::reference::ResolverFailure {
            kind: crate::reference::ResolutionFailureKind::MissingTarget,
        },
    )]);

    let output = render_with_inputs(
        analysis.ast(),
        &RenderPolicy {
            unresolved_references: UnresolvedReferencePresentation::LabelOnly,
            ..RenderPolicy::default()
        },
        &inputs,
    );

    assert_eq!(output.html, "<p></p>\n");
    assert!(!output.html.contains("private"));
}

#[test]
fn html_contract_has_explicit_allowlists() {
    assert_eq!(crate::VERSION, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        ALLOWED_ELEMENTS,
        [
            "a",
            "audio",
            "body",
            "blockquote",
            "br",
            "caption",
            "cite",
            "code",
            "dd",
            "details",
            "div",
            "dl",
            "dt",
            "em",
            "figcaption",
            "figure",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "head",
            "hr",
            "html",
            "img",
            "kbd",
            "li",
            "link",
            "mark",
            "meta",
            "ol",
            "p",
            "pre",
            "span",
            "strong",
            "style",
            "sub",
            "summary",
            "sup",
            "table",
            "tbody",
            "td",
            "tfoot",
            "th",
            "thead",
            "title",
            "tr",
            "ul",
            "video"
        ]
    );
    assert_eq!(
        ALLOWED_ATTRIBUTES,
        [
            "alt",
            "charset",
            "class",
            "colspan",
            "controls",
            "data-checked",
            "data-language",
            "data-line-numbers",
            "data-line-start",
            "data-math-display",
            "data-math-language",
            "height",
            "href",
            "id",
            "lang",
            "open",
            "poster",
            "rel",
            "rowspan",
            "src",
            "target",
            "title",
            "value",
            "width"
        ]
    );
    assert_eq!(
        ALLOWED_CLASSES,
        [
            "author",
            "admonition",
            "admonition-caution",
            "admonition-important",
            "admonition-note",
            "admonition-tip",
            "admonition-warning",
            "attribution",
            "appendix",
            "bibliography-anchor",
            "bibliography-backref",
            "button",
            "callout-list",
            "callout-number",
            "checklist-marker",
            "citation",
            "citation-link",
            "document-title",
            "example",
            "footnote",
            "footnote-backref",
            "footnote-ref",
            "footnotes",
            "image-block",
            "index-term",
            "language-*",
            "lead",
            "listing-block",
            "literal-block",
            "math-latex",
            "math-asciimath",
            "math-typst",
            "menu",
            "open",
            "orgname",
            "page-break",
            "revision",
            "role-*",
            "quote",
            "sidebar",
            "source-block",
            "table-align-center",
            "table-align-left",
            "table-align-right",
            "table-valign-bottom",
            "table-valign-middle",
            "table-valign-top",
            "table-frame-all",
            "table-frame-ends",
            "table-frame-none",
            "table-frame-sides",
            "table-grid-all",
            "table-grid-cols",
            "table-grid-none",
            "table-grid-rows",
            "table-stripes-all",
            "table-stripes-even",
            "table-stripes-hover",
            "table-stripes-none",
            "table-stripes-odd",
            "toc",
            "title",
            "titled-block",
            "verse"
        ]
    );
    let parsed = parse("paragraph").expect("parse");
    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).package_version,
        crate::VERSION
    );
}

fn output_inventory(html: &str) -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
    let mut elements = BTreeSet::new();
    let mut attributes = BTreeSet::new();
    let mut classes = BTreeSet::new();
    let mut remaining = html;
    while let Some(start) = remaining.find('<') {
        remaining = &remaining[start + 1..];
        let Some(end) = remaining.find('>') else {
            break;
        };
        let tag = &remaining[..end];
        remaining = &remaining[end + 1..];
        let tag = tag.trim_start();
        if tag.starts_with('!') {
            continue;
        }
        let tag = tag.strip_prefix('/').unwrap_or(tag);
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let name = &tag[..name_end];
        elements.insert(name.to_owned());
        if name_end == tag.len() || tag.starts_with('/') {
            continue;
        }
        let mut rest = &tag[name_end..];
        while !rest.trim_start().is_empty() {
            rest = rest.trim_start();
            let attribute_end = rest
                .find(|character: char| character.is_whitespace() || character == '=')
                .unwrap_or(rest.len());
            let attribute = &rest[..attribute_end];
            attributes.insert(attribute.to_owned());
            rest = &rest[attribute_end..];
            if let Some(value) = rest.strip_prefix("=\"") {
                let value_end = value.find('"').expect("serialized attribute is quoted");
                if attribute == "class" {
                    classes.extend(
                        value[..value_end]
                            .split_ascii_whitespace()
                            .map(str::to_owned),
                    );
                }
                rest = &value[value_end + 1..];
            }
        }
    }
    (elements, attributes, classes)
}

#[test]
fn generated_output_inventory_is_within_the_public_allowlists() {
    let parsed = parse(
        "= Inventory\n:toc:\n\n== Section\n\n[NOTE]\n====\nbody\n====\n\n[source,rust,linenums]\n----\nfn main() {}\n----\n\n[cols=\"1,1\",options=\"header\"]\n|===\n|a |b\n|c |d\n|===\n\n* item\n",
    )
    .expect("parse");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    let (elements, attributes, classes) = output_inventory(&html);

    assert!(!elements.is_empty());
    assert!(!attributes.is_empty());
    assert!(!classes.is_empty());
    assert!(
        elements
            .iter()
            .all(|element| ALLOWED_ELEMENTS.contains(&element.as_str())),
        "unexpected elements: {elements:?}"
    );
    assert!(
        attributes
            .iter()
            .all(|attribute| ALLOWED_ATTRIBUTES.contains(&attribute.as_str())),
        "unexpected attributes: {attributes:?}"
    );
    assert!(
        classes.iter().all(|class| {
            ALLOWED_CLASSES.contains(&class.as_str())
                || (ALLOWED_CLASSES.contains(&"language-*")
                    && class.starts_with("language-")
                    && class.len() > "language-".len())
        }),
        "unexpected classes: {classes:?}"
    );
}

#[test]
fn html_security_never_passes_input_elements_or_attributes_through() {
    let parsed = parse(
        "<script>alert(1)</script>\n\
         <svg onload=\"alert(1)\"></svg>\n\
         <p style=\"color:red\">unsafe</p>\n",
    )
    .expect("valid source");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;

    assert!(!html.contains("<script"));
    assert!(!html.contains("<svg"));
    assert!(!html.contains("<svg onload="));
    assert!(!html.contains("<p style="));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("&lt;svg onload=&#34;alert(1)&#34;&gt;"));

    let parsed =
        parse("[#safe.evil%interactive,onclick=\"alert(1)\",style=\"display:none\"]\nText\n")
            .expect("metadata source");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    assert_eq!(html, "<p id=\"safe\">Text</p>\n");
    assert!(!html.contains("onclick"));
    assert!(!html.contains("display:none"));
    assert!(!html.contains("evil"));

    let parsed = parse(
        "++++\n<script>alert(1)</script>\n++++\n\n////\n<script>hidden</script>\n////\n\n====\ninside *safe*\n====\n",
    )
    .expect("delimited source");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>"));
    assert!(!html.contains("hidden"));
    assert!(html.contains("<p>inside <strong>safe</strong></p>"));
}

#[test]
fn document_attributes_are_substituted_once_and_exposed_as_metadata() {
    let parsed = parse("= Note\n:name: <Alice>\n\nHello {name}; {missing}.\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<h1 class=\"document-title\" id=\"_note\">Note</h1>\n\
         <p>Hello &lt;Alice&gt;; {missing}.</p>\n"
    );
    assert_eq!(
        output.document_attributes.get("name"),
        Some(&"<Alice>".to_owned())
    );
}

#[test]
fn links_apply_attributes_labels_and_active_urls() {
    let parsed = parse(
        "= Links\n:host: example.com\n\n\
         https://{host}[*safe*] javascript:alert(1)[unsafe]\n",
    )
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert!(
        output
            .html
            .contains("<a href=\"https://example.com\"><strong>safe</strong></a>")
    );
    assert!(output.html.contains(" unsafe</p>"));
    assert!(!output.html.contains("javascript:"));
    assert!(
        output
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "invalid-url-scheme")
    );
}

#[test]
fn link_target_attributes_expand_recursively() {
    let parsed = parse("= Links\n:b: expanded\n:a: {b}\n\nhttps://example.com/{a}[target]\n")
        .expect("parse");
    let AstBlock::Paragraph(paragraph) = &parsed.ast.blocks()[1] else {
        panic!("paragraph");
    };
    let Inline::Link(link) = &paragraph.inlines[0] else {
        panic!("link");
    };

    assert_eq!(link.target, "https://example.com/expanded");
}

#[test]
fn ordered_substitutions_render_styles_replacements_and_safe_passthroughs() {
    let parsed = parse("= Pipeline\n:b: value\n:a: {b}\n\n{a} #mark# H~2~O E=mc^2^ \"`double`\" (C) ... +<b>*raw*</b>+\n\n++++\n<script>alert(1)</script>\n++++\n").expect("parse");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    assert!(html.contains("<p>value <mark>mark</mark> H<sub>2</sub>O E=mc<sup>2</sup> “double” © … &lt;b&gt;*raw*&lt;/b&gt;</p>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>"));
}

#[test]
fn cross_references_resolve_locally_or_from_safe_host_results() {
    let source = "[[local]]\n== Local\n\n<<local,Here>> xref:other.adoc#part[There]";
    let parsed = parse(source).expect("parse");
    let external = parsed
        .ast
        .blocks()
        .iter()
        .find_map(|block| match block {
            AstBlock::Paragraph(paragraph) => {
                paragraph.inlines.iter().find_map(|inline| match inline {
                    Inline::Reference(reference)
                        if matches!(reference.target, Some(ReferenceKey::Document { .. })) =>
                    {
                        Some(reference.range)
                    }
                    _ => None,
                })
            }
            _ => None,
        })
        .expect("external reference");
    let output = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &RenderInputs::default().with_references(vec![ResolvedReference::resolved(
            external,
            "https://notes.example/part",
        )]),
    );

    assert!(output.html.contains("<a href=\"#local\">Here</a>"));
    assert!(
        output
            .html
            .contains("<a href=\"https://notes.example/part\">There</a>")
    );
    assert!(output.diagnostics.is_empty());
}

#[test]
fn unresolved_cross_references_render_as_safe_non_links() {
    let parsed = parse("xref:#missing[<Missing>] xref:other.adoc[Other]").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(output.html, "<p>&lt;Missing&gt; Other</p>\n");
    assert_eq!(
        output
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect::<Vec<_>>(),
        ["unresolved-cross-reference", "unresolved-cross-reference"]
    );
}

#[test]
fn heading_html_and_ids_match_fixture() {
    let source = include_str!("../../../../fixtures/heading/basic.adoc");
    let parsed = parse(source).expect("valid source");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/heading/basic.html")
    );
    assert_eq!(
        output
            .heading_ids
            .iter()
            .map(|heading| heading.id.as_str())
            .collect::<Vec<_>>(),
        [
            "_document_title",
            "_hello_world",
            "_日本語",
            "_hello_world_2"
        ]
    );
}

#[test]
fn heading_html_can_omit_document_title() {
    let parsed = parse("= Title\n\n== Section").expect("valid source");
    let output = render(
        &parsed.ast,
        &RenderPolicy {
            render_document_title: false,
            ..RenderPolicy::default()
        },
    );

    assert_eq!(output.html, "<h1 id=\"_section\">Section</h1>\n");
}

#[test]
fn embedded_headings_shift_without_changing_the_document_or_links() {
    let parsed = parse("= Title\n:toc:\n:sectnums:\n\n[#intro]\n== Intro\n\n=== Second\n\n==== Third\n\n===== Fourth\n\n====== Fifth\n\n[discrete]\n== Aside\n\n<<intro,Back>>\n").expect("valid source");
    let baseline = render(&parsed.ast, &RenderPolicy::default());
    let embedded = render(
        &parsed.ast,
        &RenderPolicy {
            section_heading_level: super::SectionHeadingLevel::H2,
            ..RenderPolicy::default()
        },
    );

    assert_eq!(baseline.heading_ids, embedded.heading_ids);
    assert!(embedded.html.contains("<h1 class=\"document-title\""));
    assert!(embedded.html.contains("<h2 id=\"intro\">"));
    assert!(embedded.html.contains("<h2 id=\"_aside\">"));
    assert_eq!(embedded.html.matches("href=\"#intro\"").count(), 2);
    assert!(
        baseline
            .html
            .contains("<h5 id=\"_fifth\">1.1.1.1.1. Fifth</h5>")
    );
    assert!(
        embedded
            .html
            .contains("<h6 id=\"_fifth\">1.1.1.1.1. Fifth</h6>")
    );
}

#[test]
fn heading_id_has_a_deterministic_empty_fallback() {
    let parsed = parse("== !!!").expect("valid source");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(output.heading_ids[0].id, "_section");
}

#[test]
fn anchors_use_the_same_ids_in_html_and_reference_index() {
    let parsed =
        parse("[[heading-id]]\n== Heading\n\n[#paragraph-id]\nParagraph\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<h1 id=\"heading-id\">Heading</h1>\n\
         <p id=\"paragraph-id\">Paragraph</p>\n"
    );
    let target_ids = crate::document::reference_targets_ast(&parsed.ast)
        .into_iter()
        .map(|target| target.id)
        .collect::<Vec<_>>();
    assert_eq!(target_ids, ["heading-id", "paragraph-id"]);
}

#[test]
fn lists_render_nested_and_continued_blocks() {
    let parsed = parse("* one\n** nested\n* code\n+\n....\n<raw>\n....\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert!(output.html.contains("<li>one\n<ul>"));
    assert!(output.html.contains("<pre>&lt;raw&gt;"));
}

#[test]
fn ordered_list_multiline_principal_text_stays_in_each_item() {
    let parsed = parse(". ほげ\n  ほげ\n. ほが\n  ほが\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<ol>\n<li>ほげ   ほげ</li>\n<li>ほが   ほが</li>\n</ol>\n"
    );
}

#[test]
fn ordered_list_multiline_principal_text_renders_an_explicit_hard_break() {
    let parsed = parse(". first +\ncontinued\n. second\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<ol>\n<li>first<br>\ncontinued</li>\n<li>second</li>\n</ol>\n"
    );
}

#[test]
fn description_list_next_line_text_renders_inside_dd() {
    let parsed = parse("用語::\n次の行の説明です。\n第2用語::\n第2の説明です。\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<dl>\n<dt>用語</dt>\n<dd>次の行の説明です。</dd>\n\
         <dt>第2用語</dt>\n<dd>第2の説明です。</dd>\n</dl>\n"
    );
}

#[test]
fn description_list_next_line_text_matches_the_same_line_form() {
    let next_line = parse("用語::\n説明です。\n").expect("parse");
    let same_line = parse("用語:: 説明です。\n").expect("parse");
    let policy = RenderPolicy::default();

    assert_eq!(
        render(&next_line.ast, &policy).html,
        render(&same_line.ast, &policy).html
    );
}

#[test]
fn lists_match_the_supported_asciidoctor_fixture() {
    let parsed = parse(include_str!(
        "../../../../fixtures/lists/asciidoctor-compatible.adoc"
    ))
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/lists/asciidoctor-compatible.html")
    );
}

#[test]
fn checklist_markers_expose_their_own_state_in_nested_lists() {
    let source = "* [x] 既読\n** [ ] 未読\n* 通常\n";
    let parsed = parse(source).expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());
    assert_eq!(
        output.html,
        concat!(
            "<ul>\n",
            "<li><span class=\"checklist-marker\" data-checked=\"true\">☑</span> 既読\n",
            "<ul>\n",
            "<li><span class=\"checklist-marker\" data-checked=\"false\">☐</span> 未読</li>\n",
            "</ul>\n",
            "</li>\n",
            "<li>通常</li>\n",
            "</ul>\n",
        )
    );
}

#[test]
fn standard_list_forms_render_semantic_html() {
    let parsed = parse(include_str!(
        "../../../../fixtures/lists/standard-forms.adoc"
    ))
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/lists/standard-forms.html")
    );
}

#[test]
fn ordered_list_html_does_not_bypass_the_public_attribute_allowlist() {
    let parsed = parse("[start=3,%reversed,upperroman]\n. one\n. two\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(output.html, "<ol>\n<li>one</li>\n<li>two</li>\n</ol>\n");
}

#[test]
fn standard_table_forms_render_allowlisted_semantic_html() {
    let parsed = parse(include_str!(
        "../../../../fixtures/tables/standard-forms.adoc"
    ))
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/tables/standard-forms.html")
    );
}

#[test]
fn table_presentation_renders_only_fixed_classes_and_caption() {
    let parsed =
        parse(".Example\n[frame=ends,grid=rows,stripes=even,width=75%]\n|===\n|value\n|===\n")
            .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<table class=\"table-frame-ends table-grid-rows table-stripes-even\" width=\"75%\">\n<caption>Table 1. Example</caption>\n<tbody>\n<tr>\n<td class=\"table-align-left table-valign-top\">value</td>\n</tr>\n</tbody>\n</table>\n"
    );
}

#[test]
fn table_presentation_uses_the_first_attribute_and_accepts_unitless_width() {
    let parsed = parse("[frame=ends,frame=sides,width=75]\n|===\n|value\n|===\n").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        "<table class=\"table-frame-ends table-grid-all table-stripes-none\" width=\"75%\">\n<tbody>\n<tr>\n<td class=\"table-align-left table-valign-top\">value</td>\n</tr>\n</tbody>\n</table>\n"
    );
}

#[test]
fn advanced_table_formats_and_asciidoc_cells_render_from_typed_content() {
    let source = "[format=csv,options=header]\n|===\nname,value\nalpha,\"one, two\"\n|===\n\n[cols=a]\n|===\n|Paragraph.\n\n* one\n* two\n|===\n";
    let parsed = parse(source).expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());
    assert!(output.html.contains("<thead>"));
    assert!(
        output
            .html
            .contains("<td class=\"table-align-left table-valign-top\">one, two</td>")
    );
    assert!(
        output
            .html
            .contains("<td class=\"table-align-left table-valign-top\"><p>Paragraph.</p>\n<ul>")
    );
    assert!(output.html.contains("<li>one</li>"));
}

#[test]
fn asciidoc_table_cells_preserve_comment_like_verbatim_lines() {
    let source = "[cols=a]\n|===\na|....\n// literal must remain\n\n....\n|===\n";
    let parsed = parse(source).expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert!(
        output
            .html
            .contains("<pre>// literal must remain\n\n</pre>")
    );
}

#[test]
fn asciidoc_cells_lower_block_presentations_like_root_blocks() {
    let source = "[cols=a]\n|===\na|[TIP]\n====\ncell *tip*.\n====\n|===\n\n[cols=a]\n|===\na|[quote,Author,Work]\n____\ncell *quote*.\n____\n|===\n\n[cols=a]\n|===\na|[verse,Poet,Poem]\n____\nline one\nline two\n____\n|===\n";
    let parsed = parse(source).expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert!(
        output
            .html
            .contains("<div class=\"admonition admonition-tip\">")
    );
    assert!(output.html.contains("<div class=\"quote\">"));
    assert!(output.html.contains("<div class=\"verse\">"));
    assert!(output.html.contains("<cite>Work</cite>"));
    assert!(output.html.contains("<cite>Poem</cite>"));
}

#[test]
fn standard_macros_render_resources_through_the_html_policy() {
    let parsed = parse(include_str!("../../../../fixtures/macros/standard.adoc")).expect("parse");
    let output = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &echo_resource_inputs(&parsed.ast),
    );
    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/macros/standard.html")
    );

    let parsed = parse("kbd:[Ctrl+C] btn:[Save] menu:File[Open]").expect("parse");
    let output = render(
        &parsed.ast,
        &RenderPolicy {
            render_ui_macros: true,
            ..RenderPolicy::default()
        },
    );
    assert_eq!(
        output.html,
        "<p><kbd>Ctrl+C</kbd> <span class=\"button\">Save</span> <span class=\"menu\">File › Open</span></p>\n"
    );

    let unsafe_resource = parse("image:javascript:alert(1)[safe fallback]").expect("parse");
    let output = render_with_inputs(
        &unsafe_resource.ast,
        &RenderPolicy::default(),
        &echo_resource_inputs(&unsafe_resource.ast),
    );
    assert_eq!(output.html, "<p>safe fallback</p>\n");
    assert!(!output.html.contains("<img"));
    assert_eq!(output.diagnostics[0].code.as_str(), "invalid-url-scheme");
}

#[test]
fn mismatched_media_types_do_not_emit_active_elements() {
    let parsed = parse("image:https://example.org/diagram.bin[Diagram]").expect("parse");
    let range = crate::resource::ResourceReference::from_macro(
        parsed
            .ast
            .blocks
            .iter()
            .find_map(|block| match block {
                AstBlock::Paragraph(paragraph) => paragraph.inlines.iter().find_map(|inline| {
                    if let Inline::Macro(node) = inline {
                        Some(node)
                    } else {
                        None
                    }
                }),
                _ => None,
            })
            .expect("macro"),
    )[0]
    .range();
    let output = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &RenderInputs::default().with_resources(vec![ResolvedResource::resolved(
            range,
            "https://cdn.example/diagram.bin",
            MediaType::parse("audio/mpeg").expect("media type"),
            None,
        )]),
    );
    assert_eq!(output.html, "<p>Diagram</p>\n");
    assert_eq!(
        output.diagnostics[0].code.as_str(),
        "resource-media-type-mismatch"
    );
}

#[test]
fn media_attributes_and_independently_resolved_poster_are_allowlisted() {
    let parsed = parse(
        "video:https://example.org/demo.mp4[Demo,640,360,poster=https://example.org/poster.jpg,title=Presentation]",
    )
    .expect("parse");
    let inputs = echo_resource_inputs(&parsed.ast);
    assert_eq!(inputs.resources().len(), 2);
    let output = render_with_inputs(&parsed.ast, &RenderPolicy::default(), &inputs);
    assert_eq!(
        output.html,
        "<p><video src=\"https://example.org/demo.mp4\" controls width=\"640\" height=\"360\" poster=\"https://example.org/poster.jpg\" title=\"Presentation\"></video></p>\n"
    );
    assert!(output.diagnostics.is_empty());

    let primary_only = RenderInputs::default().with_resources(vec![inputs.resources()[0].clone()]);
    let output = render_with_inputs(&parsed.ast, &RenderPolicy::default(), &primary_only);
    assert!(
        output
            .html
            .contains("<video src=\"https://example.org/demo.mp4\" controls")
    );
    assert!(!output.html.contains(" poster="));
    assert_eq!(output.diagnostics[0].code.as_str(), "unresolved-resource");

    let poster_disabled = render_with_inputs(
        &parsed.ast,
        &RenderPolicy {
            resources: ResourceCapabilities {
                images: false,
                media: true,
            },
            ..RenderPolicy::default()
        },
        &inputs,
    );
    assert!(poster_disabled.html.contains("<video "));
    assert!(!poster_disabled.html.contains(" poster="));
    assert_eq!(
        poster_disabled.diagnostics[0].code.as_str(),
        "resource-capability-disabled"
    );

    let mismatched_poster = RenderInputs::default().with_resources(vec![
        inputs.resources()[0].clone(),
        ResolvedResource::resolved(
            inputs.resources()[1].source_range,
            "https://example.org/poster.mp3",
            "audio/mpeg".parse().expect("media type"),
            None,
        ),
    ]);
    let output = render_with_inputs(&parsed.ast, &RenderPolicy::default(), &mismatched_poster);
    assert!(output.html.contains("<video "));
    assert!(!output.html.contains(" poster="));
    assert_eq!(
        output.diagnostics[0].code.as_str(),
        "resource-media-type-mismatch"
    );

    let empty = parse("video:https://example.org/demo.mp4[Demo,poster=]").expect("parse");
    let output = render_with_inputs(
        &empty.ast,
        &RenderPolicy::default(),
        &echo_resource_inputs(&empty.ast),
    );
    assert!(output.html.contains("<video "));
    assert!(!output.html.contains(" poster="));
    assert!(output.diagnostics.is_empty());
}

#[test]
fn render_inputs_handle_missing_failed_duplicate_and_unused_resources_deterministically() {
    let parsed = parse("image:https://source.example/image.png[alt]").expect("parse");
    let resolved = echo_resource_inputs(&parsed.ast).resources()[0].clone();

    let missing = render(&parsed.ast, &RenderPolicy::default());
    assert_eq!(missing.html, "<p>alt</p>\n");
    assert_eq!(missing.diagnostics[0].code.as_str(), "unresolved-resource");

    let failed = ResolvedResource::failed(
        resolved.source_range,
        crate::resource::ResourceFailure {
            kind: crate::resource::ResourceFailureKind::PermissionDenied,
        },
    );
    let failed = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &RenderInputs::default().with_resources(vec![failed]),
    );
    assert_eq!(
        failed.diagnostics[0].code.as_str(),
        "resource-permission-denied"
    );

    let duplicate = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &RenderInputs::default().with_resources(vec![resolved.clone(), resolved.clone()]),
    );
    assert_eq!(
        duplicate.diagnostics[0].code.as_str(),
        "duplicate-render-input"
    );

    let unused_range =
        crate::source::TextRange::new(crate::source::TextSize::ZERO, crate::source::TextSize::ZERO)
            .expect("range");
    let unused = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &RenderInputs::default().with_resources(vec![
            resolved,
            ResolvedResource::resolved(
                unused_range,
                "https://unused.example/image.png",
                "image/png".parse().expect("media type"),
                None,
            ),
        ]),
    );
    assert!(unused.html.contains("<img"));
    assert_eq!(unused.diagnostics[0].code.as_str(), "unused-render-input");
}

#[test]
fn reference_fallback_preserves_the_source_scheme_spelling() {
    let parsed = parse("xref:Note:123[]").expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert!(output.html.contains("Note:123"));
}

#[test]
fn stem_html_is_escaped_and_matches_the_substitution_fixture() {
    let parsed =
        parse(include_str!("../../../../fixtures/stem/substitutions.adoc")).expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/stem/substitutions.html")
    );
    assert!(!output.html.contains("<z>"));
}

#[test]
fn math_contract_exposes_language_and_display_without_executing_source() {
    let parsed = parse(
        "latexmath:[<script>alert(1)</script>]\n\n[latexmath]\n++++\n<img src=x onerror=alert(1)>\n++++\n",
    )
    .expect("parse math contract fixture");
    let output = render(&parsed.ast, &RenderPolicy::default());

    assert!(output.html.contains(
        "<code class=\"math-latex\" data-math-language=\"latexmath\" data-math-display=\"inline\">"
    ));
    assert!(output.html.contains(
        "<pre class=\"math-latex\" data-math-language=\"latexmath\" data-math-display=\"block\"><code>"
    ));
    assert!(!output.html.contains("<script>"));
    assert!(!output.html.contains("<img"));
    assert!(output.html.contains("&lt;script&gt;"));
    assert!(output.html.contains("&lt;img src=x onerror=alert(1)&gt;"));
}

/// A footnote body is prose: links, formatting, attribute references, and an
/// escaped bracket render as they do in a paragraph, and a bracketed label
/// inside the body does not leak the rest of the body into the paragraph.
#[test]
fn footnote_bodies_render_as_inline_content() {
    let parsed = parse(concat!(
        ":who: 筆者\n\n",
        "本文 footnote:[なお筆者は https://asciidoc.org/[AsciiDoc] 信者です] 続き。\n",
        "footnote:[Hello, world] footnote:[*強調* と {who} と \\] です]\n",
    ))
    .expect("parse");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    assert!(html.contains("</sup> 続き。"), "{html}");
    assert!(
        html.contains(
            "<li id=\"_footnote_1\">なお筆者は<a href=\"https://asciidoc.org/\">AsciiDoc</a> 信者です <a"
        ),
        "{html}"
    );
    assert!(
        html.contains("<li id=\"_footnote_2\">Hello, world <a"),
        "{html}"
    );
    assert!(
        html.contains("<li id=\"_footnote_3\"><strong>強調</strong> と 筆者 と ] です <a"),
        "{html}"
    );
}

fn role_policy(allowed: &[&str], unknown: super::UnknownRole) -> RenderPolicy {
    RenderPolicy {
        roles: super::RolePolicy {
            allowed: allowed.iter().map(|role| (*role).to_owned()).collect(),
            unknown,
        },
        ..RenderPolicy::default()
    }
}

/// Example, sidebar, and open blocks are containers the reader can see: the
/// wrapper names the kind and the block title leads the content, like an
/// admonition. A quote delimiter without a quote style stays transparent.
#[test]
fn compound_blocks_render_a_wrapper_with_their_title() {
    let parsed = parse(concat!(
        ".Exampleのタイトル\n====\n例の本文\n====\n\n",
        "****\n脇道\n****\n\n",
        "[[def-a]]\n.定義 1\n--\n本文\n--\n\n",
        "____\n引用\n____\n",
    ))
    .expect("parse");
    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        concat!(
            "<div class=\"example\">\n<div class=\"title\">Example 1. Exampleのタイトル</div>\n<p>例の本文</p>\n</div>\n",
            "<div class=\"sidebar\">\n<p>脇道</p>\n</div>\n",
            "<div id=\"def-a\" class=\"open\">\n<div class=\"title\">定義 1</div>\n<p>本文</p>\n</div>\n",
            "<p>引用</p>\n",
        )
    );
}

#[test]
fn block_titles_render_inline_content_and_footnote_links_once() {
    for (name, body) in [
        ("paragraph", "body\n"),
        ("unordered list", "* body\n"),
        ("ordered list", ". body\n"),
        ("description list", "term:: body\n"),
        ("callout list", "<1> body\n"),
        ("open", "--\nbody\n--\n"),
        ("bare quote", "____\nbody\n____\n"),
        ("quote", "[quote,Author,Book]\n____\nbody\n____\n"),
        ("verse", "[verse,Author,Book]\n____\nbody\n____\n"),
        ("literal paragraph", " body\n"),
        ("math", "[latexmath]\n++++\nx=1\n++++\n"),
        ("passthrough", "++++\n<b>body</b>\n++++\n"),
        ("source", "[source,rust]\n----\nfn main() {}\n----\n"),
        ("listing", "----\nbody\n----\n"),
        ("literal", "....\nbody\n....\n"),
        ("example", "====\nbody\n====\n"),
        ("sidebar", "****\nbody\n****\n"),
        ("table", "|===\n|body\n|===\n"),
        ("image", "image::https://example.org/image.png[body]\n"),
        ("admonition paragraph", "NOTE: body\n"),
        ("admonition block", "[NOTE]\n====\nbody\n====\n"),
        ("collapsible", "[%collapsible]\n====\nbody\n====\n"),
    ] {
        let parsed = parse(&format!(
            "[#target.marked]\n.Unique *title* <<destination>> footnote:[note]\n{body}\n[#destination]\n== Destination\n"
        ))
        .expect(name);
        let output = render_with_inputs(
            &parsed.ast,
            &role_policy(&["marked"], super::UnknownRole::Diagnostic),
            &echo_resource_inputs(&parsed.ast),
        );
        assert!(
            output.diagnostics.is_empty(),
            "{name}: {:?}",
            output.diagnostics
        );
        let html = &output.html;
        for expected in [
            "Unique <strong>title</strong>",
            "<a href=\"#destination\">Destination</a>",
            "id=\"target\"",
            "role-marked",
            "id=\"_footnoteref_1_1\"",
            "href=\"#_footnoteref_1_1\"",
            "id=\"_footnote_1\"",
            "href=\"#_footnote_1\"",
        ] {
            assert_eq!(
                html.matches(expected).count(),
                1,
                "{name}: {expected}\n{html}"
            );
        }
    }
}

#[test]
fn block_titles_match_the_shared_html_fixture() {
    let parsed = parse(include_str!("../../../../fixtures/html/block-titles.adoc"))
        .expect("block title fixture");
    let output = render(&parsed.ast, &RenderPolicy::default());
    assert_eq!(
        output.html,
        include_str!("../../../../fixtures/html/block-titles.fragment.html")
    );
    // The unprovided image uses its alt text while retaining the figure title.
    assert_eq!(output.diagnostics.len(), 1);
    assert_eq!(output.diagnostics[0].code.as_str(), "unresolved-resource");
}

#[test]
fn titled_wrappers_own_authored_attributes_and_body_classes_stay_on_the_body() {
    let parsed = parse(concat!(
        "[#paragraph.marked]\n[lead]\n.Paragraph\nbody\n\n",
        "[#callout.marked]\n.Callouts\n<1> body\n\n",
        "[#admonition.marked]\n.Notice\nNOTE: body\n",
    ))
    .expect("parse");
    let output = render(
        &parsed.ast,
        &role_policy(&["marked"], super::UnknownRole::Diagnostic),
    );
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(
        output.html,
        concat!(
            "<div id=\"paragraph\" class=\"titled-block role-marked\">\n",
            "<div class=\"title\">Paragraph</div>\n<p class=\"lead\">body</p>\n</div>\n",
            "<div id=\"callout\" class=\"titled-block role-marked\">\n",
            "<div class=\"title\">Callouts</div>\n<ol class=\"callout-list\">\n",
            "<li><span class=\"callout-number\">1</span> body</li>\n</ol>\n</div>\n",
            "<div id=\"admonition\" class=\"admonition admonition-note role-marked\">",
            "<div class=\"title\">Notice</div>\n<p>body</p>\n</div>\n",
        )
    );
    let rejected = render(
        &parsed.ast,
        &role_policy(&[], super::UnknownRole::Diagnostic),
    );
    assert_eq!(rejected.diagnostics.len(), 3);
    assert!(
        rejected
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code.as_str() == "role-not-allowed")
    );
    assert!(!rejected.html.contains("role-marked"));
}

#[test]
fn titled_list_continuations_and_asciidoc_cells_render_inside_their_containers() {
    let parsed = parse(concat!(
        "* parent\n+\n[#nested]\n.Nested *list*\n. child\n\n",
        "[cols=\"a\"]\n|===\n|\n.Cell *title*\ncell body\n|===\n",
    ))
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(
        output.html.contains(concat!(
            "<li>parent\n<div id=\"nested\" class=\"titled-block\">\n",
            "<div class=\"title\">Nested <strong>list</strong></div>\n",
            "<ol>\n<li>child</li>\n</ol>\n</div>\n</li>",
        )),
        "{}",
        output.html
    );
    assert!(output.html.contains(concat!(
        "<td class=\"table-align-left table-valign-top\"><div class=\"titled-block\">\n",
        "<div class=\"title\">Cell <strong>title</strong></div>\n<p>cell body</p>\n</div>\n</td>",
    )), "{}", output.html);
}

#[test]
fn titles_consume_resolved_math_and_citations_in_the_body_context() {
    use crate::rendered_content::{
        ResolvedMath, ResolvedRichCitation, RichInline, ValidatedMath, ValidatedRichText,
    };
    for body in [
        "body\n",
        "* body\n",
        "[source,rust]\n----\nfn main() {}\n----\n",
    ] {
        let analysis = analyze(&format!(".Title latexmath:[x] cite:[paper]\n{body}"));
        let formula = crate::projection::formulas(&analysis).remove(0);
        let citation = analysis.citations().remove(0);
        let inputs = RenderInputs::default()
            .with_math(vec![ResolvedMath::new(
                formula.source_range,
                ValidatedMath::validate("body", "m0", r#"<svg xmlns="http://www.w3.org/2000/svg" aria-hidden="true"><text>x</text></svg>"#).unwrap(),
            )])
            .with_rich_citations(vec![ResolvedRichCitation::new(
                citation.range,
                ValidatedRichText::validate(vec![RichInline::Emphasis { children: vec![RichInline::Text { text: "Paper".into() }] }]).unwrap(),
            )]);
        let output =
            super::render_with_inputs(analysis.document(), &RenderPolicy::default(), &inputs);
        assert!(
            output.diagnostics.is_empty(),
            "{body}: {:?}",
            output.diagnostics
        );
        assert_eq!(output.html.matches("<svg ").count(), 1, "{}", output.html);
        assert_eq!(
            output.html.matches("<em>Paper</em>").count(),
            1,
            "{}",
            output.html
        );
    }
}

#[test]
fn titled_math_keeps_its_owner_with_resolved_and_rejected_body_math() {
    use crate::rendered_content::{ResolvedMath, ValidatedMath};
    let analysis = analyze("[#equation.marked]\n.Equation\n[latexmath]\n++++\nx=1\n++++\n");
    let formula = crate::projection::formulas(&analysis).remove(0);
    let inputs = RenderInputs::default().with_math(vec![ResolvedMath::new(
        formula.source_range,
        ValidatedMath::validate(
            "body",
            "m0",
            r#"<svg xmlns="http://www.w3.org/2000/svg" aria-hidden="true"><text>x=1</text></svg>"#,
        )
        .unwrap(),
    )]);
    let mut policy = role_policy(&["marked"], super::UnknownRole::Diagnostic);
    let output = super::render_with_inputs(analysis.document(), &policy, &inputs);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(
        output.html.starts_with(concat!(
            "<div id=\"equation\" class=\"titled-block role-marked\">\n",
            "<div class=\"title\">Equation</div>\n<div class=\"math-latex\"",
        )),
        "{}",
        output.html
    );
    assert_eq!(output.html.matches("<svg ").count(), 1);
    assert_eq!(output.html.matches("role-marked").count(), 1);

    policy.math_languages.allowed.clear();
    let output = super::render(analysis.document(), &policy);
    assert_eq!(output.diagnostics.len(), 1);
    assert_eq!(
        output.diagnostics[0].code.as_str(),
        "math-language-not-allowed"
    );
    assert_eq!(
        output.html,
        concat!(
            "<div id=\"equation\" class=\"titled-block role-marked\">\n",
            "<div class=\"title\">Equation</div>\n<pre>x=1\n</pre>\n</div>\n",
        )
    );
}

#[test]
fn verse_child_titles_and_attributes_keep_the_stanza_line_breaks() {
    let parsed = parse(concat!(
        "[verse]\n____\n",
        ".Child *title* footnote:child[Stanza note.]\n[#stanza.marked]\n",
        "First *literal* line.\nSecond line.\n\n",
        "[#untitled.marked]\nThird line.\nFourth line.\n",
        "____\n",
    ))
    .expect("verse with titled stanza");
    let output = render(
        &parsed.ast,
        &role_policy(&["marked"], super::UnknownRole::Diagnostic),
    );
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert!(
        output.html.contains(concat!(
            "<div id=\"stanza\" class=\"titled-block role-marked\">\n",
            "<div class=\"title\">Child <strong>title</strong> ",
        )),
        "{}",
        output.html
    );
    assert!(
        output
            .html
            .contains("<pre>First *literal* line.\nSecond line.</pre>\n</div>"),
        "{}",
        output.html
    );
    assert!(
        output
            .html
            .contains("<pre id=\"untitled\" class=\"role-marked\">Third line.\nFourth line.</pre>"),
        "{}",
        output.html
    );
    assert_eq!(
        output.html.matches("Child <strong>title</strong>").count(),
        1
    );
    assert_eq!(output.html.matches("id=\"_footnoteref_1_1\"").count(), 1);
    assert_eq!(output.html.matches("href=\"#_footnoteref_1_1\"").count(), 1);
    assert_eq!(output.html.matches("role-marked").count(), 2);
}

#[test]
fn compound_verse_keeps_ordinary_paragraph_inlines_and_footnote_targets() {
    for title in ["", ".Stanza *title* footnote:[Title note.]\n"] {
        let parsed = parse(&format!(
            "[verse]\n____\n{title}Line *bold* footnote:[Body note.]\n\n* item\n____\n"
        ))
        .expect("compound verse");
        let output = render(&parsed.ast, &RenderPolicy::default());
        assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
        assert!(
            output.html.contains("<p>Line <strong>bold</strong> "),
            "{}",
            output.html
        );
        assert!(
            output.html.contains("<ul>\n<li>item</li>\n</ul>"),
            "{}",
            output.html
        );
        let notes = if title.is_empty() { 1 } else { 2 };
        for number in 1..=notes {
            assert_eq!(
                output
                    .html
                    .matches(&format!("id=\"_footnoteref_{number}_1\""))
                    .count(),
                1,
                "{}",
                output.html
            );
            assert_eq!(
                output
                    .html
                    .matches(&format!("href=\"#_footnoteref_{number}_1\""))
                    .count(),
                1,
                "{}",
                output.html
            );
        }
        if !title.is_empty() {
            assert_eq!(
                output.html.matches("Stanza <strong>title</strong>").count(),
                1
            );
        }
    }
}

#[test]
fn comments_do_not_change_verse_stanza_rendering() {
    for title in ["", ".Visible *title*\n"] {
        let source = |comment: &str| {
            format!(
                "[verse]\n____\n{title}First *literal* line.\nSecond line.\n\n{comment}Third _literal_ line.\nFourth line.\n____\n"
            )
        };
        let without_comment = parse(&source("")).expect("verse");
        let with_comment = parse(&source(".PRIVATE title\n////\nPRIVATE body\n////\n\n"))
            .expect("verse with comment");
        let expected = render(&without_comment.ast, &RenderPolicy::default());
        let actual = render(&with_comment.ast, &RenderPolicy::default());
        assert!(actual.diagnostics.is_empty(), "{:?}", actual.diagnostics);
        assert_eq!(actual.html, expected.html);
        assert!(
            actual.html.contains("First *literal* line.\nSecond line."),
            "{}",
            actual.html
        );
        assert!(!actual.html.contains("PRIVATE"));
    }
}

#[test]
fn compound_verse_consumes_body_math_and_citation_resolutions() {
    use crate::rendered_content::{
        ResolvedMath, ResolvedRichCitation, RichInline, ValidatedMath, ValidatedRichText,
    };
    let analysis = analyze("[verse]\n____\nLine latexmath:[x] cite:[paper].\n\n* item\n____\n");
    let formula = crate::projection::formulas(&analysis).remove(0);
    let citation = analysis.citations().remove(0);
    let inputs = RenderInputs::default()
        .with_math(vec![ResolvedMath::new(
            formula.source_range,
            ValidatedMath::validate("body", "m0", r#"<svg xmlns="http://www.w3.org/2000/svg" aria-hidden="true"><text>x</text></svg>"#).unwrap(),
        )])
        .with_rich_citations(vec![ResolvedRichCitation::new(
            citation.range,
            ValidatedRichText::validate(vec![RichInline::Text { text: "Resolved citation".into() }]).unwrap(),
        )]);
    let output = super::render_with_inputs(analysis.document(), &RenderPolicy::default(), &inputs);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(output.html.matches("<svg ").count(), 1, "{}", output.html);
    assert_eq!(
        output.html.matches("Resolved citation").count(),
        1,
        "{}",
        output.html
    );
}

#[test]
fn untitled_compound_containers_keep_ids_and_roles_without_implying_a_quote() {
    let parsed = parse(concat!(
        "[#container.marked]\n____\nBody.\n____\n\n",
        "<<container>>\n\n",
        "[.marked]\n____\nRole only.\n____\n\n",
        "____\nTransparent.\n____\n",
    ))
    .expect("untitled containers");
    let output = render(
        &parsed.ast,
        &role_policy(&["marked"], super::UnknownRole::Diagnostic),
    );
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(
        output.html,
        concat!(
            "<div id=\"container\" class=\"role-marked\">\n<p>Body.</p>\n</div>\n",
            "<p><a href=\"#container\">container</a></p>\n",
            "<div class=\"role-marked\">\n<p>Role only.</p>\n</div>\n",
            "<p>Transparent.</p>\n",
        )
    );
    let rejected = render(
        &parsed.ast,
        &role_policy(&[], super::UnknownRole::Diagnostic),
    );
    assert_eq!(rejected.diagnostics.len(), 2);
    assert!(
        rejected
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code.as_str() == "role-not-allowed")
    );
    assert!(
        rejected
            .html
            .starts_with("<div id=\"container\">\n<p>Body.</p>\n</div>")
    );
    assert!(
        rejected
            .html
            .ends_with("<p>Role only.</p>\n<p>Transparent.</p>\n")
    );
}

/// `%collapsible` turns an example block into a disclosure whose summary is
/// the title, or the language's default word; `%open` starts it expanded.
#[test]
fn collapsible_example_blocks_render_as_details() {
    let parsed = parse(concat!(
        ".クリックして詳細を表示\n[%collapsible]\n====\n隠れた本文\n====\n\n",
        "[%collapsible%open]\n====\n開いた本文\n====\n\n",
        "[NOTE%collapsible]\n====\n注意は折りたたまない\n====\n",
    ))
    .expect("parse");
    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        concat!(
            "<details>\n<summary>クリックして詳細を表示</summary>\n<p>隠れた本文</p>\n</details>\n",
            "<details open>\n<summary>Details</summary>\n<p>開いた本文</p>\n</details>\n",
            "<div class=\"admonition admonition-note\"><div class=\"title\">NOTE</div>\n<p>注意は折りたたまない</p>\n</div>\n",
        )
    );
}

/// A role reaches HTML only as `role-<name>` and only when the host lists it;
/// the policy applies to every block element, and the `lead` paragraph role
/// keeps its fixed class.
#[test]
fn block_roles_render_only_through_the_role_policy() {
    let source = concat!(
        "[.definition.theorem]\n.定義\n--\n本文\n--\n\n",
        "[role=\"lemma proof\"]\n段落\n\n",
        "[.lead]\nリード\n\n",
        "[.definition]\n* 項目\n",
    );
    let parsed = parse(source).expect("parse");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    assert!(!html.contains("role-"), "{html}");
    assert!(html.contains("<p class=\"lead\">リード</p>"), "{html}");

    let output = render(
        &parsed.ast,
        &role_policy(&["definition", "proof"], super::UnknownRole::Silent),
    );
    assert_eq!(
        output.html,
        concat!(
            "<div class=\"open role-definition\">\n<div class=\"title\">定義</div>\n<p>本文</p>\n</div>\n",
            "<p class=\"role-proof\">段落</p>\n",
            "<p class=\"lead\">リード</p>\n",
            "<ul class=\"role-definition\">\n<li>項目</li>\n</ul>\n",
        )
    );
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);

    let output = render(
        &parsed.ast,
        &role_policy(&["definition"], super::UnknownRole::Diagnostic),
    );
    let codes = output
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        codes,
        [
            "role-not-allowed",
            "role-not-allowed",
            "role-not-allowed",
            "role-not-allowed"
        ],
        "{:?}",
        output.diagnostics
    );
}

/// A role that is not a class token never becomes a class, even when a host
/// lists it, so the `class` attribute cannot carry whitespace or markup.
#[test]
fn roles_that_are_not_class_tokens_are_dropped() {
    let parsed = parse("[role=\"x y\"]\n段落\n\n[.ok]\n次\n").expect("parse");
    let output = render(
        &parsed.ast,
        &role_policy(&["x y", "ok"], super::UnknownRole::Diagnostic),
    );
    assert_eq!(output.html, "<p>段落</p>\n<p class=\"role-ok\">次</p>\n");
}

/// A titled image block is a figure with a numbered caption; tables and
/// examples number their titles the same way; the caption word comes from the
/// `*-caption` attribute at the block, and unsetting it leaves only the title.
#[test]
fn titled_figures_tables_and_examples_carry_numbered_captions() {
    let parsed = parse(concat!(
        ":figure-caption: 図\n\n",
        "[[fig-a]]\n.図のタイトル\nimage::https://example.org/a.png[代替]\n\n",
        "image::https://example.org/b.png[無題]\n\n",
        ".表の題\n|===\n|a\n|===\n\n",
        ".例題\n====\n本文\n====\n\n",
        ":figure-caption!:\n\n.番号なし\nimage::https://example.org/c.png[alt]\n",
    ))
    .expect("parse");
    let output = render_with_inputs(
        &parsed.ast,
        &RenderPolicy::default(),
        &echo_resource_inputs(&parsed.ast),
    );
    assert_eq!(
        output.html,
        concat!(
            "<figure id=\"fig-a\" class=\"image-block\">\n<img src=\"https://example.org/a.png\" alt=\"代替\">\n<figcaption>図 1. 図のタイトル</figcaption>\n</figure>\n",
            "<figure class=\"image-block\">\n<img src=\"https://example.org/b.png\" alt=\"無題\">\n</figure>\n",
            "<table class=\"table-frame-all table-grid-all table-stripes-none\">\n<caption>Table 1. 表の題</caption>\n<tbody>\n<tr>\n<td class=\"table-align-left table-valign-top\">a</td>\n</tr>\n</tbody>\n</table>\n",
            "<div class=\"example\">\n<div class=\"title\">Example 1. 例題</div>\n<p>本文</p>\n</div>\n",
            "<figure class=\"image-block\">\n<img src=\"https://example.org/c.png\" alt=\"alt\">\n<figcaption>番号なし</figcaption>\n</figure>\n",
        )
    );
}

/// An empty-label reference to a block shows, in order, the anchor's own
/// text, the numbered caption, the block title, or the identifier; never the
/// block's source.
#[test]
fn references_to_blocks_show_caption_title_or_id() {
    let parsed = parse(concat!(
        "[[fig-a]]\n.図\nimage::https://example.org/a.png[代替]\n\n",
        "[[named,表示]]\n.題\n====\n本文\n====\n\n",
        "[[titled]]\n.題だけ\n--\n本文\n--\n\n",
        "[[plain]]\n段落\n\n",
        "<<fig-a>> <<named>> <<titled>> <<plain>>\n",
    ))
    .expect("parse");
    let html = render(&parsed.ast, &RenderPolicy::default()).html;
    assert!(
        html.contains(
            "<a href=\"#fig-a\">Figure 1</a> <a href=\"#named\">表示</a> <a href=\"#titled\">題だけ</a> <a href=\"#plain\">plain</a>"
        ),
        "{html}"
    );
}

/// `{counter:name}` takes the next value at its own position and shows it;
/// `{counter2:name}` counts without showing; a seed starts a letter or number
/// sequence; a plain `{name}` afterwards reads the current count.
#[test]
fn counter_references_count_in_reading_order() {
    let parsed = parse(concat!(
        ":theorem-num: 0\n\n",
        ".定理 {counter:theorem-num} (一意性)\n--\n本文\n--\n\n",
        ".定理 {counter:theorem-num} (公式)\n--\n本文\n--\n\n",
        "今は {theorem-num} 個。{counter2:hidden}{counter2:hidden}hidden={hidden} ",
        "字 {counter:letter:a}{counter:letter} 数 {counter:n:5} {counter:n} 未定義 {nope}\n",
    ))
    .expect("parse");
    let output = render(&parsed.ast, &RenderPolicy::default());
    assert_eq!(
        output.html,
        concat!(
            "<div class=\"open\">\n<div class=\"title\">定理 1 (一意性)</div>\n<p>本文</p>\n</div>\n",
            "<div class=\"open\">\n<div class=\"title\">定理 2 (公式)</div>\n<p>本文</p>\n</div>\n",
            "<p>今は 2 個。hidden=2 字 ab 数 5 6 未定義 {nope}</p>\n",
        )
    );
    let undefined = parsed
        .syntax
        .issues()
        .iter()
        .filter(|issue| issue.class == crate::syntax::SyntaxIssueClass::UnclosedInline)
        .count();
    assert_eq!(undefined, 0);
}

/// A second leading dot makes a block title that starts with a dot; a literal
/// block delimiter is not a title.
#[test]
fn double_dot_block_titles_keep_their_leading_dot() {
    let parsed = parse(concat!(
        "..github/workflows/a.yml\n[source,yaml]\n----\na: 1\n----\n\n",
        "....\nliteral\n....\n",
    ))
    .expect("parse");
    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        concat!(
            "<figure class=\"source-block\">\n<figcaption>.github/workflows/a.yml</figcaption>\n",
            "<pre data-language=\"yaml\"><code class=\"language-yaml\">a: 1\n</code></pre>\n</figure>\n",
            "<pre>literal\n</pre>\n",
        )
    );
}

/// Source and listing blocks carry a numbered caption only when the document
/// sets `listing-caption`; the label then serves cross references too. A
/// titled listing or literal block is a figure, so its title is not lost.
#[test]
fn listing_captions_follow_the_listing_caption_attribute() {
    let unnumbered = parse(".src/a.rs\n[source,rust]\n----\nfn a() {}\n----\n").expect("parse");
    assert_eq!(
        render(&unnumbered.ast, &RenderPolicy::default()).html,
        "<figure class=\"source-block\">\n<figcaption>src/a.rs</figcaption>\n<pre data-language=\"rust\"><code class=\"language-rust\">fn a() {}\n</code></pre>\n</figure>\n"
    );
    let numbered = parse(concat!(
        ":listing-caption: コード\n\n",
        "[[lst]]\n.src/lib.rs\n[source,rust]\n----\nfn f() {}\n----\n\n",
        ".出力\n----\nok\n----\n\n",
        ".リテラル\n....\nraw\n....\n\n",
        "<<lst>>\n",
    ))
    .expect("parse");
    assert_eq!(
        render(&numbered.ast, &RenderPolicy::default()).html,
        concat!(
            "<figure id=\"lst\" class=\"source-block\">\n<figcaption>コード 1. src/lib.rs</figcaption>\n<pre data-language=\"rust\"><code class=\"language-rust\">fn f() {}\n</code></pre>\n</figure>\n",
            "<figure class=\"listing-block\">\n<figcaption>コード 2. 出力</figcaption>\n<pre>ok\n</pre>\n</figure>\n",
            "<figure class=\"literal-block\">\n<figcaption>リテラル</figcaption>\n<pre>raw\n</pre>\n</figure>\n",
            "<p><a href=\"#lst\">コード 1</a></p>\n",
        )
    );
}

/// A source block is a listing block whose merged metadata says `source`: the
/// title, anchor, and attribute lines may come in any order, the first
/// attribute may carry `#id.role%option` shorthand, `[,lang]` is the short
/// form, and callouts survive. The same holds for a block attached to a list
/// item.
#[test]
fn source_blocks_are_recognized_from_merged_metadata() {
    let parsed = parse(concat!(
        ".src/c.rs\n[source,rust]\n[[id-c]]\n----\nfn c() {} // <1>\n----\n<1> note\n\n",
        ".src/e.rs\n[source#id-e%linenums,rust]\n----\nfn e() {}\n----\n\n",
        "[,toml]\n----\na = 1\n----\n\n",
        "* item\n+\n.attached\n[[id-attached,Attached source]]\n[source,python]\n----\nprint(1)\n----\n",
        "* second\n+\n[source#id-second,ruby]\n.second\n----\nputs 2\n----\n\n",
        "<<id-c>> <<id-e>> <<id-attached>> <<id-second>>\n",
    ))
    .expect("parse");
    assert_eq!(
        render(&parsed.ast, &RenderPolicy::default()).html,
        concat!(
            "<figure id=\"id-c\" class=\"source-block\">\n<figcaption>src/c.rs</figcaption>\n<pre data-language=\"rust\"><code class=\"language-rust\">fn c() {} // &lt;1&gt;\n</code></pre>\n</figure>\n",
            "<ol class=\"callout-list\">\n<li><span class=\"callout-number\">1</span> note</li>\n</ol>\n",
            "<figure id=\"id-e\" class=\"source-block\">\n<figcaption>src/e.rs</figcaption>\n<pre data-language=\"rust\" data-line-numbers=\"true\" data-line-start=\"1\"><code class=\"language-rust\">fn e() {}\n</code></pre>\n</figure>\n",
            "<pre><code class=\"language-toml\">a = 1\n</code></pre>\n",
            "<ul>\n<li>item\n<figure id=\"id-attached\" class=\"source-block\">\n<figcaption>attached</figcaption>\n<pre data-language=\"python\"><code class=\"language-python\">print(1)\n</code></pre>\n</figure>\n</li>\n",
            "<li>second\n<figure id=\"id-second\" class=\"source-block\">\n<figcaption>second</figcaption>\n<pre data-language=\"ruby\"><code class=\"language-ruby\">puts 2\n</code></pre>\n</figure>\n</li>\n</ul>\n",
            "<p><a href=\"#id-c\">src/c.rs</a> <a href=\"#id-e\">src/e.rs</a> <a href=\"#id-attached\">Attached source</a> <a href=\"#id-second\">second</a></p>\n",
        )
    );
}

#[test]
fn validated_math_and_finite_citations_share_safe_rendering_and_usage_checks() {
    use crate::rendered_content::{
        ResolvedMath, ResolvedRichCitation, RichInline, ValidatedMath, ValidatedRichText,
    };
    let analysis = analyze("latexmath:[x < y & \"quoted\"] cite:[paper].\n");
    let formula = crate::projection::formulas(&analysis).remove(0);
    let citation = analysis.citations().remove(0);
    let math = ValidatedMath::validate(
        "body",
        "m0",
        r#"<svg xmlns="http://www.w3.org/2000/svg" aria-hidden="true"><text>x &lt; y</text></svg>"#,
    )
    .unwrap();
    let rich = ValidatedRichText::validate(vec![RichInline::Emphasis {
        children: vec![RichInline::Text {
            text: "<Paper>".into(),
        }],
    }])
    .unwrap();
    let inputs = RenderInputs::default()
        .with_math(vec![ResolvedMath::new(formula.source_range, math.clone())])
        .with_rich_citations(vec![ResolvedRichCitation::new(
            citation.range,
            rich.clone(),
        )]);
    let output = super::render_with_inputs(analysis.document(), &RenderPolicy::default(), &inputs);
    assert!(output.html.contains("<svg xmlns="));
    assert!(
        output
            .html
            .contains("role=\"math\" aria-label=\"x &lt; y &amp; &#34;quoted&#34;\""),
        "{}",
        output.html
    );
    assert!(
        output
            .html
            .contains("class=\"math-source\" hidden>x &lt; y &amp; &#34;quoted&#34;</code>")
    );
    assert!(output.html.contains("<em>&lt;Paper&gt;</em>"));
    assert!(output.diagnostics.is_empty());
    let raw = super::render(analysis.document(), &RenderPolicy::default());
    assert!(!raw.html.contains("<svg"));
    assert!(raw.html.contains("x &lt; y"));
    let duplicate = RenderInputs::default()
        .with_math(vec![
            ResolvedMath::new(formula.source_range, math.clone()),
            ResolvedMath::new(formula.source_range, math),
        ])
        .with_rich_citations(vec![ResolvedRichCitation::new(formula.source_range, rich)]);
    let output =
        super::render_with_inputs(analysis.document(), &RenderPolicy::default(), &duplicate);
    assert!(
        output
            .diagnostics
            .iter()
            .any(|d| d.message.contains("math") && d.message.contains("same source range"))
    );
    assert!(
        output
            .diagnostics
            .iter()
            .any(|d| d.message.contains("rich citation") && d.message.contains("does not match"))
    );
}

#[test]
fn slide_bibliography_anchors_are_separate_while_regular_html_keeps_keys() {
    use crate::generated_bibliography::BibliographyNamespace;
    let analysis = analyze("cite:[paper].\n");
    for (namespace, anchor) in [
        (BibliographyNamespace::Document, "paper"),
        (BibliographyNamespace::SlidesBody, "slides-body-bib-paper"),
        (BibliographyNamespace::SlidesNotes, "slides-notes-bib-paper"),
    ] {
        let bibliography = GeneratedBibliography::new(
            "References",
            vec![GeneratedBibliographyEntry::new("paper", "Title")],
        )
        .with_namespace(namespace);
        let output = super::render_with_inputs(
            analysis.document(),
            &RenderPolicy::default(),
            &RenderInputs::default().with_generated_bibliography(bibliography),
        );
        assert!(output.html.contains(&format!("href=\"#{anchor}\"")));
        assert!(output.html.contains(&format!("id=\"{anchor}\"")));
        assert!(output.diagnostics.is_empty());
    }
}

#[test]
fn embedded_images_cannot_change_authored_links_or_bypass_resource_checks() {
    let url = "https://example.org/example.png";
    let source = format!("image::{url}[Alt]\n\nlink:{url}[Original]");
    let parsed = parse(&source).unwrap();
    let render_image = |target: &str| {
        let inputs = echo_resource_inputs(&parsed.ast)
            .with_embedded_images([(url.to_owned(), target.to_owned())].into());
        render_with_inputs(&parsed.ast, &RenderPolicy::default(), &inputs)
    };
    let output = render_image("data:image/png;base64,QUJD");
    assert!(output.html.contains("src=\"data:image/png;base64,QUJD\""));
    assert!(
        output
            .html
            .contains("href=\"https://example.org/example.png\"")
    );
    for invalid in [
        "data:image/gif;base64,QUJD",
        "data:text/html;base64,QUJD",
        "data:image/png;base64,\"<>=",
        "javascript:alert(1)",
    ] {
        let rejected = render_image(invalid);
        assert!(!rejected.html.contains("<img"));
        assert!(!rejected.diagnostics.is_empty());
    }
    let denied = parse("image::relative.png[Alt]").unwrap();
    let inputs = echo_resource_inputs(&denied.ast).with_embedded_images(
        [(
            "relative.png".to_owned(),
            "data:image/png;base64,QUJD".to_owned(),
        )]
        .into(),
    );
    assert!(
        !render_with_inputs(&denied.ast, &RenderPolicy::default(), &inputs)
            .html
            .contains("<img")
    );
}

#[test]
fn combined_reports_follow_the_local_reference_rule_and_keep_render_only_checks() {
    let source = concat!(
        "<<missing>> xref:#[bad] xref:guide.adoc#absent[other] ",
        "footnote:[<<inside>>] link:javascript:alert(1)[unsafe]\n"
    );
    for enabled in [true, false] {
        let mut options = crate::AnalysisOptions::default();
        for rule in [
            crate::lint::UNRESOLVED_CROSS_REFERENCE,
            crate::lint::INVALID_CROSS_REFERENCE,
        ] {
            options.diagnostics.lint.set_rule(
                rule,
                crate::lint::RuleSettings {
                    enabled,
                    severity: Severity::Error,
                },
            );
        }
        let analysis = crate::Engine::new(options).analyze(source).unwrap();
        let rendered = super::render(analysis.document(), &RenderPolicy::default());
        let mut skipped = Vec::new();
        let mut retained = Vec::new();
        for diagnostic in &rendered.diagnostics {
            let range = diagnostic.range;
            let target = &source[range.start().to_usize()..range.end().to_usize()];
            if super::checked_during_analysis(&analysis, diagnostic) {
                skipped.push(target);
            } else {
                retained.push((diagnostic.code.as_str(), target));
            }
        }
        assert_eq!(skipped, ["missing", "#"]);
        assert_eq!(
            retained,
            [
                ("unresolved-cross-reference", "guide.adoc#absent"),
                ("unresolved-cross-reference", "inside"),
                ("invalid-url-scheme", "javascript:alert(1)"),
            ]
        );
        assert_eq!(
            analysis
                .diagnostics()
                .iter()
                .filter(|item| item.severity == Severity::Error)
                .count(),
            if enabled { 2 } else { 0 }
        );
    }
}
