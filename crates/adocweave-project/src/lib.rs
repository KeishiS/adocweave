//! Owned contracts for processing one project request.
//!
//! A [`ProjectRequest`] contains every selected target, caller-provided source,
//! configuration choice, verified [`ProjectAuthority`] and finite limits for
//! one run. The result owns analyses, dependency observations and safe watch
//! candidates. LSP revisions remain in the caller's job state and are not
//! echoed through this crate.
//!
//! A [`ProjectOutcome`] separates failures which invalidate the whole request
//! from [`ProjectTargetError`] values for one selected document. Successful
//! results may still contain [`ProjectWarning`] values when a bounded scan
//! returns the targets it found before reaching its limit.
//!
//! This crate defines no long-lived service or shared state. [`process`]
//! consumes one request, fixes each observed file result for that call and
//! returns all owned results before it finishes.

mod bundle;
mod checks;
mod config;
mod filesystem;
#[cfg(test)]
#[path = "../../../tools/generated.rs"]
mod generated;
mod process;
mod request_state;
mod selection;
pub mod slides;

use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use adocweave_core::output::diagnostics::LintRuleId;
use adocweave_core::output::formatter::FormatConfig;
use adocweave_core::output::html::RenderPolicy;
use adocweave_core::preprocess::PreprocessOptions;
use adocweave_core::preprocess::{
    AnalysisProjection, PreprocessError, PreprocessedAnalysis, ProcessingOptionsError,
    ProjectedDiagnostic, ProjectionError,
};
use adocweave_core::{Analysis, AnalysisOptions, ParseError, SourceId};
use adocweave_settings::ConfigError;
use config::LoadedProjectConfig;
use filesystem::{FilesystemAuthority, FilesystemError, RootAuthority};

pub use adocweave_settings::ConfigErrorCode as ProjectConfigErrorCode;
pub use adocweave_settings::project::{
    MathExtension, ProjectResourceLimits, TerminalColor, TerminalTheme,
};
pub use bundle::{
    BundleError, BundleFile, BundleManifest, BundleManifestFile, BundleMediaType, BundleSnapshot,
    ManagedBundleReader, open_managed_bundle, save_managed_bundle,
};
pub use config::{ProjectConfig, TerminalSettings};
pub use process::{process, resolve_config};

/// Resolves `path` against `root` without touching the filesystem.
///
/// A relative path is joined to `root`. `.` is dropped and `..` removes the preceding component.
/// A `..` that would leave the filesystem root is rejected instead of being clamped, so a caller
/// never receives a wider directory than the one it asked for.
pub fn absolute_path(root: &Path, path: &Path) -> Result<PathBuf, ProjectError> {
    selection::absolute_lexical(root, path).map_err(project_authority_error)
}

pub(crate) fn project_authority_error(error: FilesystemError) -> ProjectError {
    ProjectError::Authority(ProjectResourceError::from_filesystem(error))
}

pub(crate) fn project_config_error(
    path: PathBuf,
    source: &[u8],
    error: ConfigError,
) -> ProjectError {
    ProjectError::Config(ProjectConfigError::from_config(path, source, error))
}

pub(crate) fn project_target_read(error: FilesystemError) -> ProjectTargetError {
    ProjectTargetError::Read(ProjectResourceError::from_filesystem(error))
}

pub(crate) fn project_expansion_read(error: FilesystemError) -> ProjectExpansionError {
    ProjectExpansionError::Resource(ProjectResourceError::from_filesystem(error))
}

/// Fixed request ceiling applied before compiling or scanning glob selectors.
///
/// This is not part of [`ProjectLimits`]: accepting a request must itself stay
/// bounded before request-controlled filesystem and processing limits can be
/// applied.
pub(crate) const MAX_DISTINCT_GLOB_SELECTORS: usize = 256;

/// Fixed ceiling for the UTF-8 bytes in distinct authored glob patterns.
///
/// Duplicate patterns are counted once. Exceeding this ceiling is a target
/// selection error known before any glob is compiled or any directory is read.
pub(crate) const MAX_TOTAL_GLOB_PATTERN_BYTES: usize = 64 * 1024;

/// One owned request covering every target selected for a single run.
///
/// `authority` retains the opened project root and the maximum filesystem
/// scope. Paths read from configuration may narrow this scope but cannot widen
/// it. [`ProjectSource`] values replace primary/include bodies only; they never
/// replace configuration, stylesheets or local-target inspection.
///
/// A live caller which needs to compare returned observations after this
/// request must retain [`ProjectAuthority::observation_access`] before passing
/// the request to [`process`].
#[derive(Clone, Debug)]
pub struct ProjectRequest {
    pub targets: Vec<ProjectTarget>,
    /// In-memory sources available as primary documents or include overlays.
    pub sources: Vec<ProjectSource>,
    pub config: ProjectConfigSelection,
    pub overrides: ProjectConfigOverrides,
    /// Chooses which analyses, additional checks, resources and write access are needed.
    pub purpose: ProjectPurpose,
    pub authority: ProjectAuthority,
    pub limits: ProjectLimits,
}

/// Processing for one request. File settings can narrow the allowed resources.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectPurpose {
    /// Analyze only the expanded document (conversion, terminal or symbol output).
    Render { stylesheets: bool },
    /// Validate preprocessing but format the original text, never its includes.
    Format { write: bool },
    /// Report problems at the original locations. Fixes apply to the primary source.
    Check {
        fix: bool,
        slides: bool,
        xref_anchors: bool,
    },
    /// Render with diagnostics and dependency observations for live updates.
    Preview,
    /// Keep the primary analysis usable by editors even when expansion fails.
    Inspect {
        local_targets: bool,
        stylesheets: bool,
    },
}

impl ProjectPurpose {
    fn local_targets(self) -> bool {
        matches!(
            self,
            Self::Check { .. }
                | Self::Preview
                | Self::Inspect {
                    local_targets: true,
                    ..
                }
        )
    }

    fn stylesheets(self) -> bool {
        matches!(
            self,
            Self::Render { stylesheets: true }
                | Self::Preview
                | Self::Inspect {
                    stylesheets: true,
                    ..
                }
        )
    }

    fn can_write(self) -> bool {
        matches!(
            self,
            Self::Format { write: true } | Self::Check { fix: true, .. }
        )
    }
}

/// Verified filesystem authority for one project request.
///
/// Constructing this value opens the permitted roots. A project configuration
/// may narrow those roots, but cannot add authority later.
#[derive(Clone, Debug)]
pub struct ProjectAuthority {
    project_root: PathBuf,
    policy: FilesystemAuthority,
}

/// One regular binary resource acquired after the caller selected visible content.
#[derive(Clone, Debug)]
pub struct ProjectBinaryResource {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

impl ProjectBinaryResource {
    /// Content identity suitable for a generated filename without source metadata.
    pub fn sha256(&self) -> String {
        bundle::digest(&self.bytes)
    }
    /// Captures the exact acquired binary bytes for live preview observation.
    pub fn observation(&self) -> ProjectObservationCandidate {
        ProjectObservationCandidate {
            path: self.path.clone(),
            kind: ProjectObservationKind::BinaryContentsNoSymlinks,
            observation: ProjectResourceObservation::from_bytes(&self.bytes),
        }
    }
}

impl ProjectAuthority {
    /// Reads only explicitly selected resources inside the effective configured roots.
    /// Each path is fixed once, symbolic links are rejected, and the supplied
    /// remaining request budgets apply to both individual and combined bytes.
    /// Append observations as paths are read, including the repair candidate
    /// of a failed read. Preview retains these even when the batch fails.
    pub fn read_binary_resources(
        &self,
        resource_roots: &[PathBuf],
        paths: &[PathBuf],
        limits: ProjectResourceLimits,
        cancellation: &dyn adocweave_core::CancellationCheck,
        observations: &mut Vec<ProjectObservationCandidate>,
    ) -> Result<Vec<ProjectBinaryResource>, ProjectError> {
        let paths = paths.iter().collect::<std::collections::BTreeSet<_>>();
        if paths.len() > limits.max_files {
            return Err(ProjectError::Limit(ProjectLimit::Files {
                limit: limits.max_files,
            }));
        }
        let selected_roots = paths
            .iter()
            .map(|path| {
                resource_roots
                    .iter()
                    .filter(|root| path.starts_with(root))
                    .max_by_key(|root| root.components().count())
                    .ok_or_else(|| {
                        project_authority_error(FilesystemError::OutsideRoot((*path).clone()))
                    })
            })
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        let mut roots = Vec::new();
        for root in selected_roots {
            let authority = self.policy.authority_for_path(root).ok_or_else(|| {
                project_authority_error(FilesystemError::OutsideRoot(root.clone()))
            })?;
            let opened = authority.derive_confined_directory(root).map_err(|error| {
                if !matches!(&error, FilesystemError::Missing(_)) {
                    return project_authority_error(error);
                }
                // A newly created, authorized directory must wake preview even
                // when generation failed before the first file was opened.
                let candidate = ProjectObservationCandidate {
                    path: root.clone(),
                    kind: ProjectObservationKind::Existence,
                    observation: ProjectResourceObservation::missing(),
                };
                observations.push(candidate.clone());
                project_authority_error(error).with_repair_candidate(candidate)
            })?;
            roots.push(opened);
        }
        let mut total = 0u64;
        let mut result = Vec::new();
        for path in paths {
            if cancellation.is_cancelled() {
                return Err(ProjectError::Cancelled);
            }
            let authority = roots
                .iter()
                .filter(|root| path.starts_with(root.root()))
                .max_by_key(|root| root.root().components().count())
                .ok_or_else(|| {
                    project_authority_error(FilesystemError::OutsideRoot(path.clone()))
                })?;
            let bytes = authority
                .read_binary(
                    path,
                    limits
                        .max_resource_bytes
                        .min(limits.max_total_bytes.saturating_sub(total)),
                )
                .map_err(|error| {
                    let observation = if matches!(&error, FilesystemError::Missing(_)) {
                        ProjectResourceObservation::missing()
                    } else {
                        ProjectResourceObservation::unavailable()
                    };
                    let candidate = ProjectObservationCandidate {
                        path: path.clone(),
                        kind: ProjectObservationKind::BinaryContentsNoSymlinks,
                        observation,
                    };
                    observations.push(candidate.clone());
                    project_authority_error(error).with_repair_candidate(candidate)
                })?;
            total += bytes.len() as u64;
            let resource = ProjectBinaryResource {
                path: path.clone(),
                bytes,
            };
            observations.push(resource.observation());
            result.push(resource);
        }
        Ok(result)
    }
    /// Opens `roots` and verifies that `project_root` is inside one of them.
    pub fn open(
        project_root: impl Into<PathBuf>,
        roots: impl IntoIterator<Item = PathBuf>,
    ) -> Result<Self, ProjectResourceError> {
        let project_root = project_root.into();
        if !project_root.is_absolute() {
            return Err(ProjectResourceError::from_filesystem(
                FilesystemError::PathNotAbsolute(project_root),
            ));
        }
        let mut policy =
            FilesystemAuthority::open(roots).map_err(ProjectResourceError::from_filesystem)?;
        let project_root = project_root.canonicalize().map_err(|error| {
            ProjectResourceError::from_filesystem(FilesystemError::Inspect {
                path: project_root.clone(),
                source: error.to_string(),
            })
        })?;
        let anchor = policy
            .authority_for_path(&project_root)
            .map(|value| value.root().to_owned());
        let Some(anchor) = anchor else {
            return Err(ProjectResourceError::from_filesystem(
                FilesystemError::OutsideRoot(project_root),
            ));
        };
        if anchor != project_root {
            policy
                .derive(&anchor, [project_root.clone()])
                .map_err(ProjectResourceError::from_filesystem)?;
        }
        Ok(Self {
            project_root,
            policy,
        })
    }

    /// Returns the trusted project boundary.
    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Clones the already opened filesystem authority for caller-owned change
    /// observation. The clone retains the same directory handles and does not
    /// widen the permitted roots.
    pub fn observation_access(&self) -> ProjectObservationAccess {
        ProjectObservationAccess {
            policy: self.policy.clone(),
            limits: ProjectResourceLimits::default(),
        }
    }

    pub(crate) fn into_parts(self) -> (PathBuf, FilesystemAuthority) {
        (self.project_root, self.policy)
    }
}

/// Retained filesystem access for caller-owned change observation.
#[derive(Clone, Debug)]
pub struct ProjectObservationAccess {
    policy: FilesystemAuthority,
    limits: ProjectResourceLimits,
}

impl ProjectObservationAccess {
    /// Starts one observation pass with one budget shared by every resource.
    pub fn observer(&self) -> ProjectObserver {
        ProjectObserver {
            policy: self.policy.clone(),
            remaining_files: self.limits.max_files,
            remaining_bytes: self.limits.max_total_bytes,
            max_resource_bytes: self.limits.max_resource_bytes,
        }
    }
}

/// Type of state needed to detect a later project resource change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectObservationKind {
    Contents,
    ContentsNoSymlinks,
    BinaryContentsNoSymlinks,
    Existence,
}

/// One bounded caller-owned observation pass.
pub struct ProjectObserver {
    policy: FilesystemAuthority,
    remaining_files: usize,
    remaining_bytes: u64,
    max_resource_bytes: u64,
}

impl ProjectObserver {
    /// Observes one path without granting access beyond the retained authority.
    pub fn observe(
        &mut self,
        path: &Path,
        kind: ProjectObservationKind,
    ) -> ProjectResourceObservation {
        if self.remaining_files == 0 {
            return ProjectResourceObservation::unavailable();
        }
        self.remaining_files -= 1;
        match kind {
            ProjectObservationKind::BinaryContentsNoSymlinks => {
                let max_bytes = self.max_resource_bytes.min(self.remaining_bytes);
                self.policy.authority_for_path(path).map_or_else(
                    ProjectResourceObservation::unavailable,
                    |policy| match policy.read_binary(path, max_bytes) {
                        Ok(bytes) => {
                            self.remaining_bytes =
                                self.remaining_bytes.saturating_sub(bytes.len() as u64);
                            ProjectResourceObservation::from_bytes(&bytes)
                        }
                        Err(FilesystemError::Missing(_)) => ProjectResourceObservation::missing(),
                        Err(_) => {
                            self.remaining_bytes = self.remaining_bytes.saturating_sub(max_bytes);
                            ProjectResourceObservation::unavailable()
                        }
                    },
                )
            }
            ProjectObservationKind::Existence => self.policy.authority_for_path(path).map_or(
                ProjectResourceObservation::unavailable(),
                |policy| match policy.inspect_candidate_no_symlinks(path) {
                    Ok(_) => ProjectResourceObservation::present(),
                    Err(FilesystemError::Missing(_)) => ProjectResourceObservation::missing(),
                    Err(_) => ProjectResourceObservation::unavailable(),
                },
            ),
            ProjectObservationKind::Contents | ProjectObservationKind::ContentsNoSymlinks => {
                let max_bytes = self.max_resource_bytes.min(self.remaining_bytes);
                if max_bytes == 0 {
                    return ProjectResourceObservation::unavailable();
                }
                let read = self.policy.read_utf8(
                    path,
                    max_bytes,
                    kind == ProjectObservationKind::ContentsNoSymlinks,
                );
                self.remaining_bytes = self.remaining_bytes.saturating_sub(read.observed_bytes);
                match read.outcome {
                    Ok(source) => {
                        ProjectResourceObservation::from_bytes(source.source().as_bytes())
                    }
                    Err(FilesystemError::Missing(_)) => ProjectResourceObservation::missing(),
                    Err(_) => ProjectResourceObservation::unavailable(),
                }
            }
        }
    }
}

/// A target selector independent of command-line argument types.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectTarget {
    /// One source supplied in [`ProjectRequest::sources`].
    Source(SourceId),
    /// One authored file path.
    Path(PathBuf),
    /// One authored file path which must not contain symbolic links.
    PathNoSymlinks(PathBuf),
    /// Every supported document selected below one directory.
    Directory(PathBuf),
    /// Files selected by one authored glob pattern.
    Glob(String),
}

/// One fixed in-memory source and its include-resolution path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectSource {
    pub source_id: SourceId,
    /// File replaced by this source, or `None` for standard input.
    pub path: Option<PathBuf>,
    /// Directory used to resolve relative includes.
    pub base: PathBuf,
    pub source: Arc<str>,
}

impl ProjectSource {
    pub fn new(source_id: SourceId, path: PathBuf, source: impl Into<Arc<str>>) -> Self {
        let base = path.parent().map(Path::to_owned).unwrap_or_default();
        Self {
            source_id,
            path: Some(path),
            base,
            source: source.into(),
        }
    }

    /// Creates a pathless source such as standard input.
    pub fn memory(source_id: SourceId, base: PathBuf, source: impl Into<Arc<str>>) -> Self {
        Self {
            source_id,
            path: None,
            base,
            source: source.into(),
        }
    }
}

/// How a request selects its project configuration.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ProjectConfigSelection {
    /// Searches from each target towards [`ProjectAuthority::project_root`].
    #[default]
    Discover,
    /// Uses one explicitly selected project file.
    Explicit(PathBuf),
    /// Uses built-in defaults without loading a project file.
    Disabled,
}

/// Request-local changes applied after resolving project configuration.
///
/// `None` preserves the configured value. This type contains only settings
/// which currently have a caller-level override; it is not a second project
/// configuration schema.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectConfigOverrides {
    pub include: Option<bool>,
    /// Lint rules enabled for this request in addition to project settings.
    pub enable_lint_rules: Vec<LintRuleId>,
    /// Include roots which replace project settings for this request.
    pub resource_roots: Option<Vec<PathBuf>>,
    /// Local-target root which enables local-target checks for this request.
    pub local_target_project_root: Option<PathBuf>,
    /// Additional stylesheet files resolved from the project root and observed
    /// under the same budgets as configured stylesheets.
    pub stylesheet_files: Vec<PathBuf>,
}

/// Hard ceilings shared by every target and physical acquisition in one request.
///
/// Include depth, include count and parser limits remain part of the resolved
/// project configuration. Configured resource limits are narrower budgets
/// shared by targets which resolve the same configuration snapshot; they do
/// not replace these request-wide ceilings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectLimits {
    pub resources: ProjectResourceLimits,
    pub max_directory_entries: u64,
    pub max_processing_iterations: u32,
    /// Maximum UTF-8 bytes retained in returned expanded documents and loaded
    /// resource bodies. Rendered products added by later stages have their own
    /// output accounting and are not charged here.
    pub max_output_bytes: u32,
}

impl Default for ProjectLimits {
    fn default() -> Self {
        let configured = ProjectResourceLimits::default();
        Self {
            // A request can span several independently configured projects.
            // Keep the request-wide ceiling above the per-project default so
            // each resolved configuration remains the practical limit.
            resources: ProjectResourceLimits {
                max_files: configured.max_files.saturating_mul(10),
                max_total_bytes: configured.max_total_bytes,
                max_resource_bytes: configured.max_resource_bytes,
            },
            max_directory_entries: 100_000,
            max_processing_iterations: 100_000,
            max_output_bytes: adocweave_core::OutputLimits::default().max_output_bytes,
        }
    }
}

/// Result of attempting one complete project request.
///
/// An error means the request could not establish a safe common basis, such as
/// valid configuration or filesystem authority. Errors isolated to one target
/// are stored in [`ProjectTargetResult::analysis`] instead.
pub type ProjectOutcome = Result<ProjectResult, ProjectError>;

/// Owned results and accounting for one completed request.
#[derive(Debug)]
pub struct ProjectResult {
    /// Results in the stable target order established by project processing.
    pub targets: Vec<ProjectTargetResult>,
    /// Request-wide configuration discovery observations, including missing
    /// candidates that are safe to watch.
    pub resources: Vec<ProjectResourceResult>,
    /// Recoverable request-wide conditions which leave partial results usable.
    pub warnings: Vec<ProjectWarning>,
    /// Resource use shared by all targets in this request.
    pub usage: ProjectUsage,
}

/// Request which resolves configuration without selecting or analyzing a document.
#[derive(Debug)]
pub struct ProjectConfigRequest {
    pub authority: ProjectAuthority,
    pub search_from: PathBuf,
    pub search_from_is_directory: bool,
    pub config: ProjectConfigSelection,
    pub overrides: ProjectConfigOverrides,
    pub limits: ProjectLimits,
}

/// Configuration-only result with the observations needed for invalidation.
#[derive(Debug)]
pub struct ProjectConfigResult {
    pub config: Arc<ProjectConfigSnapshot>,
    pub resources: Vec<ProjectResourceResult>,
    pub warnings: Vec<ProjectWarning>,
    pub usage: ProjectUsage,
}

/// Result for one concrete document selected from the request.
#[derive(Debug)]
pub struct ProjectTargetResult {
    pub source_id: SourceId,
    /// Filesystem path for file-backed input, or `None` for a source supplied
    /// directly by the caller.
    pub path: Option<PathBuf>,
    /// Original main-document text when it fits the result limit.
    pub source: Option<Arc<str>>,
    /// Complete replacement text after safe fixes, when the source changed.
    pub replacement_source: Option<Arc<str>>,
    /// Authority retained from the successful primary read for a later safe
    /// replacement. In-memory inputs and failed reads do not provide it.
    pub write: Option<ProjectWriteCapability>,
    /// Effective configuration and its optional source identity.
    pub config: Arc<ProjectConfigSnapshot>,
    /// Files read or inspected on behalf of this target.
    pub resources: Vec<ProjectResourceResult>,
    /// The requested result, or a failure confined to this target.
    pub analysis: Result<ProjectAnalysis, ProjectTargetError>,
}

/// Opaque authority for replacing one file observed by project processing.
#[derive(Debug)]
pub struct ProjectWriteCapability {
    path: PathBuf,
    policy: RootAuthority,
    original: Arc<str>,
}

impl ProjectWriteCapability {
    pub(crate) fn new(path: PathBuf, policy: RootAuthority, original: Arc<str>) -> Self {
        Self {
            path,
            policy,
            original,
        }
    }

    /// Returns the file path bound to this capability.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns whether the file still has the contents observed by processing.
    pub fn contents_match(&self) -> Result<bool, ProjectResourceError> {
        self.policy
            .candidate_contents_match(&self.path, self.original.as_bytes())
            .map_err(ProjectResourceError::from_filesystem)
    }

    /// Rechecks and replaces the observed file, consuming the capability.
    ///
    /// `Ok(false)` means that the file changed after project processing and was
    /// not replaced.
    pub fn replace_after_recheck(self, replacement: &[u8]) -> Result<bool, ProjectResourceError> {
        self.policy
            .replace_candidate_after_recheck(&self.path, self.original.as_bytes(), replacement)
            .map_err(ProjectResourceError::from_filesystem)
    }
}

/// The result shape is determined by [`ProjectRequest::purpose`].
#[derive(Debug)]
pub enum ProjectAnalysis {
    /// Expanded document for rendering. No editor projection is constructed.
    Render(Box<PreprocessedAnalysis>),
    /// Original source used by the formatter after validating its includes.
    Format(Box<Analysis>),
    /// Expanded document and diagnostics for check and preview.
    Checked(Box<ProjectExpandedAnalysis>),
    /// The editor keeps its primary analysis even if an include failed.
    Inspected {
        primary: Box<Analysis>,
        expanded: Result<Box<ProjectExpandedAnalysis>, ProjectExpansionError>,
    },
}

impl ProjectAnalysis {
    /// The preprocessed input available to renderers and other read-only consumers.
    pub fn preprocessed(&self) -> Option<&PreprocessedAnalysis> {
        match self {
            Self::Render(input) => Some(input),
            Self::Format(_) => None,
            Self::Checked(input) => Some(&input.preprocessed),
            Self::Inspected { expanded, .. } => {
                expanded.as_ref().ok().map(|input| &input.preprocessed)
            }
        }
    }
}

/// An expanded document with its original source locations and project checks.
#[derive(Debug)]
pub struct ProjectExpandedAnalysis {
    pub preprocessed: PreprocessedAnalysis,
    pub source_mapping: AnalysisProjection,
    /// Project-level checks, separate from syntax so editors can retain primary diagnostics.
    pub project_diagnostics: Vec<ProjectDiagnostic>,
}

/// A project diagnostic with original source locations and an optional local file target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectDiagnostic {
    pub projected: ProjectedDiagnostic,
    pub target: Option<String>,
}

impl ProjectExpandedAnalysis {
    /// Includes source diagnostics, structural checks and local-target failures.
    pub fn diagnostics(&self) -> impl Iterator<Item = (&ProjectedDiagnostic, Option<&str>)> {
        self.source_mapping
            .diagnostics
            .iter()
            .map(|item| (item, None))
            .chain(
                self.project_diagnostics
                    .iter()
                    .map(|item| (&item.projected, item.target.as_deref())),
            )
    }
}

/// Why one filesystem resource was acquired.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectResourceKind {
    Config,
    Primary,
    Include,
    Stylesheet,
    LocalTarget,
}

/// Source location which requested one project resource.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProjectSourceLocation {
    pub source_id: SourceId,
    /// Source range of the request when the resource came from authored text.
    pub range: Option<adocweave_core::text::TextRange>,
}

/// One fixed filesystem observation made during a request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectResourceResult {
    pub source_id: SourceId,
    pub path: PathBuf,
    /// Authored or discovered path before filesystem resolution.
    pub requested_path: PathBuf,
    pub kind: ProjectResourceKind,
    pub origin: ProjectResourceOrigin,
    /// Source location which requested this resource, including each include edge.
    pub requested_at: Option<ProjectSourceLocation>,
    /// Safely repeatable observation made during this request.
    ///
    /// The path, observation method and acquired state are kept together so a
    /// live caller does not need to infer how to detect a later change.
    pub observation: Option<ProjectObservationCandidate>,
    pub outcome: ProjectResourceOutcome,
}

/// Comparable state observed while acquiring one project resource.
///
/// Live callers can compare a later filesystem observation with this value
/// without rereading a resource between acquisition and result publication.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectResourceObservation {
    state: ProjectResourceObservationState,
    len: u64,
    content_hash: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProjectResourceObservationState {
    Content,
    Present,
    Missing,
    Unavailable,
}

impl ProjectResourceObservation {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self {
            state: ProjectResourceObservationState::Content,
            len: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            content_hash: hasher.finish(),
        }
    }

    pub const fn present() -> Self {
        Self {
            state: ProjectResourceObservationState::Present,
            len: 0,
            content_hash: 0,
        }
    }

    pub const fn missing() -> Self {
        Self {
            state: ProjectResourceObservationState::Missing,
            len: 0,
            content_hash: 0,
        }
    }

    pub const fn unavailable() -> Self {
        Self {
            state: ProjectResourceObservationState::Unavailable,
            len: 0,
            content_hash: 0,
        }
    }

    pub(crate) fn from_outcome(outcome: &ProjectResourceOutcome) -> Self {
        match outcome {
            ProjectResourceOutcome::Loaded { source } => Self::from_bytes(source.as_bytes()),
            ProjectResourceOutcome::Present => Self::present(),
            ProjectResourceOutcome::Missing => Self::missing(),
            ProjectResourceOutcome::Failed(_) | ProjectResourceOutcome::LoadedOmitted { .. } => {
                Self::unavailable()
            }
        }
    }
}

/// Origin of a fixed resource value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectResourceOrigin {
    Filesystem,
    Input,
}

/// Content or failure retained for one logical resource until the request ends.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectResourceOutcome {
    Loaded {
        source: Arc<str>,
    },
    /// Acquisition succeeded, but returning the body would exceed the result limit.
    LoadedOmitted {
        limit: ProjectLimit,
    },
    Present,
    Missing,
    Failed(ProjectResourceFailure),
}

/// A resource failure which callers can classify without parsing text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectResourceFailure {
    Unreadable(ProjectResourceError),
    Rejected(ProjectResourceError),
    Limit(ProjectLimit),
}

impl fmt::Display for ProjectResourceFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) | Self::Rejected(error) => error.fmt(formatter),
            Self::Limit(limit) => limit.fmt(formatter),
        }
    }
}

/// Resource use accumulated over one request.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ProjectUsage {
    pub read_operations: u64,
    pub read_bytes: u64,
    pub directory_operations: u64,
    pub directory_entries: u64,
    pub processing_iterations: u32,
    /// Expanded document and loaded resource bytes retained in this result.
    pub output_bytes: u64,
}

/// A safety ceiling reached while processing a request or target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectLimit {
    Files {
        limit: usize,
    },
    /// Maximum bytes accepted from one resource body.
    ResourceBytes {
        limit: u64,
    },
    /// Aggregate bytes read across a request or configuration scope.
    ReadBytes {
        limit: u64,
    },
    DirectoryEntries {
        limit: u64,
    },
    ProcessingIterations {
        limit: u32,
    },
    OutputBytes {
        limit: u32,
    },
}

impl fmt::Display for ProjectLimit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Files { limit } => write!(formatter, "project file limit exceeded: {limit}"),
            Self::ResourceBytes { limit } => {
                write!(formatter, "project resource byte limit exceeded: {limit}")
            }
            Self::ReadBytes { limit } => {
                write!(formatter, "project read byte limit exceeded: {limit}")
            }
            Self::DirectoryEntries { limit } => {
                write!(formatter, "project directory entry limit exceeded: {limit}")
            }
            Self::ProcessingIterations { limit } => {
                write!(
                    formatter,
                    "project processing iteration limit exceeded: {limit}"
                )
            }
            Self::OutputBytes { limit } => {
                write!(formatter, "project output byte limit exceeded: {limit}")
            }
        }
    }
}

impl std::error::Error for ProjectLimit {}

/// A recoverable condition which leaves safely collected target results usable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectWarning {
    /// Directory scanning stopped at its shared entry limit.
    ScanTruncated { limit: u64 },
    /// A related resource could not be represented or acquired safely.
    Resource {
        path: PathBuf,
        kind: ProjectResourceKind,
        failure: ProjectResourceFailure,
    },
    /// A local reference could not be mapped to a verifiable source position.
    LocalTargetMapping { message: String },
}

/// A target selection failure known before reading a selected document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TargetSelectionError {
    InvalidGlob {
        pattern: String,
    },
    /// Too many distinct patterns were supplied for one bounded request.
    TooManyGlobs {
        limit: usize,
    },
    /// Distinct authored patterns exceeded their fixed aggregate size.
    GlobPatternBytes {
        limit: usize,
    },
}

impl fmt::Display for TargetSelectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGlob { pattern } => write!(formatter, "invalid target glob: {pattern}"),
            Self::TooManyGlobs { limit } => {
                write!(formatter, "distinct glob selector limit exceeded: {limit}")
            }
            Self::GlobPatternBytes { limit } => {
                write!(formatter, "glob pattern byte limit exceeded: {limit}")
            }
        }
    }
}

impl std::error::Error for TargetSelectionError {}

/// Failure which prevents a coherent result for the entire request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectError {
    Config(ProjectConfigError),
    TargetSelection(TargetSelectionError),
    Authority(ProjectResourceError),
    /// The caller cancelled the request before it completed.
    Cancelled,
    InvalidInput(ProjectInputError),
    Limit(ProjectLimit),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => error.fmt(formatter),
            Self::TargetSelection(error) => error.fmt(formatter),
            Self::Authority(error) => error.fmt(formatter),
            Self::Limit(error) => error.fmt(formatter),
            Self::Cancelled => formatter.write_str("project processing cancelled"),
            Self::InvalidInput(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::TargetSelection(error) => Some(error),
            Self::Authority(error) => Some(error),
            Self::Limit(error) => Some(error),
            Self::Cancelled => None,
            Self::InvalidInput(error) => Some(error),
        }
    }
}

impl ProjectError {
    /// Returns state safely observed during this request whose later change
    /// may repair the error. Live callers must have retained observation access
    /// from the request authority before calling [`process`].
    pub fn repair_candidate(&self) -> Option<&ProjectObservationCandidate> {
        match self {
            Self::Config(error) => Some(error.repair_candidate.as_ref()),
            Self::Authority(error) => error.repair_candidate.as_deref(),
            Self::TargetSelection(_) | Self::Cancelled | Self::InvalidInput(_) | Self::Limit(_) => {
                None
            }
        }
    }

    pub(crate) fn with_repair_candidate(mut self, candidate: ProjectObservationCandidate) -> Self {
        if let Self::Authority(error) = &mut self {
            error.repair_candidate = Some(Box::new(candidate));
        }
        self
    }
}

/// One safely acquired state which a live caller may observe again.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectObservationCandidate {
    pub path: PathBuf,
    pub kind: ProjectObservationKind,
    pub observation: ProjectResourceObservation,
}

/// Caller-owned request values are internally inconsistent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectInputError {
    pub code: &'static str,
    message: String,
}

impl ProjectInputError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ProjectInputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ProjectInputError {}

/// Failure confined to one selected document.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectTargetError {
    Expansion(ProjectExpansionError),
    Read(ProjectResourceError),
    Parse(ProjectParseError),
    /// Safe edits selected from one source overlap or otherwise conflict.
    EditConflict(String),
    /// The result is incomplete and must not be presented as fully analyzed.
    Incomplete(ProjectLimit),
}

/// Failure after the primary source was read and analyzed successfully.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectExpansionError {
    Resource(ProjectResourceError),
    Options(ProcessingOptionsError),
    Preprocess(PreprocessError),
    Parse(ProjectParseError),
    Projection(ProjectionError),
    /// The expanded result is incomplete and must not be presented as complete.
    Incomplete(ProjectLimit),
}

/// Non-cancellation failure while parsing one source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProjectParseError {
    LimitExceeded {
        resource: &'static str,
        limit: u32,
        actual: u64,
    },
    Position(adocweave_core::text::PositionError),
    UnsupportedSyntax,
    InternalInvariant,
}

impl ProjectParseError {
    pub(crate) fn from_parse(error: ParseError) -> Option<Self> {
        match error {
            ParseError::LimitExceeded {
                resource,
                limit,
                actual,
            } => Some(Self::LimitExceeded {
                resource,
                limit,
                actual,
            }),
            ParseError::Position(error) => Some(Self::Position(error)),
            ParseError::UnsupportedSyntax => Some(Self::UnsupportedSyntax),
            ParseError::InternalInvariant => Some(Self::InternalInvariant),
            ParseError::Cancelled => None,
        }
    }
}

/// Failure while reading or validating project configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectConfigError {
    pub code: ProjectConfigErrorCode,
    /// Configuration file which produced this error.
    pub path: PathBuf,
    pub field: Option<String>,
    repair_candidate: Box<ProjectObservationCandidate>,
    message: String,
}

impl ProjectConfigError {
    fn from_config(path: PathBuf, source: &[u8], error: ConfigError) -> Self {
        Self {
            code: error.code,
            path: path.clone(),
            field: error.field.clone(),
            repair_candidate: Box::new(ProjectObservationCandidate {
                path,
                kind: ProjectObservationKind::ContentsNoSymlinks,
                observation: ProjectResourceObservation::from_bytes(source),
            }),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for ProjectConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ProjectConfigError {}

/// Stable category for a project resource failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectResourceErrorCode {
    Missing,
    PermissionDenied,
    InvalidUtf8,
    OutsideAuthority,
    InvalidPath,
    ReadFailed,
    Limit,
    Unverifiable,
}

/// Project-owned resource failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectResourceError {
    pub code: ProjectResourceErrorCode,
    pub path: Option<PathBuf>,
    message: String,
    source: FilesystemError,
    repair_candidate: Option<Box<ProjectObservationCandidate>>,
}

impl ProjectResourceError {
    pub(crate) fn from_filesystem(error: FilesystemError) -> Self {
        let (code, path) = match &error {
            FilesystemError::Missing(path) => {
                (ProjectResourceErrorCode::Missing, Some(path.clone()))
            }
            FilesystemError::PermissionDenied(path) => (
                ProjectResourceErrorCode::PermissionDenied,
                Some(path.clone()),
            ),
            FilesystemError::InvalidUtf8(path) => {
                (ProjectResourceErrorCode::InvalidUtf8, Some(path.clone()))
            }
            FilesystemError::OutsideRoot(path) => (
                ProjectResourceErrorCode::OutsideAuthority,
                Some(path.clone()),
            ),
            FilesystemError::PathNotAbsolute(path) => {
                (ProjectResourceErrorCode::InvalidPath, Some(path.clone()))
            }
            FilesystemError::Inspect { path, .. }
            | FilesystemError::NotFile(path)
            | FilesystemError::NotDirectory(path) => {
                (ProjectResourceErrorCode::ReadFailed, Some(path.clone()))
            }
            FilesystemError::LimitExceeded { .. }
            | FilesystemError::ReadLimitExceeded
            | FilesystemError::ResourceTooLarge(_) => (ProjectResourceErrorCode::Limit, None),
            FilesystemError::Unverifiable(_) => (ProjectResourceErrorCode::Unverifiable, None),
        };
        Self {
            code,
            path,
            message: error.to_string(),
            source: error,
            repair_candidate: None,
        }
    }

    pub(crate) fn filesystem(&self) -> &FilesystemError {
        &self.source
    }
}

impl fmt::Display for ProjectResourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ProjectResourceError {}

impl ProjectConfig {
    /// Returns the effective portable settings, excluding native paths and attributes.
    pub fn effective_settings(&self) -> adocweave_settings::Settings {
        adocweave_settings::Settings::effective(&self.analysis, &self.html.policy)
    }
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }
    pub fn analysis(&self) -> &AnalysisOptions {
        &self.analysis
    }
    pub fn preprocess(&self) -> &PreprocessOptions {
        &self.preprocess
    }
    pub fn include_enabled(&self) -> bool {
        self.resources.include
    }
    pub fn resource_roots(&self) -> &[PathBuf] {
        &self.resources.roots
    }
    pub fn resource_limits(&self) -> ProjectResourceLimits {
        self.resources.limits
    }
    pub fn local_targets_enabled(&self) -> bool {
        self.local_targets.enabled
    }
    pub fn local_target_root(&self) -> Option<&Path> {
        self.local_targets.project_root.as_deref()
    }
    pub fn format(&self) -> &FormatConfig {
        &self.format
    }
    pub fn format_newline_explicit(&self) -> bool {
        self.format_newline_explicit
    }
    pub fn format_final_newline_explicit(&self) -> bool {
        self.format_final_newline_explicit
    }
    pub fn html_policy(&self) -> &RenderPolicy {
        &self.html.policy
    }
    pub fn stylesheet_files(&self) -> &[PathBuf] {
        &self.html.stylesheet_files
    }
    pub fn stylesheet_urls(&self) -> &[String] {
        &self.html.stylesheet_urls
    }
    /// Returns the additional bundled TeX extensions in deterministic order.
    pub fn math_extensions(&self) -> &[MathExtension] {
        &self.math_extensions
    }
    pub fn terminal(&self) -> &TerminalSettings {
        &self.terminal
    }
}

/// Content-addressed effective configuration for one project scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectConfigSnapshot {
    pub source_id: Option<SourceId>,
    pub path: Option<PathBuf>,
    pub content_sha256: Option<[u8; 32]>,
    pub config: ProjectConfig,
}

impl ProjectConfigSnapshot {
    pub(crate) fn from_loaded(
        snapshot: Option<&LoadedProjectConfig>,
        config: &ProjectConfig,
        source_id: Option<SourceId>,
    ) -> Self {
        Self {
            source_id,
            path: snapshot.map(|value| value.path.clone()),
            content_sha256: snapshot.map(|value| value.content_sha256),
            config: config.clone(),
        }
    }
}

impl fmt::Display for ProjectTargetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => error.fmt(formatter),
            Self::Parse(error) => error.fmt(formatter),
            Self::EditConflict(message) => formatter.write_str(message),
            Self::Expansion(error) => error.fmt(formatter),
            Self::Incomplete(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ProjectTargetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::Parse(error) => Some(error),
            Self::EditConflict(_) => None,
            Self::Expansion(error) => Some(error),
            Self::Incomplete(error) => Some(error),
        }
    }
}

impl fmt::Display for ProjectParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LimitExceeded {
                resource,
                limit,
                actual,
            } => write!(
                formatter,
                "{resource} limit exceeded (limit {limit}, actual {actual})"
            ),
            Self::Position(error) => error.fmt(formatter),
            Self::UnsupportedSyntax => {
                formatter.write_str("unsupported syntax is forbidden in strict mode")
            }
            Self::InternalInvariant => formatter.write_str("internal parsing invariant failed"),
        }
    }
}

impl std::error::Error for ProjectParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Position(error) => Some(error),
            Self::LimitExceeded { .. } | Self::UnsupportedSyntax | Self::InternalInvariant => None,
        }
    }
}

impl fmt::Display for ProjectExpansionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resource(error) => error.fmt(formatter),
            Self::Options(error) => error.fmt(formatter),
            Self::Preprocess(error) => error.fmt(formatter),
            Self::Parse(error) => error.fmt(formatter),
            Self::Projection(error) => error.fmt(formatter),
            Self::Incomplete(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ProjectExpansionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Resource(error) => Some(error),
            Self::Options(error) => Some(error),
            Self::Preprocess(error) => Some(error),
            Self::Parse(error) => Some(error),
            Self::Projection(error) => Some(error),
            Self::Incomplete(error) => Some(error),
        }
    }
}
