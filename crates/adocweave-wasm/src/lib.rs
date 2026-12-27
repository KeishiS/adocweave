//! Allocation-owning WebAssembly boundary over the deterministic core.

use adocweave_core::preprocess::{
    PreprocessErrorKind, PreprocessInputs, PreprocessedAnalysisError, ProjectionFailure,
    ProjectionLimits,
};
use adocweave_core::{CancellationCheck, NeverCancel, ParseError};

#[cfg(target_arch = "wasm32")]
mod js_input;
mod object_deserialize;
mod preprocess_wire;
mod protocol;
mod render_input_conversion;
mod render_input_normalization;
mod render_input_wire;
mod request_conversion;
mod request_enums;
mod request_wire;
mod response_conversion;
mod response_projection;
mod response_wire;
mod shared_wire;

pub use adocweave_settings::{
    DocumentMode, HtmlSettings, LintSettings, ParsedConfig, RuleSettings, Settings, Severity,
    SyntaxMode,
};
pub use preprocess_wire::{AdocWeaveError, SafeMode};
pub use protocol::PROTOCOL_SCHEMA_VERSION;
pub use render_input_wire::{
    CitationOutcome, CitationSegment, GeneratedBibliography, GeneratedBibliographyEntry,
    ReferenceFailureKind, ReferenceNotice, ReferenceOutcome, ResolvedCitation, ResolvedReference,
    ResolvedResource, ResourceFailureKind, ResourceOutcome,
};
pub use request_enums::{
    Product, SectionHeadingLevel, UnknownRole, UnknownSourceLanguage,
    UnresolvedReferencePresentation,
};
pub use request_wire::{
    ActiveUrlOptions, AnalyzeRequest, AuthoredUrlOptions, ExternalLinkOptions, IncludeHandling,
    Policy, ResourceCapabilities, ResourceInput, SourceInput, SourceLanguageOptions, Stylesheet,
};
use response_conversion::{wasm_diagnostics, wasm_document_projection, wasm_syntax};
use response_projection::{ResponseProducts, enforce_output_limit, project_response};
pub use response_wire::*;
pub use shared_wire::MathLanguage;

/// Validate a configuration without opening any files or retaining project data.
pub fn parse_config(text: &str) -> Result<ParsedConfig, AdocWeaveError> {
    adocweave_settings::parse(text)
        .map(adocweave_settings::ConfigFile::portable)
        .map_err(|error| AdocWeaveError {
            code: if text.len() > adocweave_settings::MAX_CONFIG_BYTES {
                "input-limit-exceeded"
            } else {
                "invalid-config"
            }
            .to_owned(),
            message: error.to_string(),
        })
}

pub fn analyze_request(
    request: AnalyzeRequest,
    cancellation: &dyn CancellationCheck,
) -> Result<AnalyzeResult, AdocWeaveError> {
    let request = request_conversion::convert(request)?;
    execute_request(request, cancellation)
}

fn execute_request(
    request: request_conversion::ExecutionRequest,
    cancellation: &dyn CancellationCheck,
) -> Result<AnalyzeResult, AdocWeaveError> {
    let analysis = request
        .processing_options
        .preprocess_and_analyze(
            &request.source,
            &request.snapshot,
            PreprocessInputs {
                cancellation: Some(cancellation),
            },
        )
        .map_err(preprocessed_analysis_error)?;
    let requested = |product| request.requested_products.contains(&product);
    let attribute_projection = if requested(Product::AttributeQueries) {
        Some(
            analysis
                .project_origins_cancellable(ProjectionLimits::default(), cancellation)
                .map_err(|error| match error {
                    ProjectionFailure::LimitExceeded(error) => AdocWeaveError {
                        code: "input-limit-exceeded".to_owned(),
                        message: error.to_string(),
                    },
                    ProjectionFailure::Cancelled => cancelled_error(),
                })?,
        )
    } else {
        None
    };
    if cancellation.is_cancelled() {
        return Err(cancelled_error());
    }

    let render_inputs =
        render_input_conversion::convert(request.render_inputs, &analysis.analysis)?;
    let html = requested(Product::Html).then(|| {
        adocweave_core::output::html::render_with_inputs(
            analysis.analysis.document(),
            &request.render_policy,
            &render_inputs,
        )
    });
    let products = ResponseProducts {
        syntax: requested(Product::Syntax).then(|| wasm_syntax(&analysis.analysis)),
        diagnostics: requested(Product::Diagnostics).then(|| {
            wasm_diagnostics(
                &analysis.analysis,
                html.as_ref().map_or(&[], |output| &output.diagnostics),
                request.max_diagnostics,
            )
        }),
        html: html.map(|output| output.html),
        attribute_occurrences: requested(Product::AttributeOccurrences)
            .then(|| analysis.analysis.document_attribute_occurrences().to_vec()),
        attribute_queries: requested(Product::AttributeQueries)
            .then(|| analysis.analysis.attribute_query_product()),
        header_attributes: requested(Product::HeaderAttributes).then(|| {
            analysis
                .analysis
                .attribute_environment()
                .values_at(analysis.analysis.document().header().end)
                .into_iter()
                .collect()
        }),
        final_attributes: requested(Product::FinalAttributes).then(|| {
            analysis
                .analysis
                .attribute_environment()
                .final_values()
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        }),
        resource_queries: requested(Product::ResourceQueries)
            .then(|| analysis.analysis.resource_queries()),
        symbols: requested(Product::Symbols)
            .then(|| adocweave_core::semantic::document_symbols(analysis.analysis.document())),
        document: requested(Product::Document)
            .then(|| wasm_document_projection(&analysis.analysis, &render_inputs)),
    };
    if cancellation.is_cancelled() {
        return Err(cancelled_error());
    }
    let response = project_response(
        products,
        request.source_id.as_ref(),
        attribute_projection.as_ref(),
    )?;
    if cancellation.is_cancelled() {
        return Err(cancelled_error());
    }
    enforce_output_limit(&response, request.max_output_bytes)?;
    Ok(response)
}

// A deserializer's own message can include the supplied object, including
// attributes or CSS. The field path is enough to locate malformed input.
fn deserialize_request<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<AnalyzeRequest, AdocWeaveError> {
    serde_path_to_error::deserialize(input).map_err(|error| {
        let path = error.path().to_string();
        if matches!(path.as_str(), "" | ".") {
            request_conversion::invalid_request("invalid analysis request")
        } else {
            request_conversion::invalid_request(format!("invalid analysis request at {path}"))
        }
    })
}

pub fn analyze_json(request: &str) -> Result<String, String> {
    let mut input = serde_json::Deserializer::from_str(request);
    let request = deserialize_request(&mut input).map_err(|error| serialize_error(&error))?;
    input.end().map_err(|_| {
        serialize_error(&request_conversion::invalid_request(
            "unexpected data after analysis request",
        ))
    })?;
    analyze_request(request, &NeverCancel)
        .and_then(|response| serde_json::to_string(&response).map_err(serialization_error))
        .map_err(|error| serialize_error(&error))
}

fn parse_error(error: ParseError) -> AdocWeaveError {
    let code = match error {
        ParseError::LimitExceeded { .. } => "input-limit-exceeded",
        ParseError::Cancelled => "cancelled",
        _ => "analysis-failed",
    };
    AdocWeaveError {
        code: code.to_owned(),
        message: error.to_string(),
    }
}

fn preprocessed_analysis_error(error: PreprocessedAnalysisError) -> AdocWeaveError {
    match error {
        PreprocessedAnalysisError::Preprocess(error) => {
            let code = match error.kind {
                PreprocessErrorKind::DepthLimit
                | PreprocessErrorKind::IncludeLimit
                | PreprocessErrorKind::ByteLimit
                | PreprocessErrorKind::NodeLimit
                | PreprocessErrorKind::SourceMapLimit => "input-limit-exceeded",
                _ => "analysis-failed",
            };
            AdocWeaveError {
                code: code.to_owned(),
                message: error.to_string(),
            }
        }
        PreprocessedAnalysisError::Parse(error) => parse_error(error),
        PreprocessedAnalysisError::Cancelled => cancelled_error(),
    }
}

fn cancelled_error() -> AdocWeaveError {
    AdocWeaveError {
        code: "cancelled".to_owned(),
        message: "analysis was cancelled".to_owned(),
    }
}

pub(crate) fn serialization_error(error: impl ToString) -> AdocWeaveError {
    AdocWeaveError {
        code: "analysis-failed".to_owned(),
        message: error.to_string(),
    }
}

fn serialize_error(error: &AdocWeaveError) -> String {
    serde_json::to_string(error).unwrap_or_else(|_| {
        "{\"code\":\"analysis-failed\",\"message\":\"failed to serialize error\"}".to_owned()
    })
}

#[cfg(target_arch = "wasm32")]
mod bindings {
    use wasm_bindgen::prelude::*;

    use super::*;

    #[wasm_bindgen(js_name = protocolSchemaVersion)]
    pub fn protocol_schema_version_js() -> u16 {
        PROTOCOL_SCHEMA_VERSION
    }

    #[wasm_bindgen(js_name = parseConfig)]
    pub fn parse_config_js(text: JsValue) -> Result<JsValue, JsValue> {
        let text = js_input::config_text(&text).map_err(error_to_js)?;
        let config = parse_config(&text).map_err(error_to_js)?;
        // Roles are the only caller-sized list in the portable settings.
        // Enforce the request limit before copying them to JavaScript.
        if let Some(roles) = config
            .settings
            .html
            .as_ref()
            .and_then(|html| html.roles.as_ref())
        {
            js_input::check_array_length(roles.len()).map_err(error_to_js)?;
        }
        to_js(&config)
    }

    /// Internal binding. Only pass plain data checked by the direct or Worker
    /// entry point, never the caller's object with accessors or proxies.
    #[wasm_bindgen(js_name = analyzeSnapshot)]
    pub fn analyze_snapshot(request: JsValue) -> Result<JsValue, JsValue> {
        let request = deserialize_request(serde_wasm_bindgen::Deserializer::from(request))
            .map_err(error_to_js)?;
        let response = analyze_request(request, &NeverCancel).map_err(error_to_js)?;
        to_js(&response)
    }

    fn to_js(value: &impl serde::Serialize) -> Result<JsValue, JsValue> {
        value
            .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| error_to_js(serialization_error(error)))
    }

    fn error_to_js(error: AdocWeaveError) -> JsValue {
        serde_wasm_bindgen::to_value(&error)
            .unwrap_or_else(|_| JsValue::from_str("failed to serialize error"))
    }
}

#[cfg(all(test, feature = "ts-rs"))]
#[path = "../../../tools/generated.rs"]
mod generated;

#[cfg(all(test, feature = "ts-rs"))]
mod declarations {
    use super::{AnalyzeRequest, AnalyzeResult, ParsedConfig};
    use ts_rs::TS;

    const PATH: &str = "packages/wasm/protocol.d.mts";

    fn render() -> String {
        let out = tempfile::tempdir().unwrap();
        let config = ts_rs::Config::new().with_out_dir(out.path());
        AnalyzeRequest::export_all(&config).unwrap();
        AnalyzeResult::export_all(&config).unwrap();
        ParsedConfig::export_all(&config).unwrap();
        std::fs::read_to_string(out.path().join("protocol.d.mts")).unwrap()
    }

    #[test]
    fn type_declarations_are_current() {
        super::generated::check(PATH, &render());
    }

    #[test]
    #[ignore = "makers generate"]
    fn generate_public_files() {
        super::generated::update(PATH, &render());
    }
}
