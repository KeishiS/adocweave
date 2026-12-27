#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[derive(
    Clone, Copy, Debug, serde::Deserialize, serde::Serialize, Eq, PartialEq, Ord, PartialOrd,
)]
#[serde(remote = "Self", rename_all = "camelCase")]
pub enum Product {
    Syntax,
    Html,
    AttributeOccurrences,
    AttributeQueries,
    HeaderAttributes,
    FinalAttributes,
    ResourceQueries,
    Diagnostics,
    Symbols,
    Document,
}
crate::object_deserialize::string_enum!(Product);

#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(remote = "Self", rename_all = "lowercase")]
pub enum SectionHeadingLevel {
    #[default]
    H1,
    H2,
}
crate::object_deserialize::string_enum!(SectionHeadingLevel);

#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(remote = "Self", rename_all = "kebab-case")]
pub enum UnknownRole {
    #[default]
    Silent,
    Diagnostic,
}
crate::object_deserialize::string_enum!(UnknownRole);

#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(remote = "Self", rename_all = "kebab-case")]
pub enum UnknownSourceLanguage {
    #[default]
    PreserveSanitized,
    OmitClass,
    Diagnostic,
}
crate::object_deserialize::string_enum!(UnknownSourceLanguage);

#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(remote = "Self", rename_all = "kebab-case")]
pub enum UnresolvedReferencePresentation {
    #[default]
    Target,
    LabelOnly,
    Hidden,
}
crate::object_deserialize::string_enum!(UnresolvedReferencePresentation);
