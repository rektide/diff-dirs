use std::error::Error;
use std::fmt;
use std::io;
use std::ops::AddAssign;
use std::path::{Path, PathBuf};

use diff_dirs_tree_compare::{LaneError, LaneOutcome};
use diff_dirs_tree_inspect::Error as InspectError;
use serde::{Deserialize, Serialize};

use crate::stream::{
    EffectError, EffectErrorKind, FailureDisposition, FailureSide, StreamLaneReport,
};

/// Explicit per-regular-file policy. Symlinks are always recreated literally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyPolicy {
    Copy,
    ReflinkRequired,
    ReflinkOrCopy,
}

/// Completed operations on visible target entries, including partial subtrees.
/// Replacements count an installed leaf, not an additional removal of the old
/// leaf. Byte counts are logical bytes, not physical I/O or allocated extents.
/// Failed preparations/temporary artifacts are not completed installations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub files_copied: u64,
    pub files_reflinked: u64,
    pub bytes_copied: u64,
    pub bytes_reflinked: u64,
    pub symlinks_created: u64,
    pub directories_created: u64,
    pub files_removed: u64,
    pub symlinks_removed: u64,
    pub directories_removed: u64,
    /// Successful directory chmod calls, including temporary relaxation and
    /// restoration. File metadata is part of its installed-leaf operation.
    pub directory_permissions_set: u64,
}

impl AddAssign for Progress {
    fn add_assign(&mut self, rhs: Self) {
        self.files_copied += rhs.files_copied;
        self.files_reflinked += rhs.files_reflinked;
        self.bytes_copied += rhs.bytes_copied;
        self.bytes_reflinked += rhs.bytes_reflinked;
        self.symlinks_created += rhs.symlinks_created;
        self.directories_created += rhs.directories_created;
        self.files_removed += rhs.files_removed;
        self.symlinks_removed += rhs.symlinks_removed;
        self.directories_removed += rhs.directories_removed;
        self.directory_permissions_set += rhs.directory_permissions_set;
    }
}

/// Three distinct results of a declared operation: pre-application comparison,
/// policy completion, and actual completed filesystem work. Successful scoped
/// reconciliation may retain target extras and never certifies full-root equality.
/// No retained/processed per-file catalog is built. See [`crate::stream::SyncStream`].
#[derive(Debug)]
pub struct Report {
    /// Finalized immediate namespace actions encountered by application,
    /// including recursive batches. Not completed work; collisions are coupled.
    /// Conditional routing creation is counted only once descendant work needs
    /// that container; immediate observed plans still count its potential action.
    pub planned: u64,
    /// Visible completed operations, not hypothetical actions from a diff or
    /// discarded private preparations. Retained leaves have no installation
    /// effects; explicit retained-attribute work is reported separately.
    pub completed: Progress,
    /// Policy completion is not a full-root equality certificate.
    pub policy: Policy,
    /// Pre-application observed delta, not a verification scan. Opaque directory
    /// records count boundaries, not recursively applied children. Scoped scans
    /// cannot claim full clean coverage. None for initialization, root replacement,
    /// explicit clear, joint preview, and per-record application (no both-sided walk).
    pub observed: Option<diff_dirs_tree_compare::Summary>,
}

/// Bounded counters describing encountered policy outcomes, independently of
/// actual operations or raw differences. Counts are not unique-path inventories
/// and must not be added to comparison exclusions as if they were disjoint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    /// The declared operation exhausted its policy successfully. For
    /// `apply_report`, this covers only the supplied record, not the whole tree.
    /// This is false on Failure and is not a full-root cleanliness certificate.
    pub satisfied: bool,
    /// Finalized actions differing from their assessed baseline; not retention.
    pub deviated: u64,
    /// Selected preservation boundaries (including source-only preservation),
    /// plus necessary retained removal containers. Not surviving-entry counts.
    /// Committed comparison selections and returned opaque additions count once.
    pub retained: u64,
    /// Excluded boundaries encountered during application, not subtree sizes.
    /// Comparison exclusions are separately in `Report.observed`.
    pub excluded: u64,
}

impl AddAssign for Policy {
    fn add_assign(&mut self, rhs: Self) {
        self.retained += rhs.retained;
        self.deviated += rhs.deviated;
        self.excluded += rhs.excluded;
    }
}

/// Cold-path wrapper attached to [`Issue::cause`] by the provider whenever a
/// structured failure disposition (and optionally filesystem side, effect
/// category, and raw OS error) was recorded by the streaming engine.
///
/// Generic [`Issue`]s constructed without this wrapper report `disposition() == None`
/// and `side() == None` rather than fabricating `PreRetirement`.
///
/// Preserves the underlying typed error (such as [`io::Error`] with its raw OS code)
/// via [`Error::source`].
#[derive(Debug)]
pub struct EffectFailureCause {
    side: Option<FailureSide>,
    disposition: FailureDisposition,
    kind: Option<EffectErrorKind>,
    raw_os_error: Option<i32>,
    source: Box<dyn Error + Send + Sync>,
}

impl EffectFailureCause {
    pub(crate) fn new(
        disposition: FailureDisposition,
        source: Box<dyn Error + Send + Sync>,
    ) -> Self {
        let raw_os_error = source
            .downcast_ref::<io::Error>()
            .and_then(io::Error::raw_os_error);
        Self {
            side: None,
            disposition,
            kind: None,
            raw_os_error,
            source,
        }
    }

    pub(crate) fn with_side(mut self, side: Option<FailureSide>) -> Self {
        self.side = side;
        self
    }

    pub(crate) fn with_kind(mut self, kind: Option<EffectErrorKind>) -> Self {
        if let Some(code) = kind.as_ref().and_then(EffectErrorKind::raw_os_error) {
            self.raw_os_error = Some(code);
        }
        self.kind = kind;
        self
    }

    pub const fn side(&self) -> Option<FailureSide> {
        self.side
    }

    pub const fn disposition(&self) -> FailureDisposition {
        self.disposition
    }

    pub fn kind(&self) -> Option<&EffectErrorKind> {
        self.kind.as_ref()
    }

    pub const fn raw_os_error(&self) -> Option<i32> {
        self.raw_os_error
    }
}

impl fmt::Display for EffectFailureCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.disposition {
            FailureDisposition::PreRetirement => self.source.fmt(f),
            FailureDisposition::RetiredUnfilled => {
                write!(
                    f,
                    "old target retired, installation incomplete: {}",
                    self.source
                )
            }
            FailureDisposition::InstalledVerificationUnmet => {
                write!(f, "installed, verification unmet: {}", self.source)
            }
            FailureDisposition::PublishedCleanupFailed => {
                write!(f, "published, cleanup failed: {}", self.source)
            }
        }
    }
}

impl Error for EffectFailureCause {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.source)
    }
}

/// An operation/path and its original underlying cause. Filesystem operations
/// identify absolute bound paths; syntax/duplicate-list validation identifies
/// relative input coordinates. A comparison-construction issue may have an
/// empty path. Native spellings and original refusal/I/O causes are retained.
#[derive(Debug)]
pub struct Issue {
    pub operation: &'static str,
    pub path: PathBuf,
    pub cause: Box<dyn Error + Send + Sync>,
}

impl Issue {
    /// Structured target disposition of this issue, or `None` when no provider
    /// disposition was recorded. Never fabricates `PreRetirement` from missing evidence.
    pub fn disposition(&self) -> Option<FailureDisposition> {
        self.cause
            .downcast_ref::<EffectFailureCause>()
            .map(EffectFailureCause::disposition)
    }

    /// Which filesystem side this issue occurred on (`Donor` vs `Target`), or `None`
    /// when side evidence was not recorded.
    pub fn side(&self) -> Option<FailureSide> {
        self.cause
            .downcast_ref::<EffectFailureCause>()
            .and_then(EffectFailureCause::side)
    }

    /// Structured provider effect error category when available.
    pub fn effect_kind(&self) -> Option<&EffectErrorKind> {
        self.cause
            .downcast_ref::<EffectFailureCause>()
            .and_then(EffectFailureCause::kind)
    }

    /// Raw OS error code recorded on this issue or its underlying [`io::Error`].
    pub fn raw_os_error(&self) -> Option<i32> {
        if let Some(efc) = self.cause.downcast_ref::<EffectFailureCause>()
            && let Some(code) = efc.raw_os_error()
        {
            return Some(code);
        }
        self.io_error().and_then(io::Error::raw_os_error)
    }

    /// Underlying [`io::Error`] either directly on `cause` or immediately beneath
    /// [`EffectFailureCause`].
    pub fn io_error(&self) -> Option<&io::Error> {
        if let Some(io_err) = self.cause.downcast_ref::<io::Error>() {
            return Some(io_err);
        }
        if let Some(efc) = self.cause.downcast_ref::<EffectFailureCause>() {
            return efc.source.downcast_ref::<io::Error>();
        }
        None
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:?}: {}", self.operation, self.path, self.cause)
    }
}

impl Error for Issue {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.cause)
    }
}

/// Partial progress, primary error, and joined sibling/cleanup/restoration
/// errors. Not a transaction or a promise that only a serial prefix changed.
#[derive(Debug)]
pub struct Failure {
    /// Finalized encountered namespace proposals, independently of completed work.
    /// Conditional routing ancestors count when descendant work needs them,
    /// including an attempted materialization that fails.
    pub planned: u64,
    /// Encountered deviation/retention/exclusion; satisfaction is always false.
    pub policy: Box<Policy>,
    pub primary: Box<Issue>,
    /// Cold error details are boxed to keep streaming Result values compact.
    pub secondary: Box<Vec<Issue>>,
    /// Actual completed operations, including earlier batches and partial
    /// subtrees. Private failed preparations are not successful installations.
    pub completed: Progress,
    pub observed: Option<Box<diff_dirs_tree_compare::Summary>>,
}

impl Failure {
    /// Structured target disposition of the primary failure (`None` when
    /// evidence is unavailable; never fabricates `PreRetirement`).
    pub fn disposition(&self) -> Option<FailureDisposition> {
        self.primary.disposition()
    }

    /// Which filesystem side the primary failure occurred on (`None` when
    /// evidence is unavailable).
    pub fn side(&self) -> Option<FailureSide> {
        self.primary.side()
    }

    /// Structured provider effect error category of the primary failure when available.
    pub fn effect_kind(&self) -> Option<&EffectErrorKind> {
        self.primary.effect_kind()
    }

    /// Raw OS error code of the primary failure when available.
    pub fn raw_os_error(&self) -> Option<i32> {
        self.primary.raw_os_error()
    }
    pub(crate) fn io(operation: &'static str, path: &Path, cause: io::Error) -> Self {
        Self {
            planned: 0,
            policy: Box::default(),
            primary: Box::new(Issue {
                operation,
                path: path.to_path_buf(),
                cause: Box::new(cause),
            }),
            secondary: Box::default(),
            completed: Progress::default(),
            observed: None,
        }
    }

    pub(crate) fn invalid(operation: &'static str, path: &Path, reason: &'static str) -> Self {
        Self::io(
            operation,
            path,
            io::Error::new(io::ErrorKind::InvalidInput, reason),
        )
    }

    pub(crate) fn refused(operation: &'static str, path: &Path, reason: &'static str) -> Self {
        Self {
            planned: 0,
            policy: Box::default(),
            primary: Box::new(Issue {
                operation,
                path: path.to_path_buf(),
                cause: Box::new(diff_dirs_tree_inspect::Error::Refused {
                    path: path.to_path_buf(),
                    source: reason.into(),
                }),
            }),
            secondary: Box::default(),
            completed: Progress::default(),
            observed: None,
        }
    }

    pub(crate) fn checked(cause: diff_dirs_tree_inspect::Error) -> Self {
        if let diff_dirs_tree_inspect::Error::Io {
            path,
            operation,
            source,
        } = cause
        {
            return Self::io(operation, &path, source);
        }
        Self::from_check_error("check", cause)
    }

    fn from_check_error(operation: &'static str, cause: diff_dirs_tree_inspect::Error) -> Self {
        let path = cause.path().to_path_buf();
        Self {
            planned: 0,
            policy: Box::default(),
            primary: Box::new(Issue {
                operation,
                path,
                cause: Box::new(cause),
            }),
            secondary: Box::default(),
            completed: Progress::default(),
            observed: None,
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        self.planned += other.planned;
        *self.policy += *other.policy;
        self.completed += other.completed;
        self.secondary.push(*other.primary);
        self.secondary.extend(*other.secondary);
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.primary.fmt(f)
    }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.primary)
    }
}

pub(crate) fn merge(
    results: impl IntoIterator<Item = Result<Progress, Failure>>,
) -> Result<Progress, Failure> {
    let mut completed = Progress::default();
    let mut failure: Option<Failure> = None;
    for result in results {
        match result {
            Ok(progress) => completed += progress,
            Err(error) => match &mut failure {
                Some(failure) => failure.append(error),
                None => failure = Some(error),
            },
        }
    }
    match failure {
        Some(mut failure) => {
            failure.completed += completed;
            Err(failure)
        }
        None => Ok(completed),
    }
}

/// Structured, serializable cold-path receipt for one primary or secondary
/// lane failure cause.
///
/// Separates **which side failed** (`side`) from **what happened to the target
/// name** (`disposition`). Either field is `None` when evidence is unavailable;
/// missing evidence never fabricates `FailureDisposition::PreRetirement`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueReceipt {
    /// Execution or observation stage (e.g. `"open_donor"`, `"reflink_file"`,
    /// `"remove_private_wrapper"`, `"validate_lane"`).
    pub stage: String,
    /// Native bound path resolved against `source_root` (`FailureSide::Donor`)
    /// or `target_root` (`FailureSide::Target`), or the underlying inspect path.
    /// Serialized losslessly: plain string for valid UTF-8, tagged native units for
    /// non-UTF-8 OS bytes/code-units.
    #[serde(with = "crate::native_wire::path_utf8_or_units")]
    pub path: PathBuf,
    /// Relative coordinate within the synced root when known.
    /// Serialized losslessly: plain string for valid UTF-8, tagged native units for
    /// non-UTF-8 OS bytes/code-units.
    #[serde(with = "crate::native_wire::path_utf8_or_units")]
    pub relative: PathBuf,
    /// Which filesystem side failed (`None` when unavailable).
    pub side: Option<FailureSide>,
    /// Target name survival/retirement disposition (`None` when unavailable;
    /// never defaults to `PreRetirement`).
    pub disposition: Option<FailureDisposition>,
    /// Stable failure category (`"io"`, `"refused"`, `"unsupported"`,
    /// `"collision"`, `"invalid_choice"`, `"injected_fault"`, `"aborted"`, `"other"`).
    pub category: String,
    /// Raw OS error code when available (e.g. `Some(22)` for `EINVAL`).
    pub raw_os_error: Option<i32>,
    /// Underlying error message without display-string parsing.
    pub message: String,
}

/// Complete cold-path failure receipt projected from a failed [`StreamLaneReport`]
/// against its bound `(source_root, target_root)`.
///
/// Carries the primary and ordered secondary [`IssueReceipt`]s alongside the
/// lane's exact `planned`, `visible_completed`, `published_roots`, `completed`
/// ([`Progress`]), `retained_permissions_set`, and `xattrs_conformed` totals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneFailureReceipt {
    pub primary: IssueReceipt,
    pub secondary: Vec<IssueReceipt>,
    pub planned: u64,
    pub visible_completed: usize,
    pub published_roots: usize,
    pub completed: Progress,
    pub retained_permissions_set: u64,
    pub xattrs_conformed: u64,
}

fn join_opt(root: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}

fn clone_io_error(err: &io::Error) -> io::Error {
    if let Some(code) = err.raw_os_error() {
        io::Error::from_raw_os_error(code)
    } else {
        io::Error::new(err.kind(), err.to_string())
    }
}

fn infer_side(
    path: &Path,
    source_root: &Path,
    target_root: &Path,
    lane_target_root: &Path,
) -> Option<FailureSide> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let in_source = path.starts_with(source_root);
    let in_target = path.starts_with(target_root) || path.starts_with(lane_target_root);
    match (in_source, in_target) {
        (true, false) => Some(FailureSide::Donor),
        (false, true) => Some(FailureSide::Target),
        _ => None,
    }
}

fn resolve_effect_path(source_root: &Path, target_root: &Path, err: &EffectError) -> PathBuf {
    let base = match err.side {
        FailureSide::Donor => source_root,
        FailureSide::Target => target_root,
    };
    join_opt(base, &err.relative)
}

fn effect_err_to_issue(source_root: &Path, target_root: &Path, err: &EffectError) -> Issue {
    let path = resolve_effect_path(source_root, target_root, err);
    let raw_cause: Box<dyn Error + Send + Sync> = match &err.kind {
        EffectErrorKind::Io { kind, raw_os_error } => {
            if let Some(code) = raw_os_error {
                Box::new(io::Error::from_raw_os_error(*code))
            } else {
                Box::new(io::Error::new(*kind, err.message.clone()))
            }
        }
        EffectErrorKind::Refused => Box::new(InspectError::Refused {
            path: path.clone(),
            source: err.message.clone().into(),
        }),
        EffectErrorKind::Collision => Box::new(io::Error::new(
            io::ErrorKind::AlreadyExists,
            err.message.clone(),
        )),
        EffectErrorKind::Unsupported => Box::new(io::Error::new(
            io::ErrorKind::Unsupported,
            err.message.clone(),
        )),
        _ => Box::new(io::Error::other(err.message.clone())),
    };
    let cause = EffectFailureCause::new(err.disposition, raw_cause)
        .with_side(Some(err.side))
        .with_kind(Some(err.kind.clone()));
    Issue {
        operation: err.stage,
        path,
        cause: Box::new(cause),
    }
}

fn effect_err_to_receipt(
    source_root: &Path,
    target_root: &Path,
    err: &EffectError,
) -> IssueReceipt {
    let path = resolve_effect_path(source_root, target_root, err);
    IssueReceipt {
        stage: err.stage.to_owned(),
        path,
        relative: err.relative.clone(),
        side: Some(err.side),
        disposition: Some(err.disposition),
        category: err.kind.category_str().to_owned(),
        raw_os_error: err.kind.raw_os_error(),
        message: err.message.clone(),
    }
}

struct InspectErrParts {
    operation: &'static str,
    path: PathBuf,
    side: Option<FailureSide>,
    kind: EffectErrorKind,
    raw_os_error: Option<i32>,
    message: String,
    raw_cause: Box<dyn Error + Send + Sync>,
}

fn inspect_err_parts(
    primary: &LaneError,
    src: &InspectError,
    source_root: &Path,
    target_root: &Path,
    lane_target_root: &Path,
) -> InspectErrParts {
    let path = if !src.path().as_os_str().is_empty() && src.path().is_absolute() {
        src.path().to_path_buf()
    } else {
        join_opt(target_root, &primary.relative)
    };
    let side = infer_side(&path, source_root, target_root, lane_target_root);
    match src {
        InspectError::Io {
            operation, source, ..
        } => {
            let io_err = clone_io_error(source);
            let kind = EffectErrorKind::Io {
                kind: io_err.kind(),
                raw_os_error: io_err.raw_os_error(),
            };
            let raw_os_error = io_err.raw_os_error();
            let message = io_err.to_string();
            InspectErrParts {
                operation,
                path,
                side,
                kind,
                raw_os_error,
                message,
                raw_cause: Box::new(io_err),
            }
        }
        InspectError::Refused { source, .. } => {
            let message = source.to_string();
            let operation = if primary.stage.is_empty() {
                "check"
            } else {
                primary.stage
            };
            let cause = InspectError::Refused {
                path: path.clone(),
                source: message.clone().into(),
            };
            InspectErrParts {
                operation,
                path,
                side,
                kind: EffectErrorKind::Refused,
                raw_os_error: None,
                message,
                raw_cause: Box::new(cause),
            }
        }
        InspectError::UnsupportedEntry { .. } => {
            let operation = if primary.stage.is_empty() {
                "check"
            } else {
                primary.stage
            };
            let cause = InspectError::UnsupportedEntry { path: path.clone() };
            let message = cause.to_string();
            InspectErrParts {
                operation,
                path,
                side,
                kind: EffectErrorKind::Unsupported,
                raw_os_error: None,
                message,
                raw_cause: Box::new(cause),
            }
        }
        InspectError::NotDirectory { .. } => {
            let operation = if primary.stage.is_empty() {
                "check"
            } else {
                primary.stage
            };
            let cause = InspectError::NotDirectory { path: path.clone() };
            let message = cause.to_string();
            InspectErrParts {
                operation,
                path,
                side,
                kind: EffectErrorKind::Unsupported,
                raw_os_error: None,
                message,
                raw_cause: Box::new(cause),
            }
        }
    }
}

/// Canonical cold-path provider conversion from a failed [`StreamLaneReport`]
/// and its bound `(source_root, target_root)` into a [`Failure`].
///
/// - Resolves every path against `source_root` (`FailureSide::Donor`) or
///   `target_root` (`FailureSide::Target`).
/// - Preserves live cause chains, `FailureSide`, `FailureDisposition`,
///   `EffectErrorKind`, raw OS error codes, and ordered secondary cleanup/restoration
///   causes without list-length guessing or display-string parsing.
/// - Leaves `disposition()` and `side()` as `None` when structured evidence is
///   unavailable (never fabricating `PreRetirement`).
/// - Preserves the lane's real `planned`, `completed`, `policy`, and `observed` totals.
///
/// Returns `None` if `lane.outcome` is not [`LaneOutcome::Failed`].
pub fn project_lane_failure(
    lane: &StreamLaneReport,
    source_root: &Path,
    target_root: &Path,
) -> Option<Failure> {
    let LaneOutcome::Failed {
        primary,
        secondary_cleanup,
        ..
    } = &lane.outcome
    else {
        return None;
    };

    let primary_eff_sec_len = lane
        .primary_effect_error
        .as_ref()
        .map_or(0, |e| e.secondary.len());
    let typed_sec_len = primary_eff_sec_len + lane.secondary_cleanup_errors.len();
    let mut secondary: Vec<Issue> = Vec::with_capacity(typed_sec_len.max(secondary_cleanup.len()));

    if let Some(eff) = &lane.primary_effect_error {
        for sec in &eff.secondary {
            secondary.push(effect_err_to_issue(source_root, target_root, sec));
        }
    }
    for sec in &lane.secondary_cleanup_errors {
        secondary.push(effect_err_to_issue(source_root, target_root, sec));
    }
    for extra in secondary_cleanup.iter().skip(typed_sec_len) {
        secondary.push(Issue {
            operation: extra.stage,
            path: join_opt(target_root, &extra.relative),
            cause: Box::new(io::Error::other(extra.message.clone())),
        });
    }

    let primary_issue = if let Some(eff) = &lane.primary_effect_error {
        Box::new(effect_err_to_issue(source_root, target_root, eff))
    } else if let Some(src) = &primary.source {
        let parts = inspect_err_parts(primary, src, source_root, target_root, &lane.target_root);
        let cause = EffectFailureCause::new(FailureDisposition::PreRetirement, parts.raw_cause)
            .with_side(parts.side)
            .with_kind(Some(parts.kind));
        Box::new(Issue {
            operation: parts.operation,
            path: parts.path,
            cause: Box::new(cause),
        })
    } else {
        // Evidence unavailable (e.g. soft fail-fast abort, un-typed LaneError, or legacy
        // resumed checkpoint without structured failure data): do NOT wrap in EffectFailureCause
        // so `disposition()` and `side()` truthfully return `None`.
        let path = join_opt(target_root, &primary.relative);
        Box::new(Issue {
            operation: primary.stage,
            path: path.clone(),
            cause: Box::new(InspectError::Refused {
                path,
                source: primary.message.clone().into(),
            }),
        })
    };

    Some(Failure {
        planned: lane.accounting.planned,
        completed: lane.accounting.progress.clone(),
        policy: Box::new(Policy {
            satisfied: false,
            ..lane.accounting.policy.clone()
        }),
        observed: lane.observed.clone().map(Box::new),
        primary: primary_issue,
        secondary: Box::new(secondary),
    })
}

/// Canonical cold-path provider conversion from a failed [`StreamLaneReport`]
/// and its bound `(source_root, target_root)` into a serializable [`LaneFailureReceipt`].
///
/// Returns `None` if `lane.outcome` is not [`LaneOutcome::Failed`].
pub fn project_lane_failure_receipt(
    lane: &StreamLaneReport,
    source_root: &Path,
    target_root: &Path,
) -> Option<LaneFailureReceipt> {
    let LaneOutcome::Failed {
        primary,
        secondary_cleanup,
        ..
    } = &lane.outcome
    else {
        return None;
    };

    let primary_eff_sec_len = lane
        .primary_effect_error
        .as_ref()
        .map_or(0, |e| e.secondary.len());
    let typed_sec_len = primary_eff_sec_len + lane.secondary_cleanup_errors.len();
    let mut secondary: Vec<IssueReceipt> =
        Vec::with_capacity(typed_sec_len.max(secondary_cleanup.len()));

    if let Some(eff) = &lane.primary_effect_error {
        for sec in &eff.secondary {
            secondary.push(effect_err_to_receipt(source_root, target_root, sec));
        }
    }
    for sec in &lane.secondary_cleanup_errors {
        secondary.push(effect_err_to_receipt(source_root, target_root, sec));
    }
    for extra in secondary_cleanup.iter().skip(typed_sec_len) {
        secondary.push(IssueReceipt {
            stage: extra.stage.to_owned(),
            path: join_opt(target_root, &extra.relative),
            relative: extra.relative.clone(),
            side: None,
            disposition: None,
            category: if extra.is_abort() {
                "aborted".to_owned()
            } else {
                "other".to_owned()
            },
            raw_os_error: None,
            message: extra.message.clone(),
        });
    }

    let primary_receipt = if let Some(eff) = &lane.primary_effect_error {
        effect_err_to_receipt(source_root, target_root, eff)
    } else if let Some(src) = &primary.source {
        let parts = inspect_err_parts(primary, src, source_root, target_root, &lane.target_root);
        IssueReceipt {
            stage: parts.operation.to_owned(),
            path: parts.path,
            relative: primary.relative.clone(),
            side: parts.side,
            disposition: Some(FailureDisposition::PreRetirement),
            category: parts.kind.category_str().to_owned(),
            raw_os_error: parts.raw_os_error,
            message: parts.message,
        }
    } else {
        IssueReceipt {
            stage: primary.stage.to_owned(),
            path: join_opt(target_root, &primary.relative),
            relative: primary.relative.clone(),
            side: None,
            disposition: None,
            category: if primary.is_abort() {
                "aborted".to_owned()
            } else {
                "other".to_owned()
            },
            raw_os_error: None,
            message: primary.message.clone(),
        }
    };

    Some(LaneFailureReceipt {
        primary: primary_receipt,
        secondary,
        planned: lane.accounting.planned,
        visible_completed: lane.accounting.visible_completed,
        published_roots: lane.accounting.published_roots,
        completed: lane.accounting.progress.clone(),
        retained_permissions_set: lane.accounting.retained_permissions_set,
        xattrs_conformed: lane.accounting.xattrs_conformed,
    })
}
