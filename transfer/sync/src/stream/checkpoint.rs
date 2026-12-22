//! Opt-in quiescent-only continuation (`QuiescentSync` / `PartsV6`).
//!
//! - Forward-only (`version == 6`): rejects any other version cleanly with ZERO legacy v3/v5
//!   migration code.
//! - Live metadata, `AcquisitionCell`s, `StreamScope`s, `AdmittedRoute`s, FDs, `ExpandStage`s,
//!   `LazyConditional` chains, `RemoveDir`s, and unfinalized `CreateDir`s NEVER cross a
//!   checkpoint boundary.
//! - `pause()` inside a pinned region returns `PauseStatus::BusyPinnedRegion` with 0 extra writes.
//! - `drain_and_pause()` settles the pinned region through its closing `Step::Finish` before
//!   emitting a serializable `PartsV6`.
//! - `resume(PartsV6)` validates `version == 6` and re-admits all active-ancestry routes afresh
//!   in a brand-new `Walker`.
//! - In-process [`SyncStream`] callers pay ZERO checkpoint cost.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use diff_dirs_tree_compare::{LaneError, LaneOutcome, SnapshotFrame, SnapshotLane, SnapshotPendingChild, Walker, WalkerConfig, WalkerError};
use diff_dirs_tree_inspect::Kind;
use diff_dirs_tree_inspect::observation::{ObservationPolicy, ObservedRecipe, Sides};
use serde::{Deserialize, Serialize};

use crate::model::{CopyPolicy, Policy, Progress};
use crate::Postcheck;

use super::policy::{CreateMode, DesiredXattrs, EffectPolicy, FailPolicy, PublicationPolicy, XattrSyncPolicy};
use super::scope::{ChildOpenIntent, LaneFrame, ScopeAccounting, ScopeOptions, StreamFaults, StreamScope};
use super::{LaneMode, ReadOnlyCounts, StreamLaneSpec, StreamLaneState, StreamSyncReport, SyncStream, SyncStreamConfig};

/// Canonical forward-only checkpoint format version (RFC1 Section 5.4).
pub const PARTS_V6_VERSION: u32 = 6;

/// Error raised when validating or resuming a [`PartsV6`] checkpoint.
#[derive(Debug)]
pub enum CheckpointError {
    UnsupportedVersion { found: u32, expected: u32 },
    InvalidState(&'static str),
    Walker(WalkerError),
}

impl std::fmt::Display for CheckpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedVersion { found, expected } => {
                write!(f, "unsupported checkpoint version {found} (expected {expected}; forward-only, no legacy migration)")
            }
            Self::InvalidState(msg) => write!(f, "invalid checkpoint state: {msg}"),
            Self::Walker(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for CheckpointError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Walker(err) => Some(err),
            _ => None,
        }
    }
}

impl From<WalkerError> for CheckpointError {
    fn from(err: WalkerError) -> Self {
        Self::Walker(err)
    }
}

/// Serializable copy-policy tag inside [`PartsV6`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedCopyPolicy {
    Copy,
    ReflinkRequired,
    ReflinkOrCopy,
}

impl From<CopyPolicy> for SavedCopyPolicy {
    fn from(p: CopyPolicy) -> Self {
        match p {
            CopyPolicy::Copy => Self::Copy,
            CopyPolicy::ReflinkRequired => Self::ReflinkRequired,
            CopyPolicy::ReflinkOrCopy => Self::ReflinkOrCopy,
        }
    }
}

impl From<SavedCopyPolicy> for CopyPolicy {
    fn from(p: SavedCopyPolicy) -> Self {
        match p {
            SavedCopyPolicy::Copy => Self::Copy,
            SavedCopyPolicy::ReflinkRequired => Self::ReflinkRequired,
            SavedCopyPolicy::ReflinkOrCopy => Self::ReflinkOrCopy,
        }
    }
}

/// Serializable postcheck tag inside [`PartsV6`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedPostcheck {
    None,
    Mtime,
}

impl From<Postcheck> for SavedPostcheck {
    fn from(p: Postcheck) -> Self {
        match p {
            Postcheck::None => Self::None,
            Postcheck::Mtime => Self::Mtime,
        }
    }
}

impl From<SavedPostcheck> for Postcheck {
    fn from(p: SavedPostcheck) -> Self {
        match p {
            SavedPostcheck::None => Self::None,
            SavedPostcheck::Mtime => Self::Mtime,
        }
    }
}

/// Serializable mirror of [`Progress`] for [`PartsV6`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedProgress {
    pub files_copied: u64,
    pub files_reflinked: u64,
    pub bytes_copied: u64,
    pub bytes_reflinked: u64,
    pub symlinks_created: u64,
    pub directories_created: u64,
    pub files_removed: u64,
    pub symlinks_removed: u64,
    pub directories_removed: u64,
    pub directory_permissions_set: u64,
}

impl From<&Progress> for SavedProgress {
    fn from(p: &Progress) -> Self {
        Self {
            files_copied: p.files_copied,
            files_reflinked: p.files_reflinked,
            bytes_copied: p.bytes_copied,
            bytes_reflinked: p.bytes_reflinked,
            symlinks_created: p.symlinks_created,
            directories_created: p.directories_created,
            files_removed: p.files_removed,
            symlinks_removed: p.symlinks_removed,
            directories_removed: p.directories_removed,
            directory_permissions_set: p.directory_permissions_set,
        }
    }
}

impl From<SavedProgress> for Progress {
    fn from(p: SavedProgress) -> Self {
        Self {
            files_copied: p.files_copied,
            files_reflinked: p.files_reflinked,
            bytes_copied: p.bytes_copied,
            bytes_reflinked: p.bytes_reflinked,
            symlinks_created: p.symlinks_created,
            directories_created: p.directories_created,
            files_removed: p.files_removed,
            symlinks_removed: p.symlinks_removed,
            directories_removed: p.directories_removed,
            directory_permissions_set: p.directory_permissions_set,
        }
    }
}

/// Serializable lane error inside [`PartsV6`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLaneError {
    pub stage: String,
    pub relative: PathBuf,
    pub message: String,
}

/// Serializable lane outcome inside [`PartsV6`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedLaneOutcome {
    Active,
    PrunedAtRoot,
    Completed,
    Failed {
        primary: SavedLaneError,
        secondary_cleanup: Vec<SavedLaneError>,
        visible_completed: usize,
    },
}

impl From<&LaneOutcome> for SavedLaneOutcome {
    fn from(o: &LaneOutcome) -> Self {
        match o {
            LaneOutcome::Active => Self::Active,
            LaneOutcome::PrunedAtRoot => Self::PrunedAtRoot,
            LaneOutcome::Completed => Self::Completed,
            LaneOutcome::Failed {
                primary,
                secondary_cleanup,
                visible_completed,
            } => Self::Failed {
                primary: SavedLaneError {
                    stage: primary.stage.to_owned(),
                    relative: primary.relative.clone(),
                    message: primary.message.clone(),
                },
                secondary_cleanup: secondary_cleanup
                    .iter()
                    .map(|e| SavedLaneError {
                        stage: e.stage.to_owned(),
                        relative: e.relative.clone(),
                        message: e.message.clone(),
                    })
                    .collect(),
                visible_completed: *visible_completed,
            },
        }
    }
}

impl From<SavedLaneOutcome> for LaneOutcome {
    fn from(o: SavedLaneOutcome) -> Self {
        match o {
            SavedLaneOutcome::Active => Self::Active,
            SavedLaneOutcome::PrunedAtRoot => Self::PrunedAtRoot,
            SavedLaneOutcome::Completed => Self::Completed,
            SavedLaneOutcome::Failed {
                primary,
                secondary_cleanup,
                visible_completed,
            } => Self::Failed {
                primary: LaneError::new("resumed_failure", primary.relative, format!("{}: {}", primary.stage, primary.message)),
                secondary_cleanup: secondary_cleanup
                    .into_iter()
                    .map(|e| LaneError::new("resumed_cleanup", e.relative, format!("{}: {}", e.stage, e.message)))
                    .collect(),
                visible_completed,
            },
        }
    }
}

/// Per-lane quiescent state persisted inside [`PartsV6`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentLaneState {
    pub target_root: PathBuf,
    pub is_writer: bool,
    pub copy_policy: SavedCopyPolicy,
    #[serde(default)]
    pub publication: PublicationPolicy,
    pub postcheck: SavedPostcheck,
    #[serde(default)]
    pub xattr_policy: XattrSyncPolicy,
    #[serde(default)]
    pub conform_existing_root_xattrs: bool,
    pub outcome: SavedLaneOutcome,
    pub progress: SavedProgress,
    #[serde(default)]
    pub local_completed: usize,
    pub visible_completed: usize,
    #[serde(default)]
    pub unpublished_aborted: usize,
    #[serde(default)]
    pub published_roots: usize,
    #[serde(default)]
    pub lazy_ancestors_materialized: usize,
    #[serde(default)]
    pub planned: u64,
    #[serde(default)]
    pub policy_deviated: u64,
    #[serde(default)]
    pub policy_retained: u64,
    #[serde(default)]
    pub policy_excluded: u64,
    pub renewed_owned: usize,
    pub staging_slots_created: usize,
    pub retained_permissions_set: u64,
    #[serde(default)]
    pub xattrs_conformed: u64,
    pub read_only_counts: ReadOnlyCounts,
    #[serde(default)]
    pub finished_dirs: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finishes: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materialized_lazy_ancestors: Vec<PathBuf>,
}

/// Serializable kind tag for `SavedOpenIntent::Expand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedLeafKind {
    File,
    Symlink,
    Directory,
    Other,
}

impl From<Kind> for SavedLeafKind {
    fn from(k: Kind) -> Self {
        match k {
            Kind::File => Self::File,
            Kind::Symlink => Self::Symlink,
            Kind::Directory => Self::Directory,
            Kind::Other => Self::Other,
        }
    }
}

impl From<SavedLeafKind> for Kind {
    fn from(k: SavedLeafKind) -> Self {
        match k {
            SavedLeafKind::File => Self::File,
            SavedLeafKind::Symlink => Self::Symlink,
            SavedLeafKind::Directory => Self::Directory,
            SavedLeafKind::Other => Self::Other,
        }
    }
}

/// Serializable mirror of [`DesiredXattrs`] stored on pending child edges in [`PartsV6`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDesiredXattrs {
    pub policy: XattrSyncPolicy,
    pub entries: Vec<(Vec<u8>, Vec<u8>)>,
}

impl From<&DesiredXattrs> for SavedDesiredXattrs {
    fn from(d: &DesiredXattrs) -> Self {
        Self {
            policy: d.policy,
            entries: d.xattrs.iter().map(|(k, v)| (k.to_vec(), v.to_vec())).collect(),
        }
    }
}

impl From<SavedDesiredXattrs> for DesiredXattrs {
    fn from(d: SavedDesiredXattrs) -> Self {
        Self {
            policy: d.policy,
            xattrs: std::sync::Arc::new(diff_dirs_tree_inspect::XattrSet::new(d.entries)),
        }
    }
}

/// Serializable mirror of inert [`ChildOpenIntent`] stored on pending child edges in [`PartsV6`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedOpenIntent {
    Visible {
        desired_mode: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desired_xattrs: Option<SavedDesiredXattrs>,
    },
    CreateDir {
        create_mode: CreateMode,
        desired_mode: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desired_xattrs: Option<SavedDesiredXattrs>,
    },
    CreateIfNeeded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desired_mode: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desired_xattrs: Option<SavedDesiredXattrs>,
    },
    Expand {
        desired_mode: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desired_xattrs: Option<SavedDesiredXattrs>,
        old_kind: SavedLeafKind,
    },
    RemoveDir,
}

impl From<&ChildOpenIntent> for SavedOpenIntent {
    fn from(intent: &ChildOpenIntent) -> Self {
        match intent {
            ChildOpenIntent::Visible {
                desired_mode,
                desired_xattrs,
            } => Self::Visible {
                desired_mode: *desired_mode,
                desired_xattrs: desired_xattrs.as_deref().map(SavedDesiredXattrs::from),
            },
            ChildOpenIntent::CreateDir {
                create_mode,
                desired_mode,
                desired_xattrs,
                ..
            } => Self::CreateDir {
                create_mode: *create_mode,
                desired_mode: *desired_mode,
                desired_xattrs: desired_xattrs.as_deref().map(SavedDesiredXattrs::from),
            },
            ChildOpenIntent::CreateIfNeeded {
                desired_mode,
                desired_xattrs,
            } => Self::CreateIfNeeded {
                desired_mode: *desired_mode,
                desired_xattrs: desired_xattrs.as_deref().map(SavedDesiredXattrs::from),
            },
            ChildOpenIntent::Expand {
                desired_mode,
                desired_xattrs,
                old_kind,
            } => Self::Expand {
                desired_mode: *desired_mode,
                desired_xattrs: desired_xattrs.as_deref().map(SavedDesiredXattrs::from),
                old_kind: (*old_kind).into(),
            },
            ChildOpenIntent::RemoveDir => Self::RemoveDir,
        }
    }
}

impl From<SavedOpenIntent> for ChildOpenIntent {
    fn from(intent: SavedOpenIntent) -> Self {
        match intent {
            SavedOpenIntent::Visible {
                desired_mode,
                desired_xattrs,
            } => Self::Visible {
                desired_mode,
                desired_xattrs: desired_xattrs.map(|d| Box::new(DesiredXattrs::from(d))),
            },
            SavedOpenIntent::CreateDir {
                create_mode,
                desired_mode,
                desired_xattrs,
            } => Self::CreateDir {
                create_mode,
                desired_mode,
                desired_xattrs: desired_xattrs.map(|d| Box::new(DesiredXattrs::from(d))),
                avoid_stage_names: None,
            },
            SavedOpenIntent::CreateIfNeeded {
                desired_mode,
                desired_xattrs,
            } => Self::CreateIfNeeded {
                desired_mode,
                desired_xattrs: desired_xattrs.map(|d| Box::new(DesiredXattrs::from(d))),
            },
            SavedOpenIntent::Expand {
                desired_mode,
                desired_xattrs,
                old_kind,
            } => Self::Expand {
                desired_mode,
                desired_xattrs: desired_xattrs.map(|d| Box::new(DesiredXattrs::from(d))),
                old_kind: old_kind.into(),
            },
            SavedOpenIntent::RemoveDir => Self::RemoveDir,
        }
    }
}

/// Serializable lane entry inside a [`QuiescentFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentFrameLane<C> {
    pub lane: usize,
    pub source_side: bool,
    pub target_side: bool,
    pub context: C,
    pub pruned_children: usize,
    pub visited: bool,
    /// Inert opening obligation for unentered pending writer child edges (`None` on active frames and readers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_intent: Option<SavedOpenIntent>,
}

/// Serializable unentered paired child coordinate inside a [`QuiescentFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentPendingChild<C> {
    pub name: OsString,
    pub relative: PathBuf,
    pub lanes: Vec<QuiescentFrameLane<C>>,
}

/// Serializable quiescent paired frame on the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentFrame<C> {
    pub relative: PathBuf,
    pub unvisited: bool,
    pub lanes: Vec<QuiescentFrameLane<C>>,
    pub pending_children: Vec<QuiescentPendingChild<C>>,
}

/// Forward-only quiescent-only continuation checkpoint (`version == 6`).
///
/// Never carries live FDs, `AdmittedRoute`s, `AcquisitionCell`s, `StreamScope`s,
/// `ExpandStage`s, `LazyConditional` chains, `RemoveDir`s, or unfinalized `CreateDir`s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartsV6<C> {
    pub version: u32,
    pub source_root: PathBuf,
    pub fail_policy: FailPolicy,
    #[serde(default)]
    pub retain_finished_paths: bool,
    pub lanes: Vec<QuiescentLaneState>,
    pub frames: Vec<QuiescentFrame<C>>,
}

impl<C> PartsV6<C> {
    /// Validate forward-only checkpoint invariants (strictly `version == 6`).
    ///
    /// TODO(bucket-c): Keep checkpoints light and migration-free; future cold cross-process
    /// hardening options to add here when needed:
    /// 1. Frozen policy/effect/comparator/input descriptor binding (reject resuming a paused
    ///    stream under a conflicting effect policy such as `remove_target_only` flip).
    /// 2. Structural pending-edge checks (parent/child relative path consistency, ordered
    ///    unique memberships, legal terminal vs. active lane states before I/O).
    /// 3. Lossless raw-byte encoding for non-UTF-8 Unix `OsString` / `PathBuf` names (`0xff`)
    ///    so JSON serialization never fails on native byte filenames.
    pub fn validate(&self) -> Result<(), CheckpointError> {
        if self.version != PARTS_V6_VERSION {
            return Err(CheckpointError::UnsupportedVersion {
                found: self.version,
                expected: PARTS_V6_VERSION,
            });
        }
        if self.lanes.is_empty() {
            return Err(CheckpointError::InvalidState("checkpoint contains zero lanes"));
        }
        for frame in &self.frames {
            for fl in &frame.lanes {
                if fl.lane >= self.lanes.len() {
                    return Err(CheckpointError::InvalidState("frame references out-of-range lane"));
                }
            }
            for child in &frame.pending_children {
                if !is_single_normal_component(Path::new(&child.name)) {
                    return Err(CheckpointError::InvalidState(
                        "pending child name must be a single normal basename component",
                    ));
                }
                let expected_rel = join_rel(&frame.relative, Path::new(&child.name));
                if child.relative != expected_rel {
                    return Err(CheckpointError::InvalidState(
                        "pending child relative path does not match parent frame and child name",
                    ));
                }
                for pl in &child.lanes {
                    if pl.lane >= self.lanes.len() {
                        return Err(CheckpointError::InvalidState("pending child references out-of-range lane"));
                    }
                    if self.lanes[pl.lane].is_writer && pl.open_intent.is_none() && !(pl.source_side && pl.target_side) {
                        return Err(CheckpointError::InvalidState(
                            "writer pending child missing open_intent for one-sided edge",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Outcome of [`QuiescentSync::pause`] or [`QuiescentSync::drain_and_pause`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PauseStatus<C> {
    /// Emitted at a genuine quiescent paired boundary (or completed traversal).
    Paused(PartsV6<C>),
    /// Refused without performing any extra writes because at least one lane is inside
    /// a pinned region (`ExpandStage`, `LazyConditional`, `RemoveDir`, `PrivateStage`,
    /// or unfinalized `CreateDir`) or unwinding via `Step::Cleanup`.
    BusyPinnedRegion,
}

/// Opt-in quiescent-only checkpoint wrapper over [`SyncStream`].
pub struct QuiescentSync<P: ObservationPolicy, E: EffectPolicy<P::Context>> {
    stream: SyncStream<P, E>,
}

impl<P: ObservationPolicy, E: EffectPolicy<P::Context>> QuiescentSync<P, E> {
    pub fn bind(
        obs_policy: P,
        effect_policy: E,
        source_root: impl Into<PathBuf>,
        lanes: Vec<StreamLaneSpec>,
        config: SyncStreamConfig,
    ) -> Result<Self, WalkerError> {
        Ok(Self {
            stream: SyncStream::bind(obs_policy, effect_policy, source_root, lanes, config)?,
        })
    }

    pub fn from_stream(stream: SyncStream<P, E>) -> Self {
        Self { stream }
    }

    pub fn stream(&self) -> &SyncStream<P, E> {
        &self.stream
    }

    pub fn stream_mut(&mut self) -> &mut SyncStream<P, E> {
        &mut self.stream
    }

    pub fn into_stream(self) -> SyncStream<P, E> {
        self.stream
    }

    pub fn into_report(self) -> StreamSyncReport {
        self.stream.into_report()
    }

    /// Build a non-consuming point-in-time [`StreamSyncReport`] folding open frames' progress
    /// accurately without consuming or finishing the stream.
    pub fn report_snapshot(&self) -> StreamSyncReport {
        self.stream.report_snapshot()
    }

    pub fn is_finished(&self) -> bool {
        self.stream.is_finished()
    }

    /// Returns `true` if the walker is currently inside a pinned region where hard `pause()`
    /// must return `PauseStatus::BusyPinnedRegion`.
    pub fn is_pinned(&self) -> bool {
        self.stream.is_pinned()
    }

    /// Returns `true` if the very next [`Self::step_once`] would enter a pinned pending child
    /// (`CreateDir`, `CreateIfNeeded`, `Expand`, `RemoveDir`, or `Visible` with `desired_mode`).
    pub fn next_step_would_enter_pinned(&self) -> bool {
        self.stream.next_step_would_enter_pinned()
    }

    /// Advance one `Walker::next_step()` step.
    pub fn step_once(&mut self) -> Result<bool, WalkerError> {
        self.stream.step_once()
    }

    /// Safely suppress all unentered pending child descents for `lane` on the current top
    /// visited frame. Delegates to [`SyncStream::prune_pending_children`].
    pub fn prune_pending_children(&mut self, lane: usize) -> usize {
        self.stream.prune_pending_children(lane)
    }

    /// Abort all active lanes without admitting fresh work, unwind started scopes, and
    /// return any secondary cleanup errors encountered during unwinding.
    pub fn abort_and_drain(&mut self, reason: impl Into<String>) -> Result<Vec<LaneError>, WalkerError> {
        self.stream.abort_and_drain(reason)
    }

    /// Hard pause: succeeds ONLY at a quiescent paired boundary (or completion).
    /// Inside a pinned region, returns [`PauseStatus::BusyPinnedRegion`] with ZERO extra writes.
    pub fn pause(&self) -> PauseStatus<P::Context> {
        if self.is_pinned() {
            return PauseStatus::BusyPinnedRegion;
        }
        PauseStatus::Paused(self.snapshot_quiescent())
    }

    /// Draining pause: if currently inside a pinned region, continues stepping until the
    /// pinned region settles through its closing `Step::Finish` (or `Step::Cleanup`), and
    /// then emits a valid resumable [`PartsV6`].
    pub fn drain_and_pause(&mut self) -> Result<PartsV6<P::Context>, WalkerError> {
        while self.is_pinned() {
            if !self.stream.step_once()? {
                break;
            }
        }
        Ok(self.snapshot_quiescent())
    }

    /// Validate a [`PartsV6`] checkpoint (`version == 6`, zero migration code) and resume
    /// cleanly in a brand-new `Walker` with freshly re-admitted routes.
    pub fn resume(
        parts: PartsV6<P::Context>,
        obs_policy: P,
        effect_policy: E,
        walker_config: WalkerConfig,
    ) -> Result<Self, CheckpointError> {
        parts.validate()?;

        let target_roots: Vec<PathBuf> = parts.lanes.iter().map(|l| l.target_root.clone()).collect();
        let outcomes: Vec<LaneOutcome> = parts.lanes.iter().map(|l| l.outcome.clone().into()).collect();
        let lane_modes: Vec<LaneMode> = parts
            .lanes
            .iter()
            .map(|l| {
                if l.is_writer {
                    LaneMode::Writer(ScopeOptions {
                        copy_policy: l.copy_policy.into(),
                        publication: l.publication,
                        postcheck: l.postcheck.into(),
                        xattr_policy: l.xattr_policy,
                        conform_existing_root_xattrs: l.conform_existing_root_xattrs,
                        faults: StreamFaults::none(),
                    })
                } else {
                    LaneMode::ReadOnly
                }
            })
            .collect();
        let lane_states: Vec<StreamLaneState> = parts
            .lanes
            .iter()
            .zip(lane_modes.iter())
            .map(|(l, mode)| StreamLaneState {
                mode: mode.clone(),
                target_root: l.target_root.clone(),
                accounting: ScopeAccounting {
                    progress: l.progress.clone().into(),
                    local_completed: l.local_completed.max(l.visible_completed + l.unpublished_aborted),
                    visible_completed: l.visible_completed,
                    provisional_completed: 0,
                    unpublished_aborted: l.unpublished_aborted,
                    published_roots: l.published_roots,
                    lazy_ancestors_materialized: l.lazy_ancestors_materialized,
                    planned: l.planned,
                    policy: Policy {
                        satisfied: false,
                        deviated: l.policy_deviated,
                        retained: l.policy_retained,
                        excluded: l.policy_excluded,
                    },
                    caller_pruned_children: 0,
                    renewed_owned: l.renewed_owned,
                    staging_slots_created: l.staging_slots_created,
                    retained_permissions_set: l.retained_permissions_set,
                    xattrs_conformed: l.xattrs_conformed,
                },
                ro_counts: l.read_only_counts.clone(),
                finished_dirs: l.finished_dirs.max(l.finishes.len()),
                finishes: l.finishes.clone(),
                cleanups: Vec::new(),
                materialized_lazy_ancestors: l.materialized_lazy_ancestors.clone(),
                last_coverage: None,
                primary_effect_error: None,
                observed: None,
                observed_recipe: ObservedRecipe::None,
                caller_pruned_children: 0,
            })
            .collect();

        type PendingChildIntents = Vec<(usize, Option<SavedOpenIntent>)>;
        let pending_intents: Vec<Vec<PendingChildIntents>> = parts
            .frames
            .iter()
            .map(|f| {
                f.pending_children
                    .iter()
                    .map(|c| c.lanes.iter().map(|l| (l.lane, l.open_intent.clone())).collect())
                    .collect()
            })
            .collect();

        let snap_frames: Vec<SnapshotFrame<P::Context>> = parts
            .frames
            .into_iter()
            .map(|f| SnapshotFrame {
                relative: f.relative,
                unvisited: f.unvisited,
                lanes: f
                    .lanes
                    .into_iter()
                    .map(|l| SnapshotLane {
                        lane: l.lane,
                        sides: Sides {
                            source: l.source_side,
                            target: l.target_side,
                        },
                        context: l.context,
                        pruned_children: l.pruned_children,
                        visited: l.visited,
                    })
                    .collect(),
                pending_children: f
                    .pending_children
                    .into_iter()
                    .map(|c| SnapshotPendingChild {
                        name: c.name,
                        relative: c.relative,
                        lanes: c
                            .lanes
                            .into_iter()
                            .map(|l| SnapshotLane {
                                lane: l.lane,
                                sides: Sides {
                                    source: l.source_side,
                                    target: l.target_side,
                                },
                                context: l.context,
                                pruned_children: l.pruned_children,
                                visited: l.visited,
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect();

        let any_writer = parts.lanes.iter().any(|l| l.is_writer);
        #[cfg(feature = "parallel")]
        let mut walker_config = walker_config;
        #[cfg(feature = "parallel")]
        if any_writer {
            // Match `SyncStream::bind`: whenever any resumed lane is a writer, keep
            // target-side speculative prefetch strictly sealed.
            walker_config.seal_target_prefetch = true;
        }
        let _ = any_writer;
        let route_validation = walker_config.route_validation;
        let cached_umask = super::scope::read_process_umask();
        let modes_ref = &lane_modes;
        let roots_ref = &target_roots;
        let walker = Walker::resume_from_snapshot_with_pending(
            obs_policy,
            parts.source_root,
            target_roots.clone(),
            outcomes,
            snap_frames,
            |lane, rel, _sides, _ctx| match &modes_ref[lane] {
                LaneMode::ReadOnly => LaneFrame::read_only(),
                LaneMode::Writer(opts) => {
                    let abs = join_rel(&roots_ref[lane], rel);
                    LaneFrame::writer(StreamScope::visible_at_with_umask(rel.to_path_buf(), abs, opts.clone(), cached_umask))
                }
            },
            |frame_idx, child_idx, lane, _rel, _sides, _ctx| match &modes_ref[lane] {
                LaneMode::ReadOnly => LaneFrame::read_only(),
                LaneMode::Writer(_) => {
                    let intent = pending_intents
                        .get(frame_idx)
                        .and_then(|fc| fc.get(child_idx))
                        .and_then(|lanes| lanes.iter().find(|(id, _)| *id == lane))
                        .and_then(|(_, intent)| intent.clone())
                        .map(ChildOpenIntent::from)
                        .unwrap_or(ChildOpenIntent::Visible {
                            desired_mode: None,
                            desired_xattrs: None,
                        });
                    LaneFrame::pending_writer(intent)
                }
            },
            |_lane, _rel| ReadOnlyCounts::default(),
            walker_config,
        )?;

        Ok(Self {
            stream: SyncStream::from_resumed(
                walker,
                effect_policy,
                parts.fail_policy,
                parts.retain_finished_paths,
                route_validation,
                lane_states,
            ),
        })
    }

    pub fn run_to_completion(self) -> Result<StreamSyncReport, WalkerError> {
        self.stream.run_to_completion()
    }

    fn snapshot_quiescent(&self) -> PartsV6<P::Context> {
        let outcomes = self.stream.walker().outcomes();
        let stream_lanes = self.stream.lanes();

        let mut lanes = Vec::with_capacity(stream_lanes.len());
        for (lane, lane_state) in stream_lanes.iter().enumerate() {
            let mut acc = lane_state.accounting.clone();
            for (_, state) in self.stream.walker().open_frame_states(lane) {
                if let LaneFrame::Writer(scope) = state {
                    scope.fold_into_snapshot_accounting(&mut acc);
                }
            }
            let mut ro = lane_state.ro_counts.clone();
            for (_, frame_ro) in self.stream.walker().open_frame_accs(lane) {
                ro.merge_from(frame_ro);
            }

            let (is_writer, copy_policy, publication, postcheck, xattr_policy, conform_existing_root_xattrs) = match &lane_state.mode {
                LaneMode::ReadOnly => (
                    false,
                    SavedCopyPolicy::Copy,
                    PublicationPolicy::VisibleDirect,
                    SavedPostcheck::None,
                    XattrSyncPolicy::Disabled,
                    false,
                ),
                LaneMode::Writer(opts) => (
                    true,
                    opts.copy_policy.into(),
                    opts.publication,
                    opts.postcheck.into(),
                    opts.xattr_policy,
                    opts.conform_existing_root_xattrs,
                ),
            };

            lanes.push(QuiescentLaneState {
                target_root: lane_state.target_root.clone(),
                is_writer,
                copy_policy,
                publication,
                postcheck,
                xattr_policy,
                conform_existing_root_xattrs,
                outcome: (&outcomes[lane]).into(),
                progress: (&acc.progress).into(),
                local_completed: acc.local_completed,
                visible_completed: acc.visible_completed,
                unpublished_aborted: acc.unpublished_aborted,
                published_roots: acc.published_roots,
                lazy_ancestors_materialized: acc.lazy_ancestors_materialized,
                planned: acc.planned,
                policy_deviated: acc.policy.deviated,
                policy_retained: acc.policy.retained,
                policy_excluded: acc.policy.excluded,
                renewed_owned: acc.renewed_owned,
                staging_slots_created: acc.staging_slots_created,
                retained_permissions_set: acc.retained_permissions_set,
                xattrs_conformed: acc.xattrs_conformed,
                read_only_counts: ro,
                finished_dirs: lane_state.finished_dirs,
                finishes: lane_state.finishes.clone(),
                materialized_lazy_ancestors: lane_state.materialized_lazy_ancestors.clone(),
            });
        }

        let frames = self
            .stream
            .walker()
            .snapshot_frames()
            .into_iter()
            .enumerate()
            .map(|(frame_idx, f)| QuiescentFrame {
                relative: f.relative,
                unvisited: f.unvisited,
                lanes: f
                    .lanes
                    .into_iter()
                    .map(|l| QuiescentFrameLane {
                        lane: l.lane,
                        source_side: l.sides.source,
                        target_side: l.sides.target,
                        context: l.context,
                        pruned_children: l.pruned_children,
                        visited: l.visited,
                        open_intent: None,
                    })
                    .collect(),
                pending_children: f
                    .pending_children
                    .into_iter()
                    .enumerate()
                    .map(|(child_idx, c)| QuiescentPendingChild {
                        name: c.name,
                        relative: c.relative,
                        lanes: c
                            .lanes
                            .into_iter()
                            .map(|l| {
                                let open_intent = self
                                    .stream
                                    .walker()
                                    .pending_child_state(frame_idx, child_idx, l.lane)
                                    .and_then(LaneFrame::as_pending_intent)
                                    .map(SavedOpenIntent::from);
                                QuiescentFrameLane {
                                    lane: l.lane,
                                    source_side: l.sides.source,
                                    target_side: l.sides.target,
                                    context: l.context,
                                    pruned_children: l.pruned_children,
                                    visited: l.visited,
                                    open_intent,
                                }
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect();

        PartsV6 {
            version: PARTS_V6_VERSION,
            source_root: self.stream.source_root().to_path_buf(),
            fail_policy: self.stream.fail_policy,
            retain_finished_paths: self.stream.retain_finished_paths(),
            lanes,
            frames,
        }
    }
}

fn is_single_normal_component(path: &Path) -> bool {
    let mut comps = path.components();
    matches!(comps.next(), Some(std::path::Component::Normal(_))) && comps.next().is_none()
}

fn join_rel(root: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}
