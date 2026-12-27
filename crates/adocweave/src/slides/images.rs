//! Resolve only visible image references and give verified content digest-based names.

use crate::cli_error::CliError;
use adocweave_core::output::diagnostics::Diagnostic;
use adocweave_core::preprocess::{ExpandedRange, PreprocessedAnalysis};
use adocweave_core::resolution::{MediaType, ResolvedResource, ResourcePurpose, ResourceReference};
use adocweave_project::{BundleFile, BundleMediaType, ProjectTargetResult, slides::problem};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::bundle::{Resources, Stage, check};
use super::helper::{Scope, protocol::Scopes};

pub(super) struct Images {
    pub files: BTreeMap<String, BundleFile>,
    pub resolved: Scopes<Vec<ResolvedResource>>,
}

fn source_base(
    preprocessed: &PreprocessedAnalysis,
    target: &ProjectTargetResult,
    range: adocweave_core::text::TextRange,
    primary_base: &Path,
) -> PathBuf {
    let source_id = preprocessed
        .document
        .origins_for_range(ExpandedRange::new(range))
        .into_iter()
        .find_map(|origin| origin.source_id);
    source_id
        .as_ref()
        .and_then(|id| {
            target
                .resources
                .iter()
                .find(|resource| &resource.source_id == id)
        })
        .and_then(|resource| resource.path.parent())
        .unwrap_or(primary_base)
        .to_owned()
}

/// Resolve one acquired file once, including SVG validation. The same file
/// may be referenced at several source positions, or in both scopes.
fn image_asset(
    mut resource: adocweave_project::ProjectBinaryResource,
) -> Result<BundleFile, (&'static str, String)> {
    let bytes = &resource.bytes;
    let (media_type, extension) = if resource
        .path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        resource.bytes =
            super::svg::validate(bytes).map_err(|message| ("slides-unsafe-svg", message))?;
        (BundleMediaType::Svg, "svg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        (BundleMediaType::Png, "png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        (BundleMediaType::Jpeg, "jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        (BundleMediaType::Gif, "gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        (BundleMediaType::Webp, "webp")
    } else {
        return Err((
            "slides-unsupported-image",
            "image must be a supported SVG or have a PNG, JPEG, GIF or WebP signature".into(),
        ));
    };
    Ok(BundleFile {
        path: format!("assets/{}.{}", resource.sha256(), extension),
        media_type,
        bytes: resource.bytes,
    })
}

pub(super) fn load(
    preprocessed: &PreprocessedAnalysis,
    target: &ProjectTargetResult,
    primary_base: &Path,
    images: Vec<(&ResourceReference, Scope)>,
    resources: &mut Resources<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Stage<Images> {
    let analysis = &preprocessed.analysis;
    let mut requested = Vec::new();
    for (reference, scope) in images {
        let authored = reference.target();
        if reference.purpose() != ResourcePurpose::Image
            || reference.target_expansion_error().is_some()
            || Path::new(authored).is_absolute()
            || authored.contains(':')
            || authored.contains('\\')
        {
            problem(
                diagnostics,
                "slides-unsupported-resource",
                "slides require a local image path inside the configured resource roots",
                reference.range(),
            );
            continue;
        }
        let base = source_base(preprocessed, target, reference.range(), primary_base);
        let path = adocweave_project::absolute_path(&base, Path::new(authored))
            .map_err(CliError::Project)?;
        requested.push((reference, path, scope));
    }
    check(diagnostics)?;
    let paths = requested
        .iter()
        .map(|(_, path, _)| path.clone())
        .collect::<Vec<_>>();
    let configured_roots = target.config.config.resource_roots();
    let default_roots = [primary_base.to_owned()];
    let roots = if configured_roots.is_empty() {
        &default_roots
    } else {
        configured_roots
    };
    let acquired = resources.read(roots, &paths)?;
    let mut assets = BTreeMap::new();
    let mut image_paths = BTreeMap::new();
    for resource in acquired {
        let path = resource.path.clone();
        let asset = image_asset(resource).map(|file| {
            let href = file.path.clone();
            assets.entry(href.clone()).or_insert(file);
            href
        });
        image_paths.insert(path, asset);
    }
    let mut resolved = Scopes {
        body: Vec::new(),
        notes: Vec::new(),
    };
    for (reference, path, scope) in requested {
        let href = match &image_paths[&path] {
            Ok(href) => href,
            Err((code, message)) => {
                // Show the spelling in the manuscript, not expanded configuration values.
                let target = analysis
                    .source_document()
                    .text(reference.target_range())
                    .unwrap_or("image");
                let mut name: String = target.chars().take(160).collect();
                if name.len() < target.len() {
                    name.push('…');
                }
                let message = format!("{}: {message}", name.escape_debug());
                problem(diagnostics, code, &message, reference.range());
                continue;
            }
        };
        let file = &assets[href];
        let image = ResolvedResource::resolved(
            reference.range(),
            href,
            MediaType::parse(file.media_type.content_type()).expect("fixed image MIME"),
            Some(file.bytes.len() as u64),
        );
        resolved.get_mut(scope).push(image);
    }
    check(diagnostics)?;
    Ok(Images {
        files: assets,
        resolved,
    })
}
