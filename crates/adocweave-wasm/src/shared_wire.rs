#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(remote = "Self", rename_all = "kebab-case")]
pub enum MathLanguage {
    Latex,
    #[serde(rename = "asciimath")]
    AsciiMath,
    Typst,
}
crate::object_deserialize::string_enum!(MathLanguage);
