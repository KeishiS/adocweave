//! Check anchors against the same request's expanded documents. Never open a target.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use adocweave_core::output::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticId, Severity};
use adocweave_core::preprocess::{
    DirectiveKind, ProjectedDiagnostic, ProjectedReference, SourceOrigin,
};
use adocweave_core::resolution::{ReferenceKey, ResolutionFailureKind};
use adocweave_core::{LocalTargetReference, LocalTargetSyntax, SourceId};
use adocweave_project::{
    ProjectExpandedAnalysis, ProjectResourceKind, ProjectResourceOutcome, ProjectTargetResult,
    absolute_path,
};

fn expanded(target: &ProjectTargetResult) -> Option<&ProjectExpandedAnalysis> {
    target.analysis.as_ref().ok()?.expanded.as_ref().ok()
}

fn document_ids(target: &ProjectTargetResult) -> Option<BTreeSet<&str>> {
    let analysis = expanded(target)?;

    // With --project-root a failed include can be replaced with an empty document
    // so check can report the file error. Its headings could change generated IDs.
    let errors: BTreeSet<_> = analysis
        .local_target_diagnostics
        .iter()
        .map(|item| (&item.source_id, item.diagnostic.range))
        .collect();
    if analysis.source_mapping.directives.iter().any(|d| {
        d.kind == DirectiveKind::Include
            && errors.contains(&(
                d.source_id.as_ref().unwrap_or(&target.source_id),
                d.target_range,
            ))
    }) {
        return None;
    }

    let ids = analysis
        .preprocessed
        .analysis
        .reference_targets()
        .iter()
        .map(|target| target.id.as_str())
        .collect();
    Some(ids)
}

// Keep the source of an include separate from the document that included it.
// Only successful inspections can map an authored path to a resolved file.
#[derive(Default)]
struct InspectedPaths<'a> {
    bases: BTreeMap<&'a SourceId, &'a Path>,
    files: BTreeMap<(&'a SourceId, &'a Path), &'a Path>,
}

impl<'a> InspectedPaths<'a> {
    fn new(target: &'a ProjectTargetResult) -> Self {
        let mut paths = Self::default();
        if target.path.is_none()
            && let Some(root) = target.config.config.local_target_root()
        {
            paths.bases.insert(&target.source_id, root);
        }
        for resource in &target.resources {
            match resource.kind {
                ProjectResourceKind::Primary | ProjectResourceKind::Include => {
                    if let Some(base) = resource.path.parent() {
                        paths.bases.insert(&resource.source_id, base);
                    }
                }
                ProjectResourceKind::LocalTarget => {
                    if matches!(resource.outcome, ProjectResourceOutcome::Present)
                        && let Some(at) = &resource.requested_at
                    {
                        paths
                            .files
                            .insert((&at.source_id, &resource.requested_path), &resource.path);
                    }
                }
                _ => {}
            }
        }
        paths
    }

    fn document(&self, owner: &SourceId, reference: &ProjectedReference) -> Option<&'a Path> {
        let local = LocalTargetReference::from_reference(&reference.value)?;
        if local.syntax != LocalTargetSyntax::Candidate {
            return None;
        }
        let requested = absolute_path(self.bases.get(owner)?, Path::new(&local.path)).ok()?;
        // The authored extension determines the kind of reference. A symlink
        // only determines which already-inspected file to look up.
        let ext = requested.extension()?.to_str()?;
        if !ext.eq_ignore_ascii_case("adoc") && !ext.eq_ignore_ascii_case("asciidoc") {
            return None;
        }
        self.files.get(&(owner, &requested)).copied()
    }
}

pub(crate) fn diagnostics(
    targets: &[ProjectTargetResult],
) -> BTreeMap<SourceId, Vec<ProjectedDiagnostic>> {
    let mut documents = BTreeMap::new();
    for target in targets {
        if let Some(primary) = target
            .resources
            .iter()
            .find(|r| r.kind == ProjectResourceKind::Primary)
        {
            documents.insert(primary.path.as_path(), document_ids(target));
        }
    }
    let mut seen = BTreeSet::new();
    let mut results = BTreeMap::<SourceId, Vec<ProjectedDiagnostic>>::new();
    for target in targets {
        let Some(analysis) = expanded(target) else {
            continue;
        };
        let paths = InspectedPaths::new(target);
        for reference in &analysis.source_mapping.references {
            let Some(ReferenceKey::Document {
                anchor: Some(anchor),
                ..
            }) = &reference.value.target
            else {
                continue;
            };
            let Some(origin) = reference
                .editable_anchor_origin
                .as_ref()
                .or_else(|| reference.target_origins.first())
            else {
                continue;
            };
            let owner = reference
                .origins
                .first()
                .and_then(|source| source.source_id.as_ref())
                .unwrap_or(&target.source_id);
            let Some(file) = paths.document(owner, reference) else {
                continue;
            };
            if anchor.is_empty() {
                continue;
            }
            let (code, severity, message) = match documents.get(file) {
                Some(Some(ids)) if ids.contains(anchor.as_str()) => continue,
                Some(Some(_)) => (
                    ResolutionFailureKind::MissingAnchor.diagnostic_code(),
                    Severity::Warning,
                    "anchor does not exist",
                ),
                Some(None) => (
                    "unchecked-reference-anchor",
                    Severity::Information,
                    "anchor not checked because the target document is incomplete",
                ),
                None => (
                    "unchecked-reference-anchor",
                    Severity::Information,
                    "anchor not checked because the target document was not selected",
                ),
            };
            if !seen.insert((
                origin.source_id.as_ref(),
                origin.range.text_range(),
                file,
                anchor,
            )) {
                continue;
            }
            results
                .entry(target.source_id.clone())
                .or_default()
                .push(problem(reference, origin, code, severity, message));
        }
    }
    results
}

fn problem(
    reference: &ProjectedReference,
    origin: &SourceOrigin,
    code: &str,
    severity: Severity,
    message: &str,
) -> ProjectedDiagnostic {
    let range = reference
        .value
        .authored_anchor_range()
        .unwrap_or(reference.value.target_range);
    ProjectedDiagnostic {
        diagnostic: Diagnostic {
            id: DiagnosticId::new(format!(
                "{code}@{}:{}",
                range.start().to_u32(),
                range.end().to_u32()
            )),
            code: DiagnosticCode::new(code),
            severity,
            range,
            message: format!("{message}: {:?}", reference.value.expanded_target),
            related: Vec::new(),
            fixes: Vec::new(),
        },
        origins: vec![origin.clone()],
        related: Vec::new(),
        fixes: Vec::new(),
    }
}
