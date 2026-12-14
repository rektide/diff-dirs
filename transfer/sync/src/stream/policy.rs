//! Pure `EffectPolicy` lowering from live borrowed `EnrichableLane`s into
//! immediate, validated `PreparedGroup`s (0 queued future batches).

use std::ffi::OsString;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_compare::LaneError;
use diff_dirs_tree_inspect::observation::{Available, EnrichableLane, EntryView, Sides, SourceObservation};
use diff_dirs_tree_inspect::{Comparison, Error as InspectError, Kind};
use serde::{Deserialize, Serialize};

/// Soft, low-obligation fail-fast policy on the streaming pull loop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailPolicy {
    /// Independent lane completion: failed lane unwinds postorder via `Step::Cleanup`;
    /// healthy peer lanes finish normally.
    #[default]
    ContinueOtherLanes,
    /// Soft fail-fast: calls `walker.abort_all()` at group/finish boundaries on error;
    /// zero cross-thread cancellation machinery.
    SoftFailFast,
}

/// Strategy for overwriting an existing changed or renewed leaf.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplaceMode {
    /// Lean happy path: unlink/recreate + clone/copy directly at final path without
    /// per-file staging arena or rename overhead.
    #[default]
    DirectReplace,
    /// Opt-in atomic replace: stage in a private sibling slot and atomically rename,
    /// preserving the old leaf untouched if clone/copy fails.
    AtomicStagedReplace,
}

/// Strategy for creating an absent `CreateDir` subtree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreateMode {
    /// Direct visible creation at final relative paths (`O_CREAT | O_EXCL` leaves,
    /// normal owner-writable directories created directly with target mode without
    /// unnecessary `0700` `chmod` churn; genuinely read-only donor dirs like `0550`
    /// start owner-writable and finalize on postorder `Step::Finish`).
    #[default]
    VisibleDirect,
    /// Extension hook for Slice 4's optional Tier 1 / Tier 2 private root publication.
    PrivateStaged,
}

/// Error raised while lowering or executing streaming effects for one lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectError {
    pub stage: &'static str,
    pub relative: PathBuf,
    pub message: String,
}

impl EffectError {
    pub fn new(stage: &'static str, relative: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: message.into(),
        }
    }

    pub fn from_inspect(stage: &'static str, relative: impl Into<PathBuf>, err: &InspectError) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: err.to_string(),
        }
    }

    pub fn from_io(stage: &'static str, relative: impl Into<PathBuf>, err: &std::io::Error) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: err.to_string(),
        }
    }

    pub fn into_lane_error(self) -> LaneError {
        LaneError::new(self.stage, self.relative, self.message)
    }
}

impl std::fmt::Display for EffectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {:?}: {}", self.stage, self.relative, self.message)
    }
}

impl std::error::Error for EffectError {}

/// Execution payload for installing or replacing a regular file or symlink leaf.
#[derive(Clone, Debug)]
pub enum LeafPayload {
    File {
        source_abs: PathBuf,
        metadata: Arc<Metadata>,
    },
    Symlink {
        link_target: PathBuf,
        metadata: Option<Arc<Metadata>>,
    },
}

/// Finite action vocabulary lowered from an observed entry for immediate streaming execution.
#[derive(Clone, Debug)]
pub enum EffectAction<C> {
    /// Leave target untouched.
    Keep,
    /// Create an absent leaf directly (`O_CREAT | O_EXCL` or symlink).
    CreateLeaf { payload: LeafPayload },
    /// Replace an existing changed leaf using the selected [`ReplaceMode`].
    ReplaceLeaf {
        mode: ReplaceMode,
        payload: LeafPayload,
        old_kind: Kind,
    },
    /// Explicitly renew a `Comparison::Equal` owned leaf without falsifying `Comparison::Equal`.
    RenewOwned {
        mode: ReplaceMode,
        payload: LeafPayload,
        old_kind: Kind,
        reason: &'static str,
    },
    /// In-place metadata conformance on a retained regular file (e.g. Unix executable bits).
    ConformMetadata {
        executable: bool,
        target_metadata: Arc<Metadata>,
    },
    /// Remove an existing target leaf.
    RemoveLeaf { old_kind: Kind },
    /// Enter an existing paired target directory.
    KeepDir {
        sides: Sides,
        child_context: C,
        desired_mode: Option<u32>,
    },
    /// Create an absent source-only directory subtree (`VisibleDirect` or `PrivateStaged` hook).
    CreateDir {
        mode: CreateMode,
        desired_mode: u32,
        sides: Sides,
        child_context: C,
    },
    /// Lazy parent-linked ancestor directory materialized top-down only on first actual child write.
    CreateIfNeeded {
        desired_mode: u32,
        sides: Sides,
        child_context: C,
    },
    /// Remove a target-only directory subtree bottom-up.
    RemoveDir { sides: Sides, child_context: C },
    /// Non-destructive leaf -> directory replacement via private `ExpandStage`.
    Expand {
        desired_mode: u32,
        sides: Sides,
        child_context: C,
        old_kind: Kind,
    },
    /// Directory -> leaf replacement guarded by a bounded read-only preflight on `Walker`.
    Collapse { payload: LeafPayload, child_context: C },
}

/// One prepared entry ready for immediate streaming execution inside the active [`super::StreamScope`].
#[derive(Clone, Debug)]
pub struct PreparedEntry<C> {
    pub index: usize,
    pub name: OsString,
    pub rel: PathBuf,
    pub comparison: Comparison,
    pub action: EffectAction<C>,
}

/// Immediately consumed prepared group for one lane (never queued across groups).
#[derive(Clone, Debug)]
pub struct PreparedGroup<C> {
    pub lane: usize,
    pub relative: PathBuf,
    pub entries: Vec<PreparedEntry<C>>,
}

/// Pure effect-lowering policy living strictly in `transfer/sync`.
///
/// Lowers a live borrowed [`EnrichableLane`] into an immediate [`PreparedGroup`],
/// enriching execution-only demands (`literal_link`, `attributes`) on the same live
/// `AcquisitionCell`s without mutating the filesystem or poisoning peer lanes.
pub trait EffectPolicy<C> {
    fn prepare(&self, lane: &mut EnrichableLane<'_, C>) -> Result<PreparedGroup<C>, EffectError>;

    /// Optional read-only preflight check invoked for every target descendant during
    /// `EffectAction::Collapse` BEFORE any child is deleted. Receives the original
    /// receiver `lane` ID, the inherited context `ctx`, the full `logical_rel` path
    /// from the target root, and the target-only `entry`. Return `Err(...)` to
    /// refuse the collapse non-destructively (zero deletions).
    fn check_collapse_descendant(
        &self,
        _lane: usize,
        _ctx: &C,
        _logical_rel: &Path,
        _entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        Ok(())
    }
}

impl<C, E: EffectPolicy<C> + ?Sized> EffectPolicy<C> for &E {
    fn prepare(&self, lane: &mut EnrichableLane<'_, C>) -> Result<PreparedGroup<C>, EffectError> {
        (**self).prepare(lane)
    }

    fn check_collapse_descendant(
        &self,
        lane: usize,
        ctx: &C,
        logical_rel: &Path,
        entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        (**self).check_collapse_descendant(lane, ctx, logical_rel, entry)
    }
}

/// Default streaming mirror effect policy.
///
/// Defaults to the low-overhead happy path:
/// - `create_mode = CreateMode::VisibleDirect`
/// - `replace_mode = ReplaceMode::DirectReplace`
/// - `remove_target_only = true`
/// - `renew_equal_files = false`
#[derive(Clone, Copy, Debug)]
pub struct MirrorEffectPolicy {
    pub create_mode: CreateMode,
    pub replace_mode: ReplaceMode,
    pub remove_target_only: bool,
    pub renew_equal_files: bool,
}

impl Default for MirrorEffectPolicy {
    fn default() -> Self {
        Self {
            create_mode: CreateMode::VisibleDirect,
            replace_mode: ReplaceMode::DirectReplace,
            remove_target_only: true,
            renew_equal_files: false,
        }
    }
}

impl MirrorEffectPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_create_mode(mut self, mode: CreateMode) -> Self {
        self.create_mode = mode;
        self
    }

    pub fn with_replace_mode(mut self, mode: ReplaceMode) -> Self {
        self.replace_mode = mode;
        self
    }

    pub fn with_remove_target_only(mut self, remove: bool) -> Self {
        self.remove_target_only = remove;
        self
    }

    pub fn with_renew_equal_files(mut self, renew: bool) -> Self {
        self.renew_equal_files = renew;
        self
    }
}

/// Extract Unix permission bits (defaulting cleanly on non-Unix).
pub fn mode_bits(meta: &Metadata, default_mode: u32) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = default_mode;
        meta.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        default_mode
    }
}

/// Enrich and build a [`LeafPayload`] for a donor file or symlink on `lane` at `idx`.
pub fn enrich_leaf_payload<C>(lane: &mut EnrichableLane<'_, C>, idx: usize, kind: Kind) -> Result<LeafPayload, EffectError> {
    let (rel, source_abs) = {
        let view = lane.entry(idx);
        let abs = match view.source {
            SourceObservation::Observed(Some(s)) => s.abs.to_path_buf(),
            _ => {
                return Err(EffectError::new(
                    "prepare_leaf",
                    view.rel,
                    "donor leaf missing during payload enrichment",
                ));
            }
        };
        (view.rel.to_path_buf(), abs)
    };

    match kind {
        Kind::File => {
            let meta = lane
                .enrich_donor_attributes(idx)
                .map_err(|e| EffectError::from_inspect("enrich_donor_attributes", &rel, &e))?
                .ok_or_else(|| EffectError::new("enrich_donor_attributes", &rel, "donor file metadata absent"))?;
            Ok(LeafPayload::File { source_abs, metadata: meta })
        }
        Kind::Symlink => {
            let link_target = lane
                .enrich_donor_link(idx)
                .map_err(|e| EffectError::from_inspect("enrich_donor_link", &rel, &e))?;
            let metadata = if cfg!(windows) {
                lane.enrich_donor_attributes(idx)
                    .map_err(|e| EffectError::from_inspect("enrich_donor_attributes", &rel, &e))?
            } else {
                None
            };
            Ok(LeafPayload::Symlink { link_target, metadata })
        }
        _ => Err(EffectError::new("prepare_leaf", rel, "unsupported donor leaf kind")),
    }
}

impl<C: Clone> EffectPolicy<C> for MirrorEffectPolicy {
    fn prepare(&self, lane: &mut EnrichableLane<'_, C>) -> Result<PreparedGroup<C>, EffectError> {
        let lane_id = lane.lane();
        let relative = lane.relative().to_path_buf();
        let count = lane.len();
        let mut entries = Vec::with_capacity(count);

        for idx in 0..count {
            let summary = lane.entry_summary(idx);
            if summary.omitted {
                continue;
            }
            let (name, rel) = {
                let view = lane.entry(idx);
                (view.name.to_os_string(), view.rel.to_path_buf())
            };
            let child_context = lane
                .default_descent(idx)
                .map(|d| d.context.clone())
                .unwrap_or_else(|| lane.context().clone());

            let action = match summary.source_kind {
                SourceObservation::NotRequested => {
                    // CRITICAL INVARIANT: `NotRequested` NEVER grants creation or deletion authority.
                    EffectAction::Keep
                }
                SourceObservation::Observed(Available::Absent) => {
                    if !self.remove_target_only {
                        EffectAction::Keep
                    } else {
                        match summary.target_kind {
                            Available::Present(Kind::File) => EffectAction::RemoveLeaf { old_kind: Kind::File },
                            Available::Present(Kind::Symlink) => EffectAction::RemoveLeaf { old_kind: Kind::Symlink },
                            Available::Present(Kind::Directory) => EffectAction::RemoveDir {
                                sides: Sides::TARGET_ONLY,
                                child_context,
                            },
                            _ => EffectAction::Keep,
                        }
                    }
                }
                SourceObservation::Observed(Available::Present(src_kind @ (Kind::File | Kind::Symlink))) => match summary.target_kind {
                    Available::Absent => {
                        let payload = enrich_leaf_payload(lane, idx, src_kind)?;
                        EffectAction::CreateLeaf { payload }
                    }
                    Available::Present(old_kind @ (Kind::File | Kind::Symlink)) => match classify_paired_leaf_comparison(summary.comparison, &rel)? {
                        PairedLeafVerdict::Equal => {
                            if self.renew_equal_files && src_kind == Kind::File {
                                let payload = enrich_leaf_payload(lane, idx, src_kind)?;
                                EffectAction::RenewOwned {
                                    mode: self.replace_mode,
                                    payload,
                                    old_kind,
                                    reason: "renew_equal",
                                }
                            } else {
                                EffectAction::Keep
                            }
                        }
                        PairedLeafVerdict::Different => {
                            let payload = enrich_leaf_payload(lane, idx, src_kind)?;
                            EffectAction::ReplaceLeaf {
                                mode: self.replace_mode,
                                payload,
                                old_kind,
                            }
                        }
                    },
                    Available::Present(Kind::Directory) => {
                        let payload = enrich_leaf_payload(lane, idx, src_kind)?;
                        EffectAction::Collapse { payload, child_context }
                    }
                    _ => {
                        return Err(EffectError::new(
                            "prepare",
                            rel,
                            "unsupported target kind during mirror lowering",
                        ));
                    }
                },
                SourceObservation::Observed(Available::Present(Kind::Directory)) => match summary.target_kind {
                    Available::Absent => {
                        let meta = lane
                            .enrich_donor_attributes(idx)
                            .map_err(|e| EffectError::from_inspect("enrich_donor_attributes", &rel, &e))?;
                        let desired_mode = meta.as_deref().map_or(0o755, |m| mode_bits(m, 0o755));
                        EffectAction::CreateDir {
                            mode: self.create_mode,
                            desired_mode,
                            sides: Sides::SOURCE_ONLY,
                            child_context,
                        }
                    }
                    Available::Present(Kind::Directory) => EffectAction::KeepDir {
                        sides: Sides::BOTH,
                        child_context,
                        desired_mode: None,
                    },
                    Available::Present(old_kind @ (Kind::File | Kind::Symlink)) => {
                        let meta = lane
                            .enrich_donor_attributes(idx)
                            .map_err(|e| EffectError::from_inspect("enrich_donor_attributes", &rel, &e))?;
                        let desired_mode = meta.as_deref().map_or(0o755, |m| mode_bits(m, 0o755));
                        EffectAction::Expand {
                            desired_mode,
                            sides: Sides::SOURCE_ONLY,
                            child_context,
                            old_kind,
                        }
                    }
                    _ => {
                        return Err(EffectError::new(
                            "prepare",
                            rel,
                            "unsupported target kind for donor directory",
                        ));
                    }
                },
                SourceObservation::Observed(Available::Present(Kind::Other)) => {
                    return Err(EffectError::new("prepare", rel, "unsupported donor physical kind"));
                }
                SourceObservation::Observed(Available::NotRequested | Available::Failed(_)) => {
                    return Err(EffectError::new("prepare", rel, "donor kind unavailable"));
                }
            };

            entries.push(PreparedEntry {
                index: idx,
                name,
                rel,
                comparison: summary.comparison,
                action,
            });
        }

        Ok(PreparedGroup {
            lane: lane_id,
            relative,
            entries,
        })
    }

    fn check_collapse_descendant(
        &self,
        _lane: usize,
        _ctx: &C,
        logical_rel: &Path,
        entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        if !self.remove_target_only {
            return Err(EffectError::new(
                "collapse_preflight",
                logical_rel,
                "collapse refused: target-only descendant removal is disabled",
            ));
        }
        match entry.target_kind() {
            Available::Present(Kind::File | Kind::Symlink | Kind::Directory) => Ok(()),
            _ => Err(EffectError::new(
                "collapse_preflight",
                logical_rel,
                "collapse refused: unsupported target descendant kind",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairedLeafVerdict {
    Equal,
    Different,
}

fn classify_paired_leaf_comparison(comparison: Comparison, rel: &std::path::Path) -> Result<PairedLeafVerdict, EffectError> {
    match comparison {
        Comparison::Equal => Ok(PairedLeafVerdict::Equal),
        Comparison::Different => Ok(PairedLeafVerdict::Different),
        Comparison::Unsupported { code } => Err(EffectError::new(
            "prepare",
            rel,
            format!("unsupported comparison verdict ({code}); refusing to overwrite target"),
        )),
        Comparison::Unresolved { code } => Err(EffectError::new(
            "prepare",
            rel,
            format!("unresolved comparison verdict ({code}); refusing to overwrite target"),
        )),
        Comparison::NotAssessed => Err(EffectError::new(
            "prepare",
            rel,
            "leaf comparison was not assessed; refusing to overwrite target",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn mirror_paired_leaf_comparison_fails_closed_on_non_equal_non_different_verdicts() {
        let rel = Path::new("dir/file.bin");
        assert_eq!(classify_paired_leaf_comparison(Comparison::Equal, rel).unwrap(), PairedLeafVerdict::Equal);
        assert_eq!(
            classify_paired_leaf_comparison(Comparison::Different, rel).unwrap(),
            PairedLeafVerdict::Different
        );

        for (verdict, needle) in [
            (Comparison::Unsupported { code: 42 }, "unsupported comparison"),
            (Comparison::Unresolved { code: 7 }, "unresolved comparison"),
            (Comparison::NotAssessed, "not assessed"),
        ] {
            let err = classify_paired_leaf_comparison(verdict, rel).expect_err("must fail closed");
            assert_eq!(err.stage, "prepare");
            assert_eq!(err.relative, rel);
            assert!(err.message.contains(needle), "unexpected message: {}", err.message);
        }
    }
}
