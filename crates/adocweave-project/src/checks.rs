//! Project diagnostics keep their original source locations. Paths are inspected
//! once by project processing. Anchor checks only use successful inspections.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use adocweave_core::output::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticId, Severity};
use adocweave_core::preprocess::{ProjectedDiagnostic, ProjectedReference, SourceOrigin};
use adocweave_core::resolution::{ReferenceKey, ResolutionFailureKind};
use adocweave_core::{CancellationCheck, SourceId};

use crate::filesystem::FilesystemError;
use crate::{
    ProjectAnalysis, ProjectDiagnostic, ProjectError, ProjectLimit, ProjectResourceFailure,
    ProjectResourceKind, ProjectResourceOutcome, ProjectTargetResult,
};

impl From<ProjectedDiagnostic> for ProjectDiagnostic {
    fn from(projected: ProjectedDiagnostic) -> Self {
        Self {
            projected,
            target: None,
        }
    }
}

impl ProjectDiagnostic {
    pub(crate) fn local(origin: SourceOrigin, target: &str, error: &FilesystemError) -> Self {
        let code = error.diagnostic_code();
        let range = origin.range.text_range();
        let owner = origin.source_id.as_ref().map_or("", SourceId::as_str);
        let diagnostic = Diagnostic {
            id: DiagnosticId::new(format!(
                "{code}@{owner}:{}:{}",
                range.start().to_u32(),
                range.end().to_u32()
            )),
            code: DiagnosticCode::new(code),
            severity: Severity::Error,
            range,
            message: local_target_message(error).to_owned(),
            related: Vec::new(),
            fixes: Vec::new(),
        };
        Self {
            projected: ProjectedDiagnostic {
                diagnostic,
                origins: vec![origin],
                related: Vec::new(),
                fixes: Vec::new(),
            },
            target: Some(target.to_owned()),
        }
    }
}

pub(crate) fn local_target_error(
    outcome: &ProjectResourceOutcome,
    path: &Path,
) -> Option<FilesystemError> {
    match outcome {
        ProjectResourceOutcome::Present
        | ProjectResourceOutcome::Loaded { .. }
        | ProjectResourceOutcome::LoadedOmitted { .. } => None,
        ProjectResourceOutcome::Missing => Some(FilesystemError::Missing(path.to_owned())),
        ProjectResourceOutcome::Failed(ProjectResourceFailure::Limit(limit)) => Some(match limit {
            ProjectLimit::Files { limit } => FilesystemError::LimitExceeded { limit: *limit },
            ProjectLimit::ResourceBytes { .. }
            | ProjectLimit::ReadBytes { .. }
            | ProjectLimit::DirectoryEntries { .. }
            | ProjectLimit::ProcessingIterations { .. }
            | ProjectLimit::OutputBytes { .. } => FilesystemError::ReadLimitExceeded,
        }),
        ProjectResourceOutcome::Failed(
            ProjectResourceFailure::Unreadable(error) | ProjectResourceFailure::Rejected(error),
        ) => Some(error.filesystem().clone()),
    }
}

const fn local_target_message(error: &FilesystemError) -> &'static str {
    match error {
        FilesystemError::Missing(_) => "local target does not exist",
        FilesystemError::OutsideRoot(_) => "local target is outside the project root",
        FilesystemError::PathNotAbsolute(_) => "local target path is invalid",
        FilesystemError::NotFile(_) | FilesystemError::NotDirectory(_) => {
            "local target is not a regular file"
        }
        FilesystemError::PermissionDenied(_) => "local target cannot be read",
        FilesystemError::LimitExceeded { .. } => "local target inspection limit exceeded",
        FilesystemError::InvalidUtf8(_)
        | FilesystemError::Inspect { .. }
        | FilesystemError::Unverifiable(_)
        | FilesystemError::ResourceTooLarge(_)
        | FilesystemError::ReadLimitExceeded => "local target cannot be verified",
    }
}

/// Keep failed include reads (including byte limits) when existence checks succeed.
pub(crate) fn include_status<'a>(
    primary: &'a SourceId,
    projection: &'a adocweave_core::preprocess::AnalysisProjection,
    resources: &[crate::ProjectResourceResult],
) -> BTreeMap<(&'a SourceId, adocweave_core::text::TextRange), (bool, Option<FilesystemError>)> {
    let mut failures = BTreeMap::new();
    for resource in resources {
        if resource.kind == ProjectResourceKind::Include
            && let Some(at) = &resource.requested_at
            && let Some(error) = local_target_error(&resource.outcome, &resource.path)
        {
            failures.insert((&at.source_id, &resource.source_id), error);
        }
    }
    let mut directives = BTreeMap::new();
    for directive in &projection.directives {
        if directive.kind != adocweave_core::preprocess::DirectiveKind::Include {
            continue;
        }
        let owner = directive.source_id.as_ref().unwrap_or(primary);
        let error = directive
            .resource_source_id
            .as_ref()
            .and_then(|id| failures.get(&(owner, id)))
            .cloned();
        directives.insert((owner, directive.target_range), (directive.optional, error));
    }
    directives
}

// Match references by position in the unchanged projection, not by re-parsing
// path strings or resolving paths a second time. This state dies with the request.
#[derive(Default)]
pub(crate) struct Anchors {
    pub(crate) paths: BTreeMap<SourceId, Vec<(usize, PathBuf)>>,
    pub(crate) incomplete: BTreeSet<SourceId>,
}

impl Anchors {
    pub(crate) fn check(
        &self,
        targets: &mut [ProjectTargetResult],
        cancellation: &dyn CancellationCheck,
    ) -> Result<(), ProjectError> {
        if self.paths.is_empty() {
            return Ok(());
        }

        let mut documents = BTreeMap::new();
        for target in targets.iter() {
            if cancellation.is_cancelled() {
                return Err(ProjectError::Cancelled);
            }
            let Some(primary) = target
                .resources
                .iter()
                .find(|r| r.kind == ProjectResourceKind::Primary)
            else {
                continue;
            };
            let ids = match &target.analysis {
                Ok(ProjectAnalysis::Checked(document))
                    if !self.incomplete.contains(&target.source_id) =>
                {
                    Some(
                        document
                            .preprocessed
                            .analysis
                            .reference_targets()
                            .iter()
                            .map(|id| id.id.as_str())
                            .collect::<BTreeSet<_>>(),
                    )
                }
                _ => None,
            };
            documents.insert(primary.path.as_path(), ids);
        }
        let mut seen = BTreeSet::new();
        let mut problems = Vec::new();
        for (index, target) in targets.iter().enumerate() {
            let Some(paths) = self.paths.get(&target.source_id) else {
                continue;
            };
            let Ok(ProjectAnalysis::Checked(document)) = &target.analysis else {
                continue;
            };
            for (reference_index, file) in paths {
                if cancellation.is_cancelled() {
                    return Err(ProjectError::Cancelled);
                }
                let reference = &document.source_mapping.references[*reference_index];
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
                if anchor.is_empty()
                    || !seen.insert((
                        origin.source_id.as_ref(),
                        origin.range.text_range(),
                        file,
                        anchor,
                    ))
                {
                    continue;
                }
                let (code, severity, message) = match documents.get(file.as_path()) {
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
                problems.push((index, problem(reference, origin, code, severity, message)));
            }
        }
        for (index, projected) in problems {
            if let Ok(ProjectAnalysis::Checked(document)) = &mut targets[index].analysis {
                document.project_diagnostics.push(projected.into());
            }
        }
        Ok(())
    }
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
