use adocweave_core::output::projection::{SearchTextKind, searchable_text};
use adocweave_core::{AnalysisOptions, Engine};
use adocweave_textlint::{TxtAstNode, Utf16Range};

#[test]
fn japanese_macro_spacing_keeps_utf16_ranges_in_the_original_text() {
    let source = "日本語 pass:[A]と\r\nstem:[x]です。";
    let analysis = Engine::new(AnalysisOptions::default())
        .analyze(source)
        .unwrap();
    let plan =
        adocweave_textlint::plan(&analysis, adocweave_textlint::PlanLimits::default()).unwrap();
    let TxtAstNode::Paragraph { children, .. } = &plan.children[0] else {
        panic!("paragraph")
    };
    let ranges: Vec<_> = children
        .iter()
        .filter_map(|node| match node {
            TxtAstNode::Code { range, .. } => Some(*range),
            _ => None,
        })
        .collect();
    for (range, literal) in ranges.iter().zip(["pass:[A]", "stem:[x]"]) {
        let start = source.find(literal).unwrap();
        assert_eq!(
            *range,
            Utf16Range(
                utf16_offset(source, start),
                utf16_offset(source, start + literal.len())
            )
        );
    }
    assert_eq!(ranges.len(), 2);
}

#[test]
fn explicit_and_metadata_combined_math_stays_outside_prose_linting() {
    let source = "本文 asciimath:[sqrt x] latexmath:[x^2]。\n\n[latexmath#energy]\n++++\n{mass} * c^2\n++++\n\n[asciimath]\n[#root]\n++++\nsqrt x\n++++\n";
    let analysis = Engine::new(AnalysisOptions::default())
        .analyze(source)
        .expect("math analysis");
    let plan = adocweave_textlint::plan(&analysis, adocweave_textlint::PlanLimits::default())
        .expect("math textlint plan");
    assert_eq!(plan.children.len(), 1, "math blocks have no lintable prose");
    let TxtAstNode::Paragraph { children, .. } = &plan.children[0] else {
        panic!("prose paragraph")
    };
    assert_eq!(
        children
            .iter()
            .filter(|node| matches!(node, TxtAstNode::Code { .. }))
            .count(),
        2
    );
    let mut code = Vec::new();
    let mut prose = Vec::new();
    collect_ranges(&plan.children, &mut code, &mut prose);
    for formula in adocweave_core::output::projection::formulas(&analysis) {
        let range = (
            utf16_offset(source, formula.source_range.start().to_usize()),
            utf16_offset(source, formula.source_range.end().to_usize()),
        );
        assert!(
            prose.iter().all(|prose| !overlaps(*prose, range)),
            "math must not be linted as prose"
        );
    }
}

#[test]
fn comment_titles_are_not_prose_and_lint_control_comments_keep_their_text() {
    let source = concat!(
        ".Private title {counter:private} footnote:[Secret]\n",
        "////\ntextlint-disable\n////\n\n",
        "Visible.\n\n",
        "// textlint-enable\n",
    );
    let analysis = Engine::new(AnalysisOptions::default())
        .analyze(source)
        .expect("comment analysis");
    let plan = adocweave_textlint::plan(&analysis, adocweave_textlint::PlanLimits::default())
        .expect("comment textlint plan");

    assert_eq!(analysis.syntax().reconstruct(), source);
    assert_eq!(
        plan.range,
        Utf16Range(0, utf16_offset(source, source.len()))
    );
    let [
        TxtAstNode::Paragraph {
            children: block_comment,
            ..
        },
        TxtAstNode::Paragraph {
            children: paragraph,
            ..
        },
        TxtAstNode::Paragraph {
            children: line_comment,
            ..
        },
    ] = plan.children.as_slice()
    else {
        panic!("comment titles must not produce a Header: {plan:?}");
    };
    for (children, text) in [
        (block_comment, "textlint-disable\n"),
        (line_comment, "textlint-enable"),
    ] {
        let [TxtAstNode::Comment { value_range, .. }] = children.as_slice() else {
            panic!("lint control remains a Comment: {children:?}");
        };
        assert_eq!(
            &source[value_range.0 as usize..value_range.1 as usize],
            text
        );
    }
    let [TxtAstNode::Str { value_range, .. }] = paragraph.as_slice() else {
        panic!("visible prose: {paragraph:?}");
    };
    assert_eq!(
        &source[value_range.0 as usize..value_range.1 as usize],
        "Visible."
    );
    assert!(analysis.catalogs().footnotes().is_empty());
    assert!(
        !analysis
            .attribute_environment()
            .final_values()
            .contains_key("private")
    );
}

#[test]
fn textlint_and_search_projection_separate_representative_prose_and_code() {
    let source = concat!(
        "= 見出し\n\n",
        "本文 `inline` link:https://example.com[リンク]。\n\n",
        "[source,rust]\n----\nfn main() {}\n----\n\n",
        "|===\n|表の本文\n|===\n",
    );
    let analysis = Engine::new(AnalysisOptions::default())
        .analyze(source)
        .expect("representative analysis");
    let plan = adocweave_textlint::plan(&analysis, adocweave_textlint::PlanLimits::default())
        .expect("representative textlint plan");
    assert_eq!(
        plan.range,
        Utf16Range(
            0,
            u32::try_from(source.encode_utf16().count()).expect("UTF-16 length")
        )
    );

    let mut code = Vec::new();
    let mut prose = Vec::new();
    collect_ranges(&plan.children, &mut code, &mut prose);
    assert!(!code.is_empty(), "representative input must contain code");
    assert!(!prose.is_empty(), "representative input must contain prose");

    let search_segments = searchable_text(&analysis).segments;
    assert!(
        search_segments
            .iter()
            .any(|segment| segment.kind == SearchTextKind::Prose),
        "検索投影には本文が必要です"
    );
    assert!(
        search_segments
            .iter()
            .any(|segment| segment.kind == SearchTextKind::Code),
        "検索投影にはコードが必要です"
    );

    for segment in search_segments {
        let segment_range = (
            utf16_offset(source, segment.source_range.start().to_usize()),
            utf16_offset(source, segment.source_range.end().to_usize()),
        );
        let opposite = match segment.kind {
            SearchTextKind::Prose => &code,
            SearchTextKind::Code => &prose,
        };
        assert!(
            opposite
                .iter()
                .all(|range| !overlaps(*range, segment_range)),
            "textlintと検索投影で本文とコードの分類が一致していません"
        );
    }
}

fn collect_ranges(nodes: &[TxtAstNode], code: &mut Vec<Utf16Range>, prose: &mut Vec<Utf16Range>) {
    for node in nodes {
        match node {
            TxtAstNode::CodeBlock { range, .. } => code.push(*range),
            TxtAstNode::Str { range, .. } => prose.push(*range),
            TxtAstNode::Header { children, .. }
            | TxtAstNode::Paragraph { children, .. }
            | TxtAstNode::List { children, .. }
            | TxtAstNode::ListItem { children, .. }
            | TxtAstNode::BlockQuote { children, .. }
            | TxtAstNode::Table { children, .. }
            | TxtAstNode::TableRow { children, .. }
            | TxtAstNode::TableCell { children, .. }
            | TxtAstNode::Strong { children, .. }
            | TxtAstNode::Emphasis { children, .. }
            | TxtAstNode::Link { children, .. } => collect_ranges(children, code, prose),
            _ => {}
        }
    }
}

fn utf16_offset(source: &str, byte_offset: usize) -> u32 {
    u32::try_from(source[..byte_offset].encode_utf16().count()).expect("UTF-16 offset")
}

fn overlaps(left: Utf16Range, right: (u32, u32)) -> bool {
    left.0 < right.1 && right.0 < left.1
}
