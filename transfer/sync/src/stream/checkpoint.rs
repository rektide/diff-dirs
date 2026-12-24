//! Opt-in quiescent-only continuation (`QuiescentSync` / `PartsV7`).
//!
//! - Forward-only (`version == 7`): rejects any other version (including legacy v6/v5) cleanly
//!   with ZERO migration shims so older checkpoints lacking accumulated focus, caller-abandonment,
//!   or observed-summary fields can never silently invent completeness or satisfaction.
//! - Live metadata, `AcquisitionCell`s, `StreamScope`s, `AdmittedRoute`s, FDs, `ExpandStage`s,
//!   `LazyConditional` chains, `RemoveDir`s, and unfinalized `CreateDir`s NEVER cross a
//!   checkpoint boundary.
//! - `pause()` inside a pinned region returns `PauseStatus::BusyPinnedRegion` with 0 extra writes.
//! - `drain_and_pause()` settles the pinned region through its closing `Step::Finish` before
//!   emitting a serializable `PartsV7`.
//! - `resume(PartsV7)` validates `version == 7` and re-admits all active-ancestry routes afresh
//!   in a brand-new `Walker`.
//! - In-process [`SyncStream`] callers pay ZERO checkpoint cost.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use diff_dirs_tree_compare::{
    Coverage, LaneError, LaneOutcome, ScanState, SnapshotFrame, SnapshotLane, SnapshotPendingChild,
    Summary, Walker, WalkerConfig, WalkerError,
};
use diff_dirs_tree_inspect::observation::{
    DeclaredDirectory, DeclaredEntry, DeclaredRole, DirectoryInput, FocusedEntry,
    ObservationPolicy, ObservedRecipe, Sides,
};
use diff_dirs_tree_inspect::{
    AddedRemoved, ChangedAddedRemoved, ComparisonRecipe, EntryCounts, Kind, SemanticId,
};
use serde::{Deserialize, Serialize};

use crate::Postcheck;
use crate::model::{CopyPolicy, Policy, Progress};

use super::policy::{
    CreateMode, DesiredXattrs, EffectError, EffectErrorKind, EffectPolicy, FailPolicy,
    FailureDisposition, FailureSide, PublicationPolicy, SharingAccounting, XattrSyncPolicy,
};
use super::scope::{
    ChildOpenIntent, LaneFrame, ObsTrack, ScopeAccounting, ScopeOptions, StreamFaults, StreamScope,
};
use super::{
    CleanupEvent, LaneMode, ReadOnlyCounts, StreamLaneSpec, StreamLaneState, StreamSyncReport,
    SyncStream, SyncStreamConfig,
};

mod native_wire {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

    #[derive(Serialize, Deserialize)]
    #[serde(tag = "platform", content = "units", rename_all = "snake_case")]
    enum NativeUnits {
        Unix(Vec<u8>),
        Windows(Vec<u16>),
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NativeUnitsOrStr {
        Tagged(NativeUnits),
        Utf8(String),
    }

    fn encode_os(value: &OsStr) -> NativeUnits {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            NativeUnits::Unix(value.as_bytes().to_vec())
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            NativeUnits::Windows(value.encode_wide().collect())
        }
        #[cfg(not(any(unix, windows)))]
        compile_error!("checkpoint native path wire encoding supports Unix and Windows");
    }

    fn decode_os<E: de::Error>(wire: NativeUnitsOrStr) -> Result<OsString, E> {
        match wire {
            NativeUnitsOrStr::Utf8(s) => Ok(OsString::from(s)),
            NativeUnitsOrStr::Tagged(units) => match units {
                #[cfg(unix)]
                NativeUnits::Unix(bytes) => {
                    use std::os::unix::ffi::OsStringExt;
                    Ok(OsString::from_vec(bytes))
                }
                #[cfg(windows)]
                NativeUnits::Windows(wide) => {
                    use std::os::windows::ffi::OsStringExt;
                    Ok(OsString::from_wide(&wide))
                }
                _ => Err(E::custom("foreign native path platform")),
            },
        }
    }

    pub mod path {
        use super::*;

        pub fn serialize<S: Serializer>(value: &Path, serializer: S) -> Result<S::Ok, S::Error> {
            encode_os(value.as_os_str()).serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<PathBuf, D::Error> {
            let wire = NativeUnitsOrStr::deserialize(deserializer)?;
            decode_os(wire).map(PathBuf::from)
        }
    }

    pub mod path_vec {
        use super::*;

        pub fn serialize<S: Serializer>(
            values: &[PathBuf],
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            let encoded: Vec<NativeUnits> =
                values.iter().map(|p| encode_os(p.as_os_str())).collect();
            encoded.serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Vec<PathBuf>, D::Error> {
            let wires = Vec::<NativeUnitsOrStr>::deserialize(deserializer)?;
            wires
                .into_iter()
                .map(|w| decode_os(w).map(PathBuf::from))
                .collect()
        }
    }

    pub mod os_string {
        use super::*;

        pub fn serialize<S: Serializer>(value: &OsStr, serializer: S) -> Result<S::Ok, S::Error> {
            encode_os(value).serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<OsString, D::Error> {
            let wire = NativeUnitsOrStr::deserialize(deserializer)?;
            decode_os(wire)
        }
    }

    pub mod os_string_vec {
        use super::*;

        pub fn serialize<S: Serializer>(
            values: &[OsString],
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            let encoded: Vec<NativeUnits> =
                values.iter().map(|s| encode_os(s.as_os_str())).collect();
            encoded.serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Vec<OsString>, D::Error> {
            let wires = Vec::<NativeUnitsOrStr>::deserialize(deserializer)?;
            wires.into_iter().map(decode_os).collect()
        }
    }
}

/// Canonical forward-only checkpoint format version.
///
/// Bumped strictly from 6 to 7 to persist accumulated focused-scope partiality, separate
/// caller-abandoned pruning counts, per-frame observation tracking bits, `last_coverage`,
/// and optional pre-application observed summaries across every quiescent pause cut.
pub const PARTS_V7_VERSION: u32 = 7;

/// Error raised when validating or resuming a [`PartsV7`] checkpoint.
#[derive(Debug)]
pub enum CheckpointError {
    UnsupportedVersion {
        found: u32,
        expected: u32,
    },
    InvalidState(&'static str),
    PolicyMismatch {
        field: &'static str,
        expected: String,
        found: String,
    },
    Walker(WalkerError),
}

impl std::fmt::Display for CheckpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedVersion { found, expected } => {
                write!(
                    f,
                    "unsupported checkpoint version {found} (expected {expected}; forward-only, no legacy migration)"
                )
            }
            Self::InvalidState(msg) => write!(f, "invalid checkpoint state: {msg}"),
            Self::PolicyMismatch {
                field,
                expected,
                found,
            } => {
                write!(
                    f,
                    "checkpoint {field} mismatch: saved {expected:?}, resume supplied {found:?}"
                )
            }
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

/// Serializable copy-policy tag inside [`PartsV7`].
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

/// Serializable postcheck tag inside [`PartsV7`].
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

/// Serializable mirror of [`Progress`] for [`PartsV7`].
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

/// Serializable lane error inside [`PartsV7`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLaneError {
    pub stage: String,
    #[serde(with = "native_wire::path")]
    pub relative: PathBuf,
    pub message: String,
}

/// Serializable mirror of [`CleanupEvent`] inside [`PartsV7`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCleanupEvent {
    #[serde(with = "native_wire::path")]
    pub relative: PathBuf,
    pub was_visited: bool,
}

impl From<&CleanupEvent> for SavedCleanupEvent {
    fn from(event: &CleanupEvent) -> Self {
        Self {
            relative: event.relative.clone(),
            was_visited: event.was_visited,
        }
    }
}

impl From<SavedCleanupEvent> for CleanupEvent {
    fn from(event: SavedCleanupEvent) -> Self {
        Self {
            relative: event.relative,
            was_visited: event.was_visited,
        }
    }
}

/// Serializable representation of [`EffectErrorKind`] for quiescent checkpoints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedEffectErrorKind {
    Io {
        kind: String,
        raw_os_error: Option<i32>,
    },
    Refused,
    Unsupported,
    Collision,
    InvalidChoice,
    InjectedFault,
    Other,
}

fn io_error_kind_to_str(kind: io::ErrorKind) -> &'static str {
    match kind {
        io::ErrorKind::NotFound => "not_found",
        io::ErrorKind::PermissionDenied => "permission_denied",
        io::ErrorKind::AlreadyExists => "already_exists",
        io::ErrorKind::WouldBlock => "would_block",
        io::ErrorKind::InvalidInput => "invalid_input",
        io::ErrorKind::InvalidData => "invalid_data",
        io::ErrorKind::TimedOut => "timed_out",
        io::ErrorKind::WriteZero => "write_zero",
        io::ErrorKind::Interrupted => "interrupted",
        io::ErrorKind::Unsupported => "unsupported",
        io::ErrorKind::UnexpectedEof => "unexpected_eof",
        io::ErrorKind::OutOfMemory => "out_of_memory",
        io::ErrorKind::DirectoryNotEmpty => "directory_not_empty",
        io::ErrorKind::NotADirectory => "not_a_directory",
        io::ErrorKind::IsADirectory => "is_a_directory",
        io::ErrorKind::ReadOnlyFilesystem => "read_only_filesystem",
        io::ErrorKind::CrossesDevices => "crosses_devices",
        io::ErrorKind::ResourceBusy => "resource_busy",
        io::ErrorKind::StorageFull => "storage_full",
        _ => "other",
    }
}

fn io_error_kind_from_str(s: &str) -> io::ErrorKind {
    match s {
        "not_found" => io::ErrorKind::NotFound,
        "permission_denied" => io::ErrorKind::PermissionDenied,
        "already_exists" => io::ErrorKind::AlreadyExists,
        "would_block" => io::ErrorKind::WouldBlock,
        "invalid_input" => io::ErrorKind::InvalidInput,
        "invalid_data" => io::ErrorKind::InvalidData,
        "timed_out" => io::ErrorKind::TimedOut,
        "write_zero" => io::ErrorKind::WriteZero,
        "interrupted" => io::ErrorKind::Interrupted,
        "unsupported" => io::ErrorKind::Unsupported,
        "unexpected_eof" => io::ErrorKind::UnexpectedEof,
        "out_of_memory" => io::ErrorKind::OutOfMemory,
        "directory_not_empty" => io::ErrorKind::DirectoryNotEmpty,
        "not_a_directory" => io::ErrorKind::NotADirectory,
        "is_a_directory" => io::ErrorKind::IsADirectory,
        "read_only_filesystem" => io::ErrorKind::ReadOnlyFilesystem,
        "crosses_devices" => io::ErrorKind::CrossesDevices,
        "resource_busy" => io::ErrorKind::ResourceBusy,
        "storage_full" => io::ErrorKind::StorageFull,
        _ => io::ErrorKind::Other,
    }
}

fn intern_known_stage(stage: &str) -> Option<&'static str> {
    Some(match stage {
        "select" => "select",
        "open_donor" => "open_donor",
        "open_file" => "open_file",
        "reflink_file" => "reflink_file",
        "copy_file" => "copy_file",
        "create_file_excl" => "create_file_excl",
        "truncate_fallback" => "truncate_fallback",
        "create_symlink" => "create_symlink",
        "mkdir" => "mkdir",
        "remove_leaf" => "remove_leaf",
        "remove_dir" => "remove_dir",
        "replace_unlink" => "replace_unlink",
        "replace_rename" => "replace_rename",
        "conform_metadata" => "conform_metadata",
        "conform_xattrs" => "conform_xattrs",
        "apply_xattrs" => "apply_xattrs",
        "xattrs" => "xattrs",
        "set_xattr" => "set_xattr",
        "remove_xattr" => "remove_xattr",
        "set_mtime" => "set_mtime",
        "read_source_mtime" => "read_source_mtime",
        "set_file_mtime" => "set_file_mtime",
        "verify_file_mtime" => "verify_file_mtime",
        "set_file_permissions" => "set_file_permissions",
        "restore_file_permissions" => "restore_file_permissions",
        "postcheck" => "postcheck",
        "verify_sharing" => "verify_sharing",
        "probe_pair_sharing" => "probe_pair_sharing",
        "classify_pair_inode_relation" => "classify_pair_inode_relation",
        "enrich_donor_xattrs" => "enrich_donor_xattrs",
        "enrich_target_xattrs" => "enrich_target_xattrs",
        "enrich_donor_attributes" => "enrich_donor_attributes",
        "enrich_target_attributes" => "enrich_target_attributes",
        "enrich_donor_link" => "enrich_donor_link",
        "enrich_target_link" => "enrich_target_link",
        "prepare_leaf" => "prepare_leaf",
        "stat_dir" => "stat_dir",
        "stat_private_parent" => "stat_private_parent",
        "stat_stage_dir" => "stat_stage_dir",
        "create_stage_dir" => "create_stage_dir",
        "chmod_stage_dir" => "chmod_stage_dir",
        "chmod_dir" => "chmod_dir",
        "chmod_file" => "chmod_file",
        "relax_dir" => "relax_dir",
        "restore_dir_permissions" => "restore_dir_permissions",
        "open_private_stage" => "open_private_stage",
        "publish_private_noreplace" => "publish_private_noreplace",
        "remove_private_wrapper" => "remove_private_wrapper",
        "expand_unlink_old_leaf" => "expand_unlink_old_leaf",
        "expand_publish_rename" => "expand_publish_rename",
        "collapse" => "collapse",
        "collapse_preflight" => "collapse_preflight",
        "collapse_publish_rename" => "collapse_publish_rename",
        "collapse_remove" => "collapse_remove",
        "collapse_relax_dir" => "collapse_relax_dir",
        "collapse_remove_leaf" => "collapse_remove_leaf",
        "collapse_remove_dir" => "collapse_remove_dir",
        "collapse_restore_dir_permissions" => "collapse_restore_dir_permissions",
        "collapse_rmdir" => "collapse_rmdir",
        "cleanup_lazy_dir" => "cleanup_lazy_dir",
        "cleanup_stage_dir" => "cleanup_stage_dir",
        "cleanup_staged_leaf" => "cleanup_staged_leaf",
        "cleanup_partial_file" => "cleanup_partial_file",
        "cleanup_partial_symlink" => "cleanup_partial_symlink",
        "cleanup_expand_stage" => "cleanup_expand_stage",
        "cleanup_private_wrapper" => "cleanup_private_wrapper",
        "cleanup_private_stage" => "cleanup_private_stage",
        "cleanup_restore_dir_permissions" => "cleanup_restore_dir_permissions",
        "chmod_created_dir" => "chmod_created_dir",
        "stat_created_dir" => "stat_created_dir",
        "check_source" => "check_source",
        "check_target" => "check_target",
        "clear" => "clear",
        "write" => "write",
        "clone" => "clone",
        "publish" => "publish",
        "finalize" => "finalize",
        "cleanup" => "cleanup",
        "apply" => "apply",
        "abort_all" => "abort_all",
        "abort_lane" => "abort_lane",
        "admit_route(donor)" => "admit_route(donor)",
        "admit_route(target)" => "admit_route(target)",
        "validate" => "validate",
        "validate_dir" => "validate_dir",
        "read_dir(donor)" => "read_dir(donor)",
        "read_dir(target)" => "read_dir(target)",
        "declared" => "declared",
        "lstat(donor)" => "lstat(donor)",
        "lstat(target)" => "lstat(target)",
        "read_link(donor)" => "read_link(donor)",
        "read_link(target)" => "read_link(target)",
        "read_xattrs(donor)" => "read_xattrs(donor)",
        "read_xattrs(target)" => "read_xattrs(target)",
        "shape" => "shape",
        "compare" => "compare",
        "validate_listed" => "validate_listed",
        "apply_listed" => "apply_listed",
        "finish_listed_root" => "finish_listed_root",
        "finish_listed_dir" => "finish_listed_dir",
        "finish_listed_created" => "finish_listed_created",
        "publish_listed_expand" => "publish_listed_expand",
        "finish_listed_expand" => "finish_listed_expand",
        _ => return None,
    })
}

fn restore_lane_error(saved: SavedLaneError, fallback_stage: &'static str) -> LaneError {
    if let Some(stage) = intern_known_stage(&saved.stage) {
        LaneError::new(stage, saved.relative, saved.message)
    } else if saved.stage == fallback_stage {
        LaneError::new(fallback_stage, saved.relative, saved.message)
    } else {
        LaneError::new(
            fallback_stage,
            saved.relative,
            format!("{}: {}", saved.stage, saved.message),
        )
    }
}

/// Serializable cold-path mirror of [`EffectError`] so a failed lane resumed from
/// [`PartsV7`] retains exact structured `side`, `disposition`, `kind`, `raw_os_error`,
/// `relative`, and ordered `secondary` causes without display-string parsing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedEffectError {
    pub kind: SavedEffectErrorKind,
    pub stage: String,
    #[serde(with = "native_wire::path")]
    pub relative: PathBuf,
    pub message: String,
    pub side: FailureSide,
    pub disposition: FailureDisposition,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary: Vec<SavedEffectError>,
}

impl From<&EffectError> for SavedEffectError {
    fn from(err: &EffectError) -> Self {
        let kind = match &err.kind {
            EffectErrorKind::Io { kind, raw_os_error } => SavedEffectErrorKind::Io {
                kind: io_error_kind_to_str(*kind).to_owned(),
                raw_os_error: *raw_os_error,
            },
            EffectErrorKind::Refused => SavedEffectErrorKind::Refused,
            EffectErrorKind::Unsupported => SavedEffectErrorKind::Unsupported,
            EffectErrorKind::Collision => SavedEffectErrorKind::Collision,
            EffectErrorKind::InvalidChoice => SavedEffectErrorKind::InvalidChoice,
            EffectErrorKind::InjectedFault => SavedEffectErrorKind::InjectedFault,
            EffectErrorKind::Other => SavedEffectErrorKind::Other,
        };
        Self {
            kind,
            stage: err.stage.to_owned(),
            relative: err.relative.clone(),
            message: err.message.clone(),
            side: err.side,
            disposition: err.disposition,
            secondary: err.secondary.iter().map(Self::from).collect(),
        }
    }
}

impl From<&SavedEffectError> for EffectError {
    fn from(saved: &SavedEffectError) -> Self {
        let kind = match &saved.kind {
            SavedEffectErrorKind::Io { kind, raw_os_error } => EffectErrorKind::Io {
                kind: io_error_kind_from_str(kind),
                raw_os_error: *raw_os_error,
            },
            SavedEffectErrorKind::Refused => EffectErrorKind::Refused,
            SavedEffectErrorKind::Unsupported => EffectErrorKind::Unsupported,
            SavedEffectErrorKind::Collision => EffectErrorKind::Collision,
            SavedEffectErrorKind::InvalidChoice => EffectErrorKind::InvalidChoice,
            SavedEffectErrorKind::InjectedFault => EffectErrorKind::InjectedFault,
            SavedEffectErrorKind::Other => EffectErrorKind::Other,
        };
        Self {
            kind,
            stage: intern_known_stage(&saved.stage).unwrap_or("resumed_effect"),
            relative: saved.relative.clone(),
            message: saved.message.clone(),
            side: saved.side,
            disposition: saved.disposition,
            secondary: saved.secondary.iter().map(EffectError::from).collect(),
        }
    }
}

/// Serializable lane outcome inside [`PartsV7`].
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
                primary: restore_lane_error(primary, "resumed_failure"),
                secondary_cleanup: secondary_cleanup
                    .into_iter()
                    .map(|e| restore_lane_error(e, "resumed_cleanup"))
                    .collect(),
                visible_completed,
            },
        }
    }
}

/// Serializable mirror of [`Coverage`] inside [`PartsV7`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedCoverage {
    Complete,
    Partial { pruned_children: usize },
}

impl From<Coverage> for SavedCoverage {
    fn from(c: Coverage) -> Self {
        match c {
            Coverage::Complete => Self::Complete,
            Coverage::Partial { pruned_children } => Self::Partial { pruned_children },
        }
    }
}

impl From<SavedCoverage> for Coverage {
    fn from(c: SavedCoverage) -> Self {
        match c {
            SavedCoverage::Complete => Self::Complete,
            SavedCoverage::Partial { pruned_children } => Self::Partial { pruned_children },
        }
    }
}

/// Serializable mirror of [`SemanticId`] for [`SavedObservedRecipe`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSemanticId {
    pub family: String,
    pub version: u32,
    pub parameters: Vec<u8>,
}

impl From<SemanticId> for SavedSemanticId {
    fn from(id: SemanticId) -> Self {
        Self {
            family: id.family,
            version: id.version,
            parameters: id.parameters,
        }
    }
}

impl From<&SavedSemanticId> for SemanticId {
    fn from(id: &SavedSemanticId) -> Self {
        Self {
            family: id.family.clone(),
            version: id.version,
            parameters: id.parameters.clone(),
        }
    }
}

/// Serializable mirror of [`ObservedRecipe`] inside [`SavedObservedSummary`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedObservedRecipe {
    #[default]
    None,
    Single(SavedSemanticId),
    Mixed,
}

impl From<ObservedRecipe> for SavedObservedRecipe {
    fn from(r: ObservedRecipe) -> Self {
        match r {
            ObservedRecipe::None => Self::None,
            ObservedRecipe::Single(recipe) => Self::Single(recipe.identity().into()),
            ObservedRecipe::Mixed => Self::Mixed,
        }
    }
}

impl SavedObservedRecipe {
    fn to_observed_recipe(&self) -> Result<ObservedRecipe, CheckpointError> {
        match self {
            Self::None => Ok(ObservedRecipe::None),
            Self::Mixed => Ok(ObservedRecipe::Mixed),
            Self::Single(id) => {
                let sem = SemanticId::from(id);
                let recipe = ComparisonRecipe::from_identity(&sem).map_err(|_| {
                    CheckpointError::InvalidState("invalid saved observed recipe identity")
                })?;
                Ok(ObservedRecipe::Single(recipe))
            }
        }
    }
}

/// Compact serializable mirror of an opt-in pre-application observed [`Summary`].
///
/// Only populated when `SyncStreamConfig::collect_observed_summary == true` (`None` on the
/// default streaming path, adding zero bytes to ordinary checkpoints).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedObservedSummary {
    pub scoped: bool,
    pub excluded: u64,
    pub planned: u64,
    pub deviated: u64,
    pub retained: u64,
    pub recipe: SavedObservedRecipe,
    pub equal: u64,
    pub different: u64,
    pub not_assessed: u64,
    pub unsupported: u64,
    pub unresolved: u64,
    pub stopped_paired: u64,
    pub files_changed: u64,
    pub files_added: u64,
    pub files_removed: u64,
    pub dirs_added: u64,
    pub dirs_removed: u64,
    pub examined_directories: u64,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "native_wire::path_vec"
    )]
    pub topmost_divergent: Vec<PathBuf>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "native_wire::path_vec"
    )]
    pub changed_dirs: Vec<PathBuf>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "native_wire::path_vec"
    )]
    pub pruned: Vec<PathBuf>,
}

impl SavedObservedSummary {
    fn from_summary(summary: &Summary, recipe: ObservedRecipe) -> Self {
        Self {
            scoped: summary.scoped,
            excluded: summary.excluded,
            planned: summary.planned,
            deviated: summary.deviated,
            retained: summary.retained,
            recipe: recipe.into(),
            equal: summary.equal,
            different: summary.different,
            not_assessed: summary.not_assessed,
            unsupported: summary.unsupported,
            unresolved: summary.unresolved,
            stopped_paired: summary.stopped_paired,
            files_changed: summary.counts.files.changed,
            files_added: summary.counts.files.added,
            files_removed: summary.counts.files.removed,
            dirs_added: summary.counts.dirs.added,
            dirs_removed: summary.counts.dirs.removed,
            examined_directories: summary.examined_directories,
            topmost_divergent: summary.topmost_divergent.clone(),
            changed_dirs: summary.changed_dirs.clone(),
            pruned: summary.pruned.clone(),
        }
    }

    fn into_summary_and_recipe(self) -> Result<(Summary, ObservedRecipe), CheckpointError> {
        let recipe = self.recipe.to_observed_recipe()?;
        let summary = Summary {
            scoped: self.scoped,
            excluded: self.excluded,
            planned: self.planned,
            deviated: self.deviated,
            retained: self.retained,
            comparator: recipe.single().map(ComparisonRecipe::identity),
            equal: self.equal,
            different: self.different,
            not_assessed: self.not_assessed,
            unsupported: self.unsupported,
            unresolved: self.unresolved,
            stopped_paired: self.stopped_paired,
            counts: EntryCounts {
                files: ChangedAddedRemoved {
                    changed: self.files_changed,
                    added: self.files_added,
                    removed: self.files_removed,
                },
                dirs: AddedRemoved {
                    added: self.dirs_added,
                    removed: self.dirs_removed,
                },
            },
            topmost_divergent: self.topmost_divergent,
            changed_dirs: self.changed_dirs,
            examined_directories: self.examined_directories,
            state: ScanState::Incomplete,
            pruned: self.pruned,
        };
        Ok((summary, recipe))
    }
}

/// Per-lane quiescent state persisted inside [`PartsV7`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentLaneState {
    #[serde(with = "native_wire::path")]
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
    pub caller_pruned_children: usize,
    pub renewed_owned: usize,
    pub staging_slots_created: usize,
    pub retained_permissions_set: u64,
    #[serde(default)]
    pub xattrs_conformed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharing: Option<Box<SharingAccounting>>,
    pub read_only_counts: ReadOnlyCounts,
    #[serde(default)]
    pub finished_dirs: usize,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "native_wire::path_vec"
    )]
    pub finishes: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cleanups: Vec<SavedCleanupEvent>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "native_wire::path_vec"
    )]
    pub materialized_lazy_ancestors: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_coverage: Option<SavedCoverage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<SavedObservedSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_effect_error: Option<SavedEffectError>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_cleanup_errors: Vec<SavedEffectError>,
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

/// Serializable mirror of [`DesiredXattrs`] stored on pending child edges in [`PartsV7`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDesiredXattrs {
    pub policy: XattrSyncPolicy,
    pub entries: Vec<(Vec<u8>, Vec<u8>)>,
}

impl From<&DesiredXattrs> for SavedDesiredXattrs {
    fn from(d: &DesiredXattrs) -> Self {
        Self {
            policy: d.policy,
            entries: d
                .xattrs
                .iter()
                .map(|(k, v)| (k.to_vec(), v.to_vec()))
                .collect(),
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

/// Serializable mirror of inert [`ChildOpenIntent`] stored on pending child edges in [`PartsV7`].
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
    pub caller_pruned_children: usize,
    #[serde(default)]
    pub stopped_paired_children: usize,
    pub focused_scope: bool,
    pub obs_flags: u8,
    pub visited: bool,
    /// Inert opening obligation for unentered pending writer child edges (`None` on active frames and readers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_intent: Option<SavedOpenIntent>,
    /// Observed `.diff-dirs-stage-*` sibling names in this parent directory for this lane,
    /// stored ONCE per `(parent_frame, lane)` with pending private `CreateDir` children and
    /// restored as a single shared `Arc<[OsString]>` (no relist!).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "native_wire::os_string_vec"
    )]
    pub reserved_stage_names: Vec<OsString>,
}

/// Serializable unentered paired child coordinate inside a [`QuiescentFrame`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentPendingChild<C> {
    #[serde(with = "native_wire::os_string")]
    pub name: OsString,
    #[serde(with = "native_wire::path")]
    pub relative: PathBuf,
    pub lanes: Vec<QuiescentFrameLane<C>>,
}

/// Serializable quiescent paired frame on the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuiescentFrame<C> {
    #[serde(with = "native_wire::path")]
    pub relative: PathBuf,
    pub unvisited: bool,
    pub lanes: Vec<QuiescentFrameLane<C>>,
    pub pending_children: Vec<QuiescentPendingChild<C>>,
}

/// Forward-only quiescent-only continuation checkpoint (`version == 7`).
///
/// Never carries live FDs, `AdmittedRoute`s, `AcquisitionCell`s, `StreamScope`s,
/// `ExpandStage`s, `LazyConditional` chains, `RemoveDir`s, or unfinalized `CreateDir`s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartsV7<C> {
    pub version: u32,
    #[serde(with = "native_wire::path")]
    pub source_root: PathBuf,
    pub fail_policy: FailPolicy,
    #[serde(default)]
    pub retain_finished_paths: bool,
    /// Canonical blake3 fingerprint of the bound [`DirectoryInput`] checked before resuming.
    pub input_fingerprint: String,
    /// Optional descriptor reported by `ObservationPolicy::policy_descriptor()` at pause time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation_policy: Option<String>,
    /// Optional descriptor reported by `EffectPolicy::policy_descriptor()` at pause time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect_policy: Option<String>,
    /// Optional caller-supplied policy/input identity from `SyncStreamConfig::policy_identity`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_identity: Option<String>,
    pub lanes: Vec<QuiescentLaneState>,
    pub frames: Vec<QuiescentFrame<C>>,
}

impl<C> PartsV7<C> {
    /// Validate forward-only checkpoint invariants (strictly `version == 7`).
    pub fn validate(&self) -> Result<(), CheckpointError> {
        if self.version != PARTS_V7_VERSION {
            return Err(CheckpointError::UnsupportedVersion {
                found: self.version,
                expected: PARTS_V7_VERSION,
            });
        }
        if !self.source_root.is_absolute() {
            return Err(CheckpointError::InvalidState(
                "checkpoint source_root must be absolute",
            ));
        }
        if self.input_fingerprint.is_empty() {
            return Err(CheckpointError::InvalidState(
                "checkpoint missing directory input fingerprint",
            ));
        }
        if self.lanes.is_empty() {
            return Err(CheckpointError::InvalidState(
                "checkpoint contains zero lanes",
            ));
        }
        for lane in &self.lanes {
            if !lane.target_root.is_absolute() {
                return Err(CheckpointError::InvalidState(
                    "checkpoint lane target_root must be absolute",
                ));
            }
            if let Some(obs) = &lane.observed {
                let _ = obs.recipe.to_observed_recipe()?;
            }
        }
        for frame in &self.frames {
            for fl in &frame.lanes {
                if fl.lane >= self.lanes.len() {
                    return Err(CheckpointError::InvalidState(
                        "frame references out-of-range lane",
                    ));
                }
                if fl.caller_pruned_children > fl.pruned_children {
                    return Err(CheckpointError::InvalidState(
                        "frame caller_pruned_children cannot exceed pruned_children",
                    ));
                }
                if (fl.obs_flags & !0x0f) != 0 {
                    return Err(CheckpointError::InvalidState(
                        "frame contains invalid obs_flags bits",
                    ));
                }
                for reserved in &fl.reserved_stage_names {
                    if !is_single_normal_component(Path::new(reserved)) {
                        return Err(CheckpointError::InvalidState(
                            "reserved stage name must be a single normal basename component",
                        ));
                    }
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
                        return Err(CheckpointError::InvalidState(
                            "pending child references out-of-range lane",
                        ));
                    }
                    if (pl.obs_flags & !0x0f) != 0 {
                        return Err(CheckpointError::InvalidState(
                            "pending child contains invalid obs_flags bits",
                        ));
                    }
                    if self.lanes[pl.lane].is_writer
                        && pl.open_intent.is_none()
                        && !(pl.source_side && pl.target_side)
                    {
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
    Paused(PartsV7<C>),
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
    pub fn abort_and_drain(
        &mut self,
        reason: impl Into<String>,
    ) -> Result<Vec<LaneError>, WalkerError> {
        self.stream.abort_and_drain(reason)
    }

    fn validate_bound_roots(&self) -> Result<(), CheckpointError> {
        if !self.stream.source_root().is_absolute() {
            return Err(CheckpointError::InvalidState(
                "bound source_root must be absolute",
            ));
        }
        for lane in self.stream.lanes() {
            if !lane.target_root.is_absolute() {
                return Err(CheckpointError::InvalidState(
                    "bound lane target_root must be absolute",
                ));
            }
        }
        Ok(())
    }

    /// Hard pause: succeeds ONLY at a quiescent paired boundary (or completion).
    /// Inside a pinned region, returns [`PauseStatus::BusyPinnedRegion`] with ZERO extra writes.
    /// Rejects any stream whose bound `source_root` or lane `target_root` is relative.
    pub fn pause(&self) -> Result<PauseStatus<P::Context>, CheckpointError> {
        self.validate_bound_roots()?;
        if self.is_pinned() {
            return Ok(PauseStatus::BusyPinnedRegion);
        }
        Ok(PauseStatus::Paused(self.snapshot_quiescent()))
    }

    /// Draining pause: if currently inside a pinned region, continues stepping until the
    /// pinned region settles through its closing `Step::Finish` (or `Step::Cleanup`), and
    /// then emits a valid resumable [`PartsV7`].
    pub fn drain_and_pause(&mut self) -> Result<PartsV7<P::Context>, CheckpointError> {
        self.validate_bound_roots()?;
        while self.is_pinned() {
            if !self.stream.step_once()? {
                break;
            }
        }
        Ok(self.snapshot_quiescent())
    }

    /// Validate a [`PartsV7`] checkpoint (`version == 7`, zero migration code) and resume
    /// cleanly in a brand-new `Walker` with freshly re-admitted routes.
    ///
    /// Rejects any mismatch in `DirectoryInput`, `ObservationPolicy::policy_descriptor()`,
    /// `EffectPolicy::policy_descriptor()`, or `policy_identity` BEFORE admitting routes
    /// or touching the filesystem.
    pub fn resume(
        parts: PartsV7<P::Context>,
        obs_policy: P,
        effect_policy: E,
        walker_config: WalkerConfig,
    ) -> Result<Self, CheckpointError> {
        Self::resume_with_policy_identity(parts, obs_policy, effect_policy, walker_config, None)
    }

    /// Validate a [`PartsV7`] checkpoint alongside an explicit caller-owned `policy_identity`
    /// and resume cleanly in a brand-new `Walker`.
    pub fn resume_with_policy_identity(
        parts: PartsV7<P::Context>,
        obs_policy: P,
        effect_policy: E,
        walker_config: WalkerConfig,
        policy_identity: Option<String>,
    ) -> Result<Self, CheckpointError> {
        parts.validate()?;

        let current_input_fp = directory_input_fingerprint(&walker_config.input);
        if parts.input_fingerprint != current_input_fp {
            return Err(CheckpointError::PolicyMismatch {
                field: "directory_input",
                expected: parts.input_fingerprint,
                found: current_input_fp,
            });
        }
        let current_obs_desc = obs_policy.policy_descriptor();
        if parts.observation_policy != current_obs_desc {
            return Err(CheckpointError::PolicyMismatch {
                field: "observation_policy",
                expected: parts
                    .observation_policy
                    .unwrap_or_else(|| "<none>".to_owned()),
                found: current_obs_desc.unwrap_or_else(|| "<none>".to_owned()),
            });
        }
        let current_eff_desc = effect_policy.policy_descriptor();
        if parts.effect_policy != current_eff_desc {
            return Err(CheckpointError::PolicyMismatch {
                field: "effect_policy",
                expected: parts.effect_policy.unwrap_or_else(|| "<none>".to_owned()),
                found: current_eff_desc.unwrap_or_else(|| "<none>".to_owned()),
            });
        }
        if parts.policy_identity != policy_identity {
            return Err(CheckpointError::PolicyMismatch {
                field: "policy_identity",
                expected: parts.policy_identity.unwrap_or_else(|| "<none>".to_owned()),
                found: policy_identity.unwrap_or_else(|| "<none>".to_owned()),
            });
        }

        let target_roots: Vec<PathBuf> =
            parts.lanes.iter().map(|l| l.target_root.clone()).collect();
        let outcomes: Vec<LaneOutcome> = parts
            .lanes
            .iter()
            .map(|l| l.outcome.clone().into())
            .collect();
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
        let mut lane_states: Vec<StreamLaneState> = Vec::with_capacity(parts.lanes.len());
        for (l, mode) in parts.lanes.iter().zip(lane_modes.iter()) {
            let (observed, observed_recipe) = match l.observed.clone() {
                Some(saved) => {
                    let (summary, recipe) = saved.into_summary_and_recipe()?;
                    (Some(summary), recipe)
                }
                None => (None, ObservedRecipe::None),
            };
            lane_states.push(StreamLaneState {
                mode: mode.clone(),
                target_root: l.target_root.clone(),
                accounting: ScopeAccounting {
                    progress: l.progress.clone().into(),
                    local_completed: l
                        .local_completed
                        .max(l.visible_completed + l.unpublished_aborted),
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
                    sharing: l.sharing.clone(),
                },
                ro_counts: l.read_only_counts.clone(),
                finished_dirs: l.finished_dirs.max(l.finishes.len()),
                finishes: l.finishes.clone(),
                cleanups: l.cleanups.iter().cloned().map(CleanupEvent::from).collect(),
                materialized_lazy_ancestors: l.materialized_lazy_ancestors.clone(),
                last_coverage: l.last_coverage.map(Coverage::from),
                primary_effect_error: l.primary_effect_error.as_ref().map(EffectError::from),
                secondary_cleanup_errors: l
                    .secondary_cleanup_errors
                    .iter()
                    .map(EffectError::from)
                    .collect(),
                observed,
                observed_recipe,
                caller_pruned_children: l.caller_pruned_children,
            });
        }

        let open_obs_flags: Vec<(PathBuf, Vec<(usize, u8)>)> = parts
            .frames
            .iter()
            .map(|f| {
                (
                    f.relative.clone(),
                    f.lanes.iter().map(|l| (l.lane, l.obs_flags)).collect(),
                )
            })
            .collect();

        let frame_reserved_stage_names: Vec<Vec<(usize, std::sync::Arc<[OsString]>)>> = parts
            .frames
            .iter()
            .map(|f| {
                f.lanes
                    .iter()
                    .filter(|l| !l.reserved_stage_names.is_empty())
                    .map(|l| {
                        (
                            l.lane,
                            std::sync::Arc::<[OsString]>::from(l.reserved_stage_names.clone()),
                        )
                    })
                    .collect()
            })
            .collect();

        type PendingChildMeta = Vec<(usize, Option<SavedOpenIntent>, u8)>;
        let pending_meta: Vec<Vec<PendingChildMeta>> = parts
            .frames
            .iter()
            .map(|f| {
                f.pending_children
                    .iter()
                    .map(|c| {
                        c.lanes
                            .iter()
                            .map(|l| (l.lane, l.open_intent.clone(), l.obs_flags))
                            .collect()
                    })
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
                        caller_pruned_children: l.caller_pruned_children,
                        stopped_paired_children: l.stopped_paired_children,
                        focused_scope: l.focused_scope,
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
                                caller_pruned_children: l.caller_pruned_children,
                                stopped_paired_children: l.stopped_paired_children,
                                focused_scope: l.focused_scope,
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
        let open_obs_ref = &open_obs_flags;
        let walker = Walker::resume_from_snapshot_with_pending(
            obs_policy,
            parts.source_root,
            target_roots.clone(),
            outcomes,
            snap_frames,
            |lane, rel, _sides, _ctx| {
                let obs = open_obs_ref
                    .iter()
                    .find(|(f_rel, _)| f_rel == rel)
                    .and_then(|(_, lanes)| lanes.iter().find(|(id, _)| *id == lane))
                    .map_or(ObsTrack::new(), |(_, bits)| ObsTrack::from_bits(*bits));
                match &modes_ref[lane] {
                    LaneMode::ReadOnly => LaneFrame::read_only_with_obs(obs),
                    LaneMode::Writer(opts) => {
                        let abs = join_rel(&roots_ref[lane], rel);
                        let mut scope = StreamScope::visible_at_with_umask(
                            rel.to_path_buf(),
                            abs,
                            opts.clone(),
                            cached_umask,
                        );
                        scope.set_obs_track(obs);
                        LaneFrame::writer(scope)
                    }
                }
            },
            |frame_idx, child_idx, lane, _rel, _sides, _ctx| {
                let entry = pending_meta
                    .get(frame_idx)
                    .and_then(|fc| fc.get(child_idx))
                    .and_then(|lanes| lanes.iter().find(|(id, _, _)| *id == lane));
                match &modes_ref[lane] {
                    LaneMode::ReadOnly => {
                        let obs = entry
                            .map_or(ObsTrack::new(), |(_, _, bits)| ObsTrack::from_bits(*bits));
                        LaneFrame::read_only_with_obs(obs)
                    }
                    LaneMode::Writer(opts) => {
                        let mut intent = entry
                            .and_then(|(_, intent, _)| intent.clone())
                            .map(ChildOpenIntent::from)
                            .unwrap_or(ChildOpenIntent::Visible {
                                desired_mode: None,
                                desired_xattrs: None,
                            });
                        if let ChildOpenIntent::CreateDir {
                            create_mode,
                            avoid_stage_names,
                            ..
                        } = &mut intent
                            && create_mode.resolve_publication_policy(opts.publication)
                                != PublicationPolicy::VisibleDirect
                        {
                            *avoid_stage_names = frame_reserved_stage_names
                                .get(frame_idx)
                                .and_then(|lanes| lanes.iter().find(|(id, _)| *id == lane))
                                .map(|(_, names)| std::sync::Arc::clone(names));
                        }
                        LaneFrame::pending_writer(intent)
                    }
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
                policy_identity,
                lane_states,
            ),
        })
    }

    pub fn run_to_completion(self) -> Result<StreamSyncReport, WalkerError> {
        self.stream.run_to_completion()
    }

    fn snapshot_quiescent(&self) -> PartsV7<P::Context> {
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

            let (
                is_writer,
                copy_policy,
                publication,
                postcheck,
                xattr_policy,
                conform_existing_root_xattrs,
            ) = match &lane_state.mode {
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
                caller_pruned_children: lane_state.caller_pruned_children,
                renewed_owned: acc.renewed_owned,
                staging_slots_created: acc.staging_slots_created,
                retained_permissions_set: acc.retained_permissions_set,
                xattrs_conformed: acc.xattrs_conformed,
                sharing: acc.sharing.clone(),
                read_only_counts: ro,
                finished_dirs: lane_state.finished_dirs,
                finishes: lane_state.finishes.clone(),
                cleanups: lane_state
                    .cleanups
                    .iter()
                    .map(SavedCleanupEvent::from)
                    .collect(),
                materialized_lazy_ancestors: lane_state.materialized_lazy_ancestors.clone(),
                last_coverage: lane_state.last_coverage.map(SavedCoverage::from),
                observed: lane_state
                    .observed
                    .as_ref()
                    .map(|s| SavedObservedSummary::from_summary(s, lane_state.observed_recipe)),
                primary_effect_error: lane_state
                    .primary_effect_error
                    .as_ref()
                    .map(SavedEffectError::from),
                secondary_cleanup_errors: lane_state
                    .secondary_cleanup_errors
                    .iter()
                    .map(SavedEffectError::from)
                    .collect(),
            });
        }

        let frames = self
            .stream
            .walker()
            .snapshot_frames()
            .into_iter()
            .enumerate()
            .map(|(frame_idx, f)| {
                let pending_count = f.pending_children.len();
                let frame_lanes = f
                    .lanes
                    .into_iter()
                    .map(|l| {
                        let obs_flags = self
                            .stream
                            .walker()
                            .open_frame_state(frame_idx, l.lane)
                            .map_or(0, |s| s.obs_track().to_bits());
                        let lane_publication = match &stream_lanes[l.lane].mode {
                            LaneMode::Writer(opts) => opts.publication,
                            LaneMode::ReadOnly => PublicationPolicy::VisibleDirect,
                        };
                        let mut reserved_stage_names: Vec<OsString> = Vec::new();
                        for child_idx in 0..pending_count {
                            if let Some(ChildOpenIntent::CreateDir {
                                create_mode,
                                avoid_stage_names: Some(names),
                                ..
                            }) = self
                                .stream
                                .walker()
                                .pending_child_state(frame_idx, child_idx, l.lane)
                                .and_then(LaneFrame::as_pending_intent)
                                && create_mode.resolve_publication_policy(lane_publication)
                                    != PublicationPolicy::VisibleDirect
                            {
                                reserved_stage_names = names.to_vec();
                                break;
                            }
                        }
                        QuiescentFrameLane {
                            lane: l.lane,
                            source_side: l.sides.source,
                            target_side: l.sides.target,
                            context: l.context,
                            pruned_children: l.pruned_children,
                            caller_pruned_children: l.caller_pruned_children,
                            stopped_paired_children: l.stopped_paired_children,
                            focused_scope: l.focused_scope,
                            obs_flags,
                            visited: l.visited,
                            open_intent: None,
                            reserved_stage_names,
                        }
                    })
                    .collect();
                QuiescentFrame {
                    relative: f.relative,
                    unvisited: f.unvisited,
                    lanes: frame_lanes,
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
                                    let pending_state = self
                                        .stream
                                        .walker()
                                        .pending_child_state(frame_idx, child_idx, l.lane);
                                    let open_intent = pending_state
                                        .and_then(LaneFrame::as_pending_intent)
                                        .map(SavedOpenIntent::from);
                                    let obs_flags =
                                        pending_state.map_or(0, |s| s.obs_track().to_bits());
                                    QuiescentFrameLane {
                                        lane: l.lane,
                                        source_side: l.sides.source,
                                        target_side: l.sides.target,
                                        context: l.context,
                                        pruned_children: l.pruned_children,
                                        caller_pruned_children: l.caller_pruned_children,
                                        stopped_paired_children: l.stopped_paired_children,
                                        focused_scope: l.focused_scope,
                                        obs_flags,
                                        visited: l.visited,
                                        open_intent,
                                        reserved_stage_names: Vec::new(),
                                    }
                                })
                                .collect(),
                        })
                        .collect(),
                }
            })
            .collect();

        PartsV7 {
            version: PARTS_V7_VERSION,
            source_root: self.stream.source_root().to_path_buf(),
            fail_policy: self.stream.fail_policy,
            retain_finished_paths: self.stream.retain_finished_paths(),
            input_fingerprint: directory_input_fingerprint(&self.stream.walker().config().input),
            observation_policy: self.stream.walker().policy().policy_descriptor(),
            effect_policy: self.stream.effect_policy().policy_descriptor(),
            policy_identity: self.stream.policy_identity().map(str::to_owned),
            lanes,
            frames,
        }
    }
}

/// Deterministic canonical blake3 fingerprint of a [`DirectoryInput`] (lossless over
/// native Unix byte paths and entry names).
pub(crate) fn directory_input_fingerprint(input: &DirectoryInput) -> String {
    fn hash_bytes(h: &mut blake3::Hasher, bytes: &[u8]) {
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    fn hash_declared_entry(h: &mut blake3::Hasher, entry: &DeclaredEntry) {
        hash_bytes(h, entry.name.as_encoded_bytes());
        h.update(&[
            u8::from(entry.source_requested),
            u8::from(entry.target_requested),
        ]);
    }
    fn hash_focused_entry(h: &mut blake3::Hasher, focused: &FocusedEntry) {
        hash_declared_entry(h, &focused.entry);
        let role_tag = match focused.role {
            DeclaredRole::Endpoint => 1u8,
            DeclaredRole::RouteOnly => 2u8,
        };
        h.update(&[role_tag]);
    }

    let mut h = blake3::Hasher::new();
    h.update(b"diff-dirs.directory-input.v1");
    match input {
        DirectoryInput::Physical => {
            h.update(&[0u8]);
        }
        DirectoryInput::TargetCensus => {
            h.update(&[1u8]);
        }
        DirectoryInput::DeclaredExact(map) => {
            h.update(&[2u8]);
            h.update(&(map.len() as u64).to_le_bytes());
            for (path, entries) in map {
                hash_bytes(&mut h, path.as_os_str().as_encoded_bytes());
                h.update(&(entries.len() as u64).to_le_bytes());
                for entry in entries {
                    hash_declared_entry(&mut h, entry);
                }
            }
        }
        DirectoryInput::Manifest(manifest) => {
            let map = manifest.entries();
            h.update(&[3u8]);
            h.update(&(map.len() as u64).to_le_bytes());
            for (path, dir) in map {
                hash_bytes(&mut h, path.as_os_str().as_encoded_bytes());
                match dir {
                    DeclaredDirectory::Exact(entries) => {
                        h.update(&[10u8]);
                        h.update(&(entries.len() as u64).to_le_bytes());
                        for entry in entries {
                            hash_declared_entry(&mut h, entry);
                        }
                    }
                    DeclaredDirectory::TargetCensus => {
                        h.update(&[11u8]);
                    }
                    DeclaredDirectory::Focused(entries) => {
                        h.update(&[12u8]);
                        h.update(&(entries.len() as u64).to_le_bytes());
                        for entry in entries {
                            hash_focused_entry(&mut h, entry);
                        }
                    }
                    DeclaredDirectory::PhysicalShallow => {
                        h.update(&[13u8]);
                    }
                    DeclaredDirectory::PhysicalSubtree => {
                        h.update(&[14u8]);
                    }
                }
            }
        }
    }
    format!("blake3:{}", h.finalize().to_hex())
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
