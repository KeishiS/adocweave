use std::collections::BTreeMap;

use serde::Deserialize;

use crate::object_deserialize::serde_object;
use crate::{
    GeneratedBibliography, MathLanguage, Product, ResolvedCitation, ResolvedReference,
    ResolvedResource, SafeMode, SectionHeadingLevel, Settings, UnknownRole, UnknownSourceLanguage,
    UnresolvedReferencePresentation,
};

#[cfg(not(target_arch = "wasm32"))]
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[cfg(target_arch = "wasm32")]
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Present<T> {
        Value(T),
        Undefined(()),
    }

    Ok(match Present::deserialize(deserializer)? {
        Present::Value(value) => Some(value),
        Present::Undefined(()) => None,
    })
}

// JS preflight has already rejected null. Decode a supplied settings object
// directly so a type error keeps its full path through the shared settings.
#[cfg(target_arch = "wasm32")]
fn present_settings<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Settings>, D::Error> {
    Option::deserialize(input)
}

#[cfg(not(target_arch = "wasm32"))]
use present as present_settings;

// Serde also accepts {"html": null} for a unit variant. On the public
// boundary a product is always a string.
fn product_names<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<Product>, D::Error> {
    let names = Vec::<String>::deserialize(input)?;
    names
        .into_iter()
        .map(|name| Product::deserialize(serde::de::value::StringDeserializer::new(name)))
        .collect()
}

serde_object! {
    #[cfg_attr(
        feature = "ts-rs",
        derive(ts_rs::TS),
        ts(export, export_to = "protocol.d.mts")
    )]
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[wire(rename_all = "camelCase", deny_unknown_fields)]
    pub struct AnalyzeRequest as AnalyzeRequestObject {
        pub source: SourceInput,
        #[wire_field(serde(deserialize_with = "product_names"))]
        pub products: Vec<Product>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Settings"))]
        #[wire_field(serde(default, deserialize_with = "present_settings", skip_serializing_if = "Option::is_none"))]
        pub settings: Option<Settings>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Settings"))]
        #[wire_field(serde(default, deserialize_with = "present_settings", skip_serializing_if = "Option::is_none"))]
        pub overrides: Option<Settings>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Policy"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub policy: Option<Policy>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "ResourceInput"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub resources: Option<ResourceInput>,
    }
}

serde_object! {
    #[cfg_attr(
        feature = "ts-rs",
        derive(ts_rs::TS),
        ts(export, export_to = "protocol.d.mts")
    )]
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[wire(rename_all = "camelCase", deny_unknown_fields)]
    pub struct SourceInput as SourceInputObject {
        pub text: String,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "string"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub id: Option<String>,
        #[cfg_attr(
            feature = "ts-rs",
            ts(optional, type = "{ [key in string]: string | null }")
        )]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub attributes: Option<BTreeMap<String, Option<String>>>,
    }
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct Policy as PolicyObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "SafeMode"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub safe_mode: Option<SafeMode>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<string>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allowed_schemes: Option<Vec<String>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "IncludeHandling"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub includes: Option<IncludeHandling>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "{ [key in string]: string | null }"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub protected_attributes: Option<BTreeMap<String, Option<String>>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "AuthoredUrlOptions"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub authored_urls: Option<AuthoredUrlOptions>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "number"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub max_diagnostics: Option<u32>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub render_document_title: Option<bool>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "SectionHeadingLevel"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub section_heading_level: Option<SectionHeadingLevel>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "ActiveUrlOptions"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub active_urls: Option<ActiveUrlOptions>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "ExternalLinkOptions"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub external_links: Option<ExternalLinkOptions>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "SourceLanguageOptions"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub source_languages: Option<SourceLanguageOptions>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "UnknownRole"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub unknown_role: Option<UnknownRole>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<MathLanguage>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub math_languages: Option<Vec<MathLanguage>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "UnresolvedReferencePresentation"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub unresolved_references: Option<UnresolvedReferencePresentation>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "ResourceCapabilities"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub resource_capabilities: Option<ResourceCapabilities>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<Stylesheet>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub stylesheets: Option<Vec<Stylesheet>>,
    }
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct AuthoredUrlOptions as AuthoredUrlOptionsObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<string>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allowed_schemes: Option<Vec<String>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allow_relative: Option<bool>,
    }
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct ActiveUrlOptions as ActiveUrlOptionsObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<string>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allowed_schemes: Option<Vec<String>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allow_authored_relative: Option<bool>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allow_resolved_relative: Option<bool>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allow_resolved_root_relative: Option<bool>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allow_data_uris: Option<bool>,
    }
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct ExternalLinkOptions as ExternalLinkOptionsObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub open_in_new_context: Option<bool>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub noreferrer: Option<bool>,
    }
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct SourceLanguageOptions as SourceLanguageOptionsObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<string>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub allowed: Option<Vec<String>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "UnknownSourceLanguage"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub unknown: Option<UnknownSourceLanguage>,
    }
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct ResourceCapabilities as ResourceCapabilitiesObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub images: Option<bool>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "boolean"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub media: Option<bool>,
    }
}

#[derive(Clone, Debug, Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(export, export_to = "protocol.d.mts")
)]
pub enum Stylesheet {
    External { url: String },
    Inline { css: String },
}

serde_object! {
    #[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export, export_to = "protocol.d.mts"))]
    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    #[wire(default, rename_all = "camelCase", deny_unknown_fields)]
    pub struct ResourceInput as ResourceInputObject {
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "{ [key in string]: string }"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub documents: Option<BTreeMap<String, String>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "string"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub base_uri: Option<String>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<ResolvedReference>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub references: Option<Vec<ResolvedReference>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<ResolvedResource>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub assets: Option<Vec<ResolvedResource>>,
        #[cfg_attr(feature = "ts-rs", ts(optional, type = "Array<ResolvedCitation>"))]
        #[wire_field(serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none"))]
        pub citations: Option<Vec<ResolvedCitation>>,
        #[cfg_attr(feature = "ts-rs", ts(optional = nullable))]
        #[wire_field(serde(default))]
        pub bibliography: Option<GeneratedBibliography>,
    }
}

#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(export, export_to = "protocol.d.mts")
)]
#[derive(Clone, Copy, Debug, Default, Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum IncludeHandling {
    #[default]
    Expand,
    Preserve,
}
