//! Local author CSS, copied after the fixed theme without discovering its assets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::bundle::Resources;
use adocweave_core::output::html::StylesheetSource;
use adocweave_project::{BundleFile, BundleMediaType, ProjectConfig};
use sha2::{Digest as _, Sha256};

use crate::cli_error::CliError;

pub(super) fn load(
    config: &ProjectConfig,
    resources: &mut Resources<'_>,
    roots: &[PathBuf],
) -> Result<Vec<BundleFile>, CliError> {
    let policy = &config.html_policy().stylesheets;
    if !config.stylesheet_urls().is_empty()
        || policy
            .sources
            .iter()
            .any(|source| matches!(source, StylesheetSource::External(_)))
    {
        return Err(CliError::Usage(
            "revealjs output requires local CSS; stylesheet URLs are unsupported".to_owned(),
        ));
    }
    let count = config
        .stylesheet_files()
        .len()
        .saturating_add(policy.sources.len());
    if count > policy.max_sources as usize {
        return Err(CliError::Stylesheet(format!(
            "stylesheet count exceeds the limit of {}",
            policy.max_sources
        )));
    }
    let resources = resources.read(roots, config.stylesheet_files())?;
    let mut sources = Vec::new();
    let by_path = resources
        .iter()
        .map(|resource| (&resource.path, resource))
        .collect::<BTreeMap<_, _>>();
    for path in config.stylesheet_files() {
        let resource = by_path[path];
        std::str::from_utf8(&resource.bytes).map_err(|_| {
            CliError::Slides(format!(
                "stylesheet {} must be UTF-8",
                resource.path.display()
            ))
        })?;
        if resource.bytes.len() > policy.max_inline_bytes as usize {
            return Err(CliError::Slides(format!(
                "stylesheet {} exceeds the limit of {} bytes",
                resource.path.display(),
                policy.max_inline_bytes
            )));
        }
        sources.push(resource.bytes.clone());
    }
    for source in &policy.sources {
        if let StylesheetSource::Inline(text) = source {
            sources.push(text.as_bytes().to_vec());
        }
    }
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for bytes in sources {
        if bytes.len() > policy.max_inline_bytes as usize {
            return Err(CliError::Stylesheet(format!(
                "stylesheet exceeds the limit of {} bytes",
                policy.max_inline_bytes
            )));
        }
        let hash = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let path = format!("assets/{hash}.css");
        if seen.insert(path.clone()) {
            files.push(BundleFile {
                path,
                media_type: BundleMediaType::Css,
                bytes,
            });
        }
    }
    Ok(files)
}
