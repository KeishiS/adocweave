//! The same public examples exercise the native renderer and the WebAssembly
//! request boundary. Output outside the selected assertions may evolve.

use std::collections::BTreeSet;

use adocweave_core::output::html::{RenderPolicy, render_with_inputs};
use adocweave_core::resolution::{RenderInputs, ResolvedResource};
use adocweave_core::{AnalysisInputs, AnalysisOptions, Engine, NeverCancel, SourceId};
use adocweave_wasm::analyze_request;
use serde::Deserialize;
use serde_json::{Value, json};
use tl::{HTMLTag, Node, Parser, VDom};

const MANIFEST: &str = include_str!("../../adocweave-core/conformance/cases.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Contract {
    features: Vec<String>,
    stable_contract: Checks,
    implementation_details: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Checks {
    projection_assertions: Vec<ProjectionAssertion>,
    html_contains: Vec<String>,
    diagnostic_codes: Vec<String>,
    render_diagnostic_codes: Vec<String>,
    round_trip: Option<RoundTrip>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectionAssertion {
    pointer: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoundTrip {
    target: String,
    backlink_class: String,
    references: usize,
}

#[test]
fn public_examples() {
    let manifest: Value = serde_json::from_str(MANIFEST).expect("conformance manifest");
    let mut names = BTreeSet::new();
    for entry in manifest["cases"].as_array().expect("conformance cases") {
        let Some(contract) = entry.get("publicContract") else {
            continue;
        };
        let name = entry["name"].as_str().expect("case name");
        assert!(names.insert(name), "duplicate public case: {name}");
        let contract: Contract = serde_json::from_value(contract.clone()).expect(name);
        assert!(!contract.features.is_empty(), "{name}: features");
        assert!(
            !contract.implementation_details.is_empty(),
            "{name}: implementation details"
        );
        check_case(name, entry, contract.stable_contract);
    }

    // Discover new examples automatically, but never silently drop an existing one.
    for required in [
        "public-document-structure",
        "public-source-block",
        "public-formulas",
        "public-blocks",
        "public-diagnostics",
        "public-unsupported-source-option",
        "public-footnotes",
        "public-bibliography",
        "public-figure",
    ] {
        assert!(names.contains(required), "missing public case: {required}");
    }
}

fn codes(diagnostics: &[adocweave_core::output::diagnostics::Diagnostic]) -> Vec<&str> {
    diagnostics.iter().map(|d| d.code.as_str()).collect()
}

fn check_case(name: &str, entry: &Value, checks: Checks) {
    assert_eq!(
        entry["analysisOptions"],
        json!({}),
        "{name}: analysis options"
    );
    assert_eq!(
        entry["renderPolicy"],
        json!({"documentMode":"fragment"}),
        "{name}: render policy"
    );
    let source = entry["source"].as_str().expect(name);
    let source_id = SourceId::new(entry["sourceId"].as_str().expect(name));
    let analysis = Engine::new(AnalysisOptions::default())
        .analyze_with(
            source,
            AnalysisInputs {
                source_id: Some(&source_id),
                ..Default::default()
            },
        )
        .expect(name);

    // Supply a deterministic host response for the example PNG, without I/O.
    let mut resources = Vec::new();
    let mut assets = Vec::new();
    for image in analysis.resources() {
        let range = image.range();
        let href = image.target();
        resources.push(ResolvedResource::resolved(
            range,
            href,
            "image/png".parse().unwrap(),
            None,
        ));
        assets.push(json!({
            "sourceStart": range.start().to_u32(),
            "sourceEnd": range.end().to_u32(),
            "outcome": {"status":"resolved", "href":href, "mediaType":"image/png"}
        }));
    }
    let output = render_with_inputs(
        analysis.document(),
        &RenderPolicy::default(),
        &RenderInputs::default().with_resources(resources),
    );
    let request = json!({
        "source": {"text":source, "id":entry["sourceId"]},
        "products": ["html", "document", "diagnostics"],
        "settings": {"html":entry["renderPolicy"]},
        "resources": {"assets":assets}
    });
    let response =
        analyze_request(serde_json::from_value(request).expect(name), &NeverCancel).expect(name);

    assert_eq!(
        codes(analysis.diagnostics()),
        checks.diagnostic_codes,
        "{name}: analysis diagnostics"
    );
    assert_eq!(
        codes(&output.diagnostics),
        checks.render_diagnostic_codes,
        "{name}: render diagnostics"
    );
    // The wire response merges both stages and sorts diagnostics by location.
    let mut expected = [checks.diagnostic_codes, checks.render_diagnostic_codes].concat();
    let mut wire_codes = response
        .diagnostics
        .expect(name)
        .into_iter()
        .map(|d| d.code)
        .collect::<Vec<_>>();
    expected.sort();
    wire_codes.sort();
    assert_eq!(wire_codes, expected, "{name}: WebAssembly diagnostics");

    let document = serde_json::to_value(response.document.flatten().expect(name)).unwrap();
    assert!(
        !checks.projection_assertions.is_empty(),
        "{name}: missing document checks"
    );
    for assertion in checks.projection_assertions {
        assert_eq!(
            document.pointer(&assertion.pointer),
            Some(&assertion.value),
            "{name}: document {}",
            assertion.pointer
        );
    }
    assert!(
        !checks.html_contains.is_empty(),
        "{name}: missing HTML checks"
    );
    for (origin, html) in [
        ("Rust", output.html),
        ("WebAssembly", response.html.expect(name)),
    ] {
        let context = format!("{name}: {origin}");
        let dom = tl::parse(&html, Default::default()).expect(&context);
        for fragment in &checks.html_contains {
            assert!(
                contains_fragment(&dom, fragment),
                "{context}: missing {fragment} in {html}"
            );
        }
        if let Some(links) = &checks.round_trip {
            check_links(&context, &dom, links);
        }
    }
}

// A fragment can end inside an element. Compare its selected attributes and
// the prefix of its child list, ignoring layout whitespace and generated IDs.
fn contains_fragment(dom: &VDom<'_>, fragment: &str) -> bool {
    let pattern = tl::parse(fragment, Default::default()).expect("HTML assertion");
    let [root] = pattern.children() else {
        panic!("expected one element: {fragment}")
    };
    let expected = root.get(pattern.parser()).unwrap();
    dom.nodes()
        .iter()
        .any(|actual| matches_node(actual, dom.parser(), expected, pattern.parser()))
}

fn content<'a>(node: &'a HTMLTag<'_>, parser: &'a Parser<'_>) -> Vec<&'a Node<'a>> {
    node.children()
        .top()
        .iter()
        .filter_map(|child| child.get(parser))
        .filter(|child| {
            !child
                .as_raw()
                .is_some_and(|s| s.as_utf8_str().trim().is_empty())
        })
        .collect()
}

fn matches_node(
    actual: &Node<'_>,
    parser: &Parser<'_>,
    expected: &Node<'_>,
    pattern: &Parser<'_>,
) -> bool {
    match (actual, expected) {
        (Node::Raw(a), Node::Raw(b)) => a.as_utf8_str().trim() == b.as_utf8_str().trim(),
        (Node::Tag(a), Node::Tag(b)) => {
            if a.name() != b.name() {
                return false;
            }
            for (key, value) in b.attributes().iter() {
                let Some(found) = a.attributes().get(key.as_ref()) else {
                    return false;
                };
                let found = found.map(|s| s.as_utf8_str());
                let matches = match key.as_ref() {
                    "class" => value
                        .unwrap()
                        .split_whitespace()
                        .all(|c| a.attributes().is_class_member(c)),
                    "id" if value.as_deref().is_some_and(|id| id.starts_with('_')) => {
                        found.is_some_and(|v| !v.is_empty())
                    }
                    _ => found == value,
                };
                if !matches {
                    return false;
                }
            }
            let children = content(a, parser);
            let expected = content(b, pattern);
            children.len() >= expected.len()
                && children
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| matches_node(a, parser, b, pattern))
        }
        _ => false,
    }
}

fn attribute<'a>(tag: &'a HTMLTag<'_>, key: &'a str) -> Option<&'a str> {
    tag.attributes().get(key)?.as_ref()?.try_as_utf8_str()
}

fn check_links(context: &str, dom: &VDom<'_>, links: &RoundTrip) {
    let select = |selector: &str| {
        dom.query_selector(selector)
            .expect(context)
            .map(|handle| handle.get(dom.parser()).unwrap().as_tag().unwrap())
            .collect::<Vec<_>>()
    };
    let targets = select(&links.target);
    assert_eq!(targets.len(), 1, "{context}: {}", links.target);
    let target_id = attribute(targets[0], "id").expect(context);
    assert!(!target_id.is_empty(), "{context}: missing target ID");

    let mut ids = BTreeSet::new();
    for tag in dom.nodes().iter().filter_map(Node::as_tag) {
        if let Some(id) = attribute(tag, "id") {
            assert!(
                !id.is_empty() && ids.insert(id),
                "{context}: invalid or duplicate ID {id:?}"
            );
        }
    }
    assert!(
        links.references > 1,
        "{context}: expected repeated references"
    );
    let mut references = BTreeSet::new();

    for anchor in select("a") {
        let Some(id) = attribute(anchor, "href").and_then(|url| url.strip_prefix('#')) else {
            continue;
        };
        if id == target_id {
            references.insert(attribute(anchor, "id").expect(context));
        }
    }
    // Both public examples have one list item. A return link belongs to
    // the item containing the note or bibliography entry.
    let entries = select("li");
    assert_eq!(entries.len(), 1, "{context}: list item");
    let backlinks = content(entries[0], dom.parser())
        .into_iter()
        .filter_map(Node::as_tag)
        .filter(|a| {
            a.name().as_bytes() == b"a" && a.attributes().is_class_member(&links.backlink_class)
        })
        .map(|a| {
            attribute(a, "href")
                .and_then(|url| url.strip_prefix('#'))
                .expect(context)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        references.len(),
        links.references,
        "{context}: forward links"
    );
    assert_eq!(
        backlinks.len(),
        links.references,
        "{context}: {}",
        links.backlink_class
    );
    assert_eq!(
        references,
        backlinks.into_iter().collect(),
        "{context}: return links"
    );
}

#[test]
fn html_assertions_ignore_generated_ids_spacing_and_attribute_order() {
    let html = "<p>\n<strong id=\"renamed\" class=\"label\"> Text </strong>\n</p>";
    let dom = tl::parse(html, Default::default()).unwrap();
    assert!(contains_fragment(
        &dom,
        "<p><strong class=\"label\" id=\"_generated\">Text"
    ));
    assert!(!contains_fragment(
        &dom,
        "<p><strong class=\"missing\">Text"
    ));
    assert!(!contains_fragment(&dom, "<p>Text</p>"));
}

#[test]
#[should_panic(expected = "public-document-structure: document /title/text")]
fn mismatched_expectation_identifies_case_and_pointer() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let entry = manifest["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "public-document-structure")
        .unwrap();
    let mut contract: Contract = serde_json::from_value(entry["publicContract"].clone()).unwrap();
    contract.stable_contract.projection_assertions[0].value = json!("Not the title");
    check_case("public-document-structure", entry, contract.stable_contract);
}
