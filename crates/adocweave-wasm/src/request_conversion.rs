use std::collections::BTreeSet;

use adocweave_core::output::html::{
    ExternalLinkPresentation, RenderPolicy, SectionHeadingLevel as CoreSectionHeadingLevel,
    StylesheetSource, UnknownRole as CoreUnknownRole,
    UnknownSourceLanguage as CoreUnknownSourceLanguage,
    UnresolvedReferencePresentation as CoreUnresolvedReferencePresentation,
};
use adocweave_core::preprocess::{EffectiveProcessingOptions, PreprocessOptions, ResourceSnapshot};
use adocweave_core::{AnalysisOptions, SourceId};

use crate::preprocess_wire::resource_snapshot;
use crate::render_input_normalization::{self, NormalizedRenderInputs};
use crate::render_input_wire::RenderInputs;
use crate::{
    AdocWeaveError, AnalyzeRequest, IncludeHandling, MathLanguage, Policy, Product, ResourceInput,
    SafeMode, SectionHeadingLevel, Stylesheet, UnknownRole, UnknownSourceLanguage,
    UnresolvedReferencePresentation,
};

pub(crate) struct ExecutionRequest {
    pub(crate) source: String,
    pub(crate) source_id: Option<SourceId>,
    pub(crate) requested_products: BTreeSet<Product>,
    pub(crate) max_diagnostics: usize,
    pub(crate) render_inputs: NormalizedRenderInputs,
    pub(crate) snapshot: ResourceSnapshot,
    pub(crate) processing_options: EffectiveProcessingOptions,
    pub(crate) render_policy: RenderPolicy,
    pub(crate) max_output_bytes: usize,
}

pub(crate) fn convert(request: AnalyzeRequest) -> Result<ExecutionRequest, AdocWeaveError> {
    if request.products.is_empty() {
        return Err(invalid_request("products must request at least one result"));
    }
    let mut requested_products = BTreeSet::new();
    for product in request.products {
        if !requested_products.insert(product) {
            return Err(invalid_request("products must not contain duplicates"));
        }
    }
    validate_identifier(request.source.id.as_deref(), "source.id")?;
    validate_attribute_names(request.source.attributes.as_ref())?;

    let source_id = request.source.id.map(SourceId::new);
    let resources = request.resources.unwrap_or_default();
    validate_resources(&resources)?;

    let mut analysis_options = AnalysisOptions {
        attributes: request.source.attributes.unwrap_or_default(),
        ..AnalysisOptions::default()
    };
    let mut render_policy = RenderPolicy::default();
    if let Some(settings) = &request.settings {
        settings
            .apply(&mut analysis_options, &mut render_policy)
            .map_err(|error| invalid_request(error.to_string()))?;
    }
    if let Some(overrides) = &request.overrides {
        overrides
            .apply(&mut analysis_options, &mut render_policy)
            .map_err(|mut error| {
                if let Some(path) = error
                    .field
                    .as_deref()
                    .and_then(|path| path.strip_prefix("settings."))
                {
                    error.field = Some(format!("overrides.{path}"));
                }
                invalid_request(error.to_string())
            })?;
    }
    let analysis_limits = analysis_options.syntax.limits;
    let mut preprocess_options = PreprocessOptions {
        source_id: source_id.clone(),
        base_uri: resources.base_uri,
        attributes: analysis_options.attributes.clone(),
        max_attribute_expansion_depth: analysis_limits.max_attribute_expansion_depth,
        max_attribute_expansion_bytes: analysis_limits.max_attribute_expansion_bytes,
        ..PreprocessOptions::default()
    };
    let policy = request.policy.unwrap_or_default();
    let max_diagnostics = policy.max_diagnostics.unwrap_or(1000);
    if max_diagnostics > 1000 {
        return Err(invalid_request(
            "policy.maxDiagnostics must be between 0 and 1000",
        ));
    }
    apply_policy(
        policy,
        &mut preprocess_options,
        &mut analysis_options,
        &mut render_policy,
    )?;
    let processing_options = EffectiveProcessingOptions::new(analysis_options, preprocess_options)
        .map_err(|error| invalid_request(error.to_string()))?;

    let documents = resources.documents.unwrap_or_default();
    let render_inputs = RenderInputs {
        references: resources.references.unwrap_or_default(),
        resources: resources.assets.unwrap_or_default(),
        citations: resources.citations.unwrap_or_default(),
        generated_bibliography: resources.bibliography,
    };
    let output_limits = adocweave_core::OutputLimits::default();
    let render_inputs = render_input_normalization::normalize(
        render_inputs,
        &documents,
        &request.source.text,
        &analysis_limits,
    )?;
    let snapshot = resource_snapshot(documents);

    Ok(ExecutionRequest {
        source: request.source.text,
        source_id,
        requested_products,
        max_diagnostics: max_diagnostics as usize,
        render_inputs,
        snapshot,
        processing_options,
        render_policy,
        max_output_bytes: usize::try_from(output_limits.max_output_bytes)
            .expect("u32 fits usize on supported targets"),
    })
}

// Host permissions and host-specific presentation choices are applied last.
// They are never read from an untrusted configuration file.
fn apply_policy(
    policy: Policy,
    preprocess: &mut PreprocessOptions,
    analysis: &mut AnalysisOptions,
    html: &mut RenderPolicy,
) -> Result<(), AdocWeaveError> {
    if let Some(mode) = policy.safe_mode {
        preprocess.safe_mode = match mode {
            SafeMode::Unsafe => adocweave_core::preprocess::SafeMode::Unsafe,
            SafeMode::Server => adocweave_core::preprocess::SafeMode::Server,
            SafeMode::Safe => adocweave_core::preprocess::SafeMode::Safe,
            SafeMode::Secure => adocweave_core::preprocess::SafeMode::Secure,
        };
    }
    if let Some(includes) = policy.includes {
        preprocess.enable_includes = matches!(includes, IncludeHandling::Expand);
    }
    if let Some(schemes) = policy.allowed_schemes {
        preprocess.allowed_schemes = validated_schemes(&schemes, "policy.allowedSchemes")?;
    }
    let lint = &mut analysis.diagnostics.lint;
    if let Some(protected) = policy.protected_attributes {
        validate_attribute_names(Some(&protected))?;
        lint.protected_attributes = protected;
    }
    if let Some(urls) = policy.authored_urls {
        let authored = &mut lint.authored_url_policy;
        if let Some(schemes) = urls.allowed_schemes {
            authored.allowed_schemes =
                validated_schemes(&schemes, "policy.authoredUrls.allowedSchemes")?;
        }
        authored.allow_relative = urls.allow_relative.unwrap_or(authored.allow_relative);
    }
    if let Some(urls) = policy.active_urls {
        let active = &mut html.active_urls;
        if let Some(schemes) = urls.allowed_schemes {
            active.allowed_schemes =
                validated_schemes(&schemes, "policy.activeUrls.allowedSchemes")?;
        }
        active.allow_authored_relative = urls
            .allow_authored_relative
            .unwrap_or(active.allow_authored_relative);
        active.allow_resolved_relative = urls
            .allow_resolved_relative
            .unwrap_or(active.allow_resolved_relative);
        active.allow_resolved_root_relative = urls
            .allow_resolved_root_relative
            .unwrap_or(active.allow_resolved_root_relative);
        active.allow_data_uris = urls.allow_data_uris.unwrap_or(active.allow_data_uris);
    }
    if let Some(links) = policy.external_links {
        html.external_links = if links.open_in_new_context.unwrap_or(false) {
            ExternalLinkPresentation::NewContext {
                noreferrer: links.noreferrer.unwrap_or(false),
            }
        } else {
            ExternalLinkPresentation::SameContext
        };
    }
    if let Some(languages) = policy.source_languages {
        if let Some(allowed) = languages.allowed {
            html.source_languages.allowed = Some(
                allowed
                    .into_iter()
                    .map(|language| language.to_ascii_lowercase())
                    .collect(),
            );
        }
        if let Some(unknown) = languages.unknown {
            html.source_languages.unknown = match unknown {
                UnknownSourceLanguage::PreserveSanitized => {
                    CoreUnknownSourceLanguage::PreserveSanitized
                }
                UnknownSourceLanguage::OmitClass => CoreUnknownSourceLanguage::OmitClass,
                UnknownSourceLanguage::Diagnostic => CoreUnknownSourceLanguage::Diagnostic,
            };
        }
    }
    if let Some(unknown) = policy.unknown_role {
        html.roles.unknown = match unknown {
            UnknownRole::Silent => CoreUnknownRole::Silent,
            UnknownRole::Diagnostic => CoreUnknownRole::Diagnostic,
        };
    }
    if let Some(languages) = policy.math_languages {
        html.math_languages.allowed = languages
            .into_iter()
            .map(|language| match language {
                MathLanguage::Latex => adocweave_core::semantic::MathLanguage::Latex,
                MathLanguage::AsciiMath => adocweave_core::semantic::MathLanguage::AsciiMath,
                MathLanguage::Typst => adocweave_core::semantic::MathLanguage::Typst,
            })
            .collect();
    }
    if let Some(resources) = policy.resource_capabilities {
        html.resources.images = resources.images.unwrap_or(html.resources.images);
        html.resources.media = resources.media.unwrap_or(html.resources.media);
    }
    if let Some(unresolved) = policy.unresolved_references {
        html.unresolved_references = match unresolved {
            UnresolvedReferencePresentation::Target => CoreUnresolvedReferencePresentation::Target,
            UnresolvedReferencePresentation::LabelOnly => {
                CoreUnresolvedReferencePresentation::LabelOnly
            }
            UnresolvedReferencePresentation::Hidden => CoreUnresolvedReferencePresentation::Hidden,
        };
    }
    if let Some(level) = policy.section_heading_level {
        html.section_heading_level = match level {
            SectionHeadingLevel::H1 => CoreSectionHeadingLevel::H1,
            SectionHeadingLevel::H2 => CoreSectionHeadingLevel::H2,
        };
    }
    html.render_document_title = policy
        .render_document_title
        .unwrap_or(html.render_document_title);
    if let Some(stylesheets) = policy.stylesheets {
        html.stylesheets.sources = stylesheets
            .into_iter()
            .map(|stylesheet| match stylesheet {
                Stylesheet::Inline { css } => StylesheetSource::Inline(css),
                Stylesheet::External { url } => StylesheetSource::External(url),
            })
            .collect();
    }
    Ok(())
}

fn validate_identifier(value: Option<&str>, field: &str) -> Result<(), AdocWeaveError> {
    if value.is_some_and(|value| value.is_empty() || value.chars().any(char::is_control)) {
        return Err(invalid_request(format!(
            "{field} must be non-empty and control-free"
        )));
    }
    Ok(())
}

fn validate_attribute_names(
    attributes: Option<&std::collections::BTreeMap<String, Option<String>>>,
) -> Result<(), AdocWeaveError> {
    if attributes.is_some_and(|attributes| {
        attributes
            .keys()
            .any(|name| name.is_empty() || name.chars().any(char::is_control))
    }) {
        return Err(invalid_request(
            "attribute names must be non-empty and control-free",
        ));
    }
    Ok(())
}

fn validate_resources(resources: &ResourceInput) -> Result<(), AdocWeaveError> {
    if resources.documents.as_ref().is_some_and(|documents| {
        documents
            .keys()
            .any(|name| name.is_empty() || name.chars().any(char::is_control))
    }) {
        return Err(invalid_request(
            "resource document IDs must be non-empty and control-free",
        ));
    }
    if let Some(base_uri) = &resources.base_uri {
        validate_absolute_uri(base_uri, "resources.baseUri")?;
    }
    Ok(())
}

fn validated_schemes(schemes: &[String], field: &str) -> Result<BTreeSet<String>, AdocWeaveError> {
    let mut unique = BTreeSet::new();
    for scheme in schemes {
        let normalized = scheme.to_ascii_lowercase();
        let mut characters = scheme.chars();
        let valid = characters
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic())
            && characters.all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
            });
        if !valid || !unique.insert(normalized) {
            return Err(invalid_request(format!(
                "{field} must contain valid, unique URI schemes"
            )));
        }
    }
    Ok(unique)
}

fn validate_absolute_uri(value: &str, field: &str) -> Result<(), AdocWeaveError> {
    let Some((scheme, remainder)) = value.split_once(':') else {
        return Err(invalid_request(format!("{field} must be an absolute URI")));
    };
    validated_schemes(&[scheme.to_owned()], field)?;
    if remainder.is_empty() || value.chars().any(char::is_control) {
        return Err(invalid_request(format!("{field} must be an absolute URI")));
    }
    Ok(())
}

pub(crate) fn invalid_request(message: impl Into<String>) -> AdocWeaveError {
    AdocWeaveError {
        code: "invalid-request".to_owned(),
        message: message.into(),
    }
}
