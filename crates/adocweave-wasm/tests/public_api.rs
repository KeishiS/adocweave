use std::collections::BTreeMap;

use adocweave_wasm::{
    ActiveUrlOptions, AnalyzeRequest, AuthoredUrlOptions, CitationOutcome, CitationSegment,
    ExternalLinkOptions, GeneratedBibliography, GeneratedBibliographyEntry, HtmlSettings,
    LintSettings, Policy, Product, ReferenceNotice, ReferenceOutcome, ResolvedCitation,
    ResolvedReference, ResolvedResource, ResourceCapabilities, ResourceInput, ResourceOutcome,
    RuleSettings, SectionHeadingLevel, Settings, SourceInput, SourceLanguageOptions, Stylesheet,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

fn round_trip<T>(value: &T) -> serde_json::Value
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_value(value).expect("serialize public value");
    let decoded: T = serde_json::from_value(json.clone())
        .unwrap_or_else(|error| panic!("serialized public value did not deserialize: {error}"));
    assert_eq!(&decoded, value);
    json
}

#[test]
fn public_request_types_are_constructible_with_struct_literals() {
    let source_languages = SourceLanguageOptions {
        allowed: Some(vec!["rust".to_owned()]),
        unknown: None,
    };
    let resource_capabilities = ResourceCapabilities {
        images: Some(true),
        media: Some(false),
    };
    let settings = Settings {
        syntax_mode: None,
        html: Some(HtmlSettings {
            document_mode: None,
            roles: Some(vec!["note".to_owned()]),
            bibliography_labels: Some(true),
            render_ui_macros: Some(true),
            preserve_cjk_macro_space: Some(false),
        }),
        lint: Some(LintSettings {
            rules: Some(BTreeMap::from([(
                "macro-boundary".to_owned(),
                RuleSettings {
                    enabled: Some(true),
                    severity: None,
                },
            )])),
            max_line_length: None,
            max_consecutive_blank_lines: None,
        }),
    };
    let policy = Policy {
        safe_mode: None,
        allowed_schemes: Some(vec!["https".to_owned()]),
        includes: None,
        protected_attributes: Some(BTreeMap::new()),
        authored_urls: Some(AuthoredUrlOptions {
            allowed_schemes: Some(vec!["https".to_owned()]),
            allow_relative: Some(false),
        }),
        max_diagnostics: Some(10),
        render_document_title: Some(false),
        section_heading_level: Some(SectionHeadingLevel::H2),
        active_urls: Some(ActiveUrlOptions {
            allowed_schemes: Some(vec!["https".to_owned()]),
            allow_authored_relative: Some(true),
            allow_resolved_relative: Some(true),
            allow_resolved_root_relative: Some(false),
            allow_data_uris: Some(false),
        }),
        external_links: Some(ExternalLinkOptions {
            open_in_new_context: Some(true),
            noreferrer: Some(true),
        }),
        source_languages: Some(source_languages),
        unknown_role: None,
        math_languages: None,
        unresolved_references: None,
        resource_capabilities: Some(resource_capabilities),
        stylesheets: Some(vec![Stylesheet::Inline {
            css: "p { color: black; }".to_owned(),
        }]),
    };
    let products = vec![
        Product::Syntax,
        Product::Html,
        Product::HeaderAttributes,
        Product::FinalAttributes,
        Product::Diagnostics,
    ];

    let references = vec![ResolvedReference {
        source_start: 0,
        source_end: 0,
        outcome: ReferenceOutcome::Resolved {
            href: "chapter.adoc".to_owned(),
            display_text: Some("Chapter".to_owned()),
            notices: vec![ReferenceNotice::Fallback],
        },
    }];
    let assets = vec![ResolvedResource {
        source_start: 0,
        source_end: 0,
        outcome: ResourceOutcome::Resolved {
            href: "image.png".to_owned(),
            media_type: "image/png".to_owned(),
            byte_length: Some(42),
        },
    }];
    let citations = vec![ResolvedCitation {
        source_start: 0,
        source_end: 0,
        outcome: CitationOutcome::Resolved {
            segments: vec![CitationSegment {
                text: "Example".to_owned(),
                anchor: Some("example".to_owned()),
            }],
        },
    }];
    let bibliography = GeneratedBibliography {
        title: "References".to_owned(),
        entries: vec![GeneratedBibliographyEntry {
            citation_key: "example".to_owned(),
            text: "Example entry".to_owned(),
            label: Some("[1]".to_owned()),
            number: Some(1),
        }],
    };
    let resources = ResourceInput {
        documents: Some(BTreeMap::from([(
            "chapter.adoc".to_owned(),
            "Chapter".to_owned(),
        )])),
        base_uri: None,
        references: Some(references),
        assets: Some(assets),
        citations: Some(citations),
        bibliography: Some(bibliography),
    };
    let request = AnalyzeRequest {
        source: SourceInput {
            text: "Text".to_owned(),
            id: Some("main.adoc".to_owned()),
            attributes: Some(BTreeMap::new()),
        },
        products,
        settings: Some(settings),
        overrides: None,
        policy: Some(policy),
        resources: Some(resources),
    };

    let serialized = round_trip(&request);
    assert_eq!(
        serialized["products"],
        serde_json::json!([
            "syntax",
            "html",
            "headerAttributes",
            "finalAttributes",
            "diagnostics"
        ])
    );
    assert!(!contains_null(&serialized));
}

fn contains_null(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::Array(values) => values.iter().any(contains_null),
        serde_json::Value::Object(values) => values.values().any(contains_null),
        _ => false,
    }
}

#[test]
fn request_serialization_uses_omission_defaults_and_bibliography_null() {
    let products = vec![Product::Syntax, Product::Html, Product::Diagnostics];
    let resources = ResourceInput::default();
    let request = AnalyzeRequest {
        source: SourceInput {
            text: "Text".to_owned(),
            id: None,
            attributes: None,
        },
        products,
        settings: None,
        overrides: None,
        policy: None,
        resources: Some(resources),
    };
    let value = round_trip(&request);
    assert_eq!(
        value,
        serde_json::json!({
            "source": { "text": "Text" },
            "products": ["syntax", "html", "diagnostics"],
            "resources": { "bibliography": null }
        })
    );
}

#[test]
fn optional_fields_are_omitted_but_empty_collections_remain_arrays() {
    let reference = round_trip(&ReferenceOutcome::Resolved {
        href: "chapter.adoc".to_owned(),
        display_text: None,
        notices: Vec::new(),
    });
    assert!(reference.get("displayText").is_none());
    assert_eq!(reference["notices"], serde_json::json!([]));

    let resource = round_trip(&ResourceOutcome::Resolved {
        href: "image.png".to_owned(),
        media_type: "image/png".to_owned(),
        byte_length: None,
    });
    assert!(resource.get("byteLength").is_none());

    let segment = round_trip(&CitationSegment {
        text: "citation".to_owned(),
        anchor: None,
    });
    assert!(segment.get("anchor").is_none());
    let citation = round_trip(&CitationOutcome::Resolved {
        segments: Vec::new(),
    });
    assert_eq!(citation["segments"], serde_json::json!([]));

    let entry = round_trip(&GeneratedBibliographyEntry {
        citation_key: "key".to_owned(),
        text: "entry".to_owned(),
        label: None,
        number: None,
    });
    assert!(entry.get("label").is_none());
    assert!(entry.get("number").is_none());
    let bibliography = round_trip(&GeneratedBibliography {
        title: "References".to_owned(),
        entries: Vec::new(),
    });
    assert_eq!(bibliography["entries"], serde_json::json!([]));
}

#[test]
fn attribute_maps_preserve_the_difference_between_set_and_unset() {
    let attributes = BTreeMap::from([
        ("set".to_owned(), Some("value".to_owned())),
        ("unset".to_owned(), None),
    ]);
    let source = round_trip(&SourceInput {
        text: "Text".to_owned(),
        id: None,
        attributes: Some(attributes.clone()),
    });
    let policy = round_trip(&Policy {
        protected_attributes: Some(attributes),
        ..Policy::default()
    });
    let expected = serde_json::json!({ "set": "value", "unset": null });
    assert_eq!(source["attributes"], expected);
    assert_eq!(policy["protectedAttributes"], expected);
}
