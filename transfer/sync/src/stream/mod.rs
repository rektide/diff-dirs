//! Unified streaming synchronization engine driven by `Walker::next_step()`.
//!
//! - Zero queued future prepared batches (`peak_live_batches <= 1`, `peak_queued_prepared == 0`).
//! - Zero `Arc<DirectorySelection>` allocation on in-process runs.
//! - Mixed read-only and writer lanes (or multi-receiver writer cohorts) in ONE shared walk.
//! - Decoupled low-overhead happy path (`VisibleDirect` + `DirectReplace` default, opt-in
//!   `AtomicStagedReplace`, and clean `PrivateStaged` extension hook for Slice 4).
//! - Soft, low-obligation fail-fast (`FailPolicy::{ContinueOtherLanes, SoftFailFast}`).
//! - Opt-in quiescent-only checkpoints (`QuiescentSync` / `PartsV7`) with zero overhead
//!   for in-process `SyncStream` callers.

#[cfg(feature = "experimental-continuation")]
pub(crate) mod checkpoint;
pub(crate) mod policy;
pub(crate) mod scope;

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use diff_dirs_tree_compare::{
    ChildChoice, CommitPlan, Coverage, LaneCommit, LaneError, LaneOutcome, LaneSpec, ScanState,
    Step, Summary, Walker, WalkerConfig, WalkerError, WalkerMetrics,
};
use diff_dirs_tree_inspect::observation::{
    Available, ObservationPolicy, ObservedLane, ObservedRecipe, PolicyError, Sides,
    SourceObservation,
};
use diff_dirs_tree_inspect::{
    Comparison, ComparisonRecipe, DonorSharingCacheStats, Error as InspectError, Kind,
    RouteValidation,
};
use serde::{Deserialize, Serialize};

pub use policy::{
    CreateMode, EffectError, EffectErrorKind, EffectPolicy, EqualFileSharingDecision, FailPolicy,
    FailureDisposition, FailureSide, LanePreview, MirrorEffectPolicy, PlannedAction,
    PlannedDescent, PublicationPolicy, ReplaceMode, SelectionBuilder, SharingAccounting,
    SharingPolicy, SharingRenewalTrigger, SharingSlotAction, SharingUnknownBreakdown,
    SharingUnknownCount, SharingValidation, UnknownSharingAction, XattrSyncPolicy,
    evaluate_inode_privacy, evaluate_pair_sharing, validate_sharing_policy,
};
pub use scope::{ScopeAccounting, ScopeOptions, StreamFaults};
use scope::{ChildOpenIntent, LaneFrame, ObsTrack, ScopeKind, StreamScope};

use policy::{BoundAction, DesiredXattrs, SelectionReceipt};
use scope::ObservedLeafMeta;

/// Explicit write operation bound to a writer lane in [`SyncStream`].
///
/// Keeps mirror, create-only, and explicit clear distinct at root-bind time so an
/// unselected or missing side never silently turns into `Absent` deletion/write authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteOperation {
    /// Mirror a real donor directory into an existing real target directory or a validated
    /// absent target placement.
    #[default]
    Mirror,
    /// Create-only: requires a real donor directory and an absent target placement (fails
    /// bind if the target root already exists).
    CreateOnly,
    /// Explicit clear: requires an existing real non-symlink target directory; donor is not
    /// required and must not be observed on this lane.
    Clear,
}

/// Per-lane execution mode in a mixed [`SyncStream`] walk.
#[derive(Clone, Debug)]
pub enum LaneMode {
    /// Pure read-only observer lane sharing donor listings with peer writer lanes.
    ReadOnly,
    /// Streaming writer lane executing effects with the supplied [`ScopeOptions`].
    Writer(ScopeOptions),
}

/// Specification for one lane in [`SyncStream`].
#[derive(Clone, Debug)]
pub struct StreamLaneSpec {
    pub target_root: PathBuf,
    pub mode: LaneMode,
    /// Explicit write operation for writer lanes (ignored for [`LaneMode::ReadOnly`]).
    pub operation: WriteOperation,
    /// Optional donor root mode hint when `target_root` does not exist yet (defaults to `0o755`).
    pub absent_root_mode: u32,
}

impl StreamLaneSpec {
    pub fn writer(target_root: impl Into<PathBuf>, options: ScopeOptions) -> Self {
        Self {
            target_root: target_root.into(),
            mode: LaneMode::Writer(options),
            operation: WriteOperation::Mirror,
            absent_root_mode: 0o755,
        }
    }

    pub fn create_only(target_root: impl Into<PathBuf>, options: ScopeOptions) -> Self {
        Self {
            target_root: target_root.into(),
            mode: LaneMode::Writer(options),
            operation: WriteOperation::CreateOnly,
            absent_root_mode: 0o755,
        }
    }

    pub fn clear(target_root: impl Into<PathBuf>, options: ScopeOptions) -> Self {
        Self {
            target_root: target_root.into(),
            mode: LaneMode::Writer(options),
            operation: WriteOperation::Clear,
            absent_root_mode: 0o755,
        }
    }

    pub fn read_only(target_root: impl Into<PathBuf>) -> Self {
        Self {
            target_root: target_root.into(),
            mode: LaneMode::ReadOnly,
            operation: WriteOperation::Mirror,
            absent_root_mode: 0o755,
        }
    }
}

#[cfg(feature = "parallel")]
type LeafPoolRef<'a> = Option<&'a rayon::ThreadPool>;
#[cfg(not(feature = "parallel"))]
type LeafPoolRef<'a> = std::marker::PhantomData<&'a ()>;

/// Worker execution strategy for disjoint sibling `CreateLeaf` batches inside admitted
/// absent or private scopes (`VisibleDirect` / `PrivateStage`).
///
/// Uses a soft `AtomicBool` stop flag (stops starting newly queued leaves after an error,
/// joins all started workers cleanly, picks deterministic first error by native slot index,
/// and aggregates exact [`ScopeAccounting`]).
#[cfg(feature = "parallel")]
#[derive(Clone, Debug, Default)]
pub enum ParallelLeafWorkers {
    /// Disabled (default): execute all leaf operations sequentially on the calling thread.
    #[default]
    Sequential,
    /// Execute concurrent sibling `CreateLeaf` batches on a caller-owned Rayon thread pool.
    Pool(std::sync::Arc<rayon::ThreadPool>),
    /// Build a bounded Rayon thread pool with `workers` threads once at [`SyncStream::bind`].
    Bounded(std::num::NonZeroUsize),
}

/// Configuration for [`SyncStream`].
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct SyncStreamConfig {
    pub walker: WalkerConfig,
    pub fail_policy: FailPolicy,
    /// Opt-in trace retention of every finished directory's relative `PathBuf` in
    /// [`StreamLaneReport::finishes`]. Defaults to `false` so steady-state runs track
    /// [`StreamLaneReport::finished_dirs`] with zero per-directory path retention/cloning.
    pub retain_finished_paths: bool,
    /// Opt-in collection of pre-application paired comparison [`Summary`] in
    /// [`StreamLaneReport::observed`] for lanes that enter as a paired `Sides::BOTH` walk.
    /// Defaults to `false` so steady-state streaming runs pay zero extra allocation overhead.
    pub collect_observed_summary: bool,
    /// Opt-in escape hatch allowing overlapping source/writer, writer/writer, or
    /// reader/writer roots at [`SyncStream::bind`]. Defaults to `false` (strictly
    /// rejecting all writer-root overlaps).
    pub allow_overlapping_roots: bool,
    /// Opt-in escape hatch resolving symlinks at the top-level `source_root` and/or
    /// `target_root` once at [`SyncStream::bind`] (canonicalizing existing symlinked
    /// directory roots to their real directory referent while still refusing broken
    /// symlinks and symlinks to non-directories). Interior symlinks inside the tree
    /// remain strictly no-follow. Defaults to `false`.
    pub follow_root_symlinks: bool,
    /// Optional caller-owned policy/input identity bound into `PartsV7` checkpoints and
    /// checked before resuming via `QuiescentSync::resume_with_policy_identity`.
    /// Defaults to `None` (zero cost for in-process callers).
    #[cfg(feature = "experimental-continuation")]
    policy_identity: Option<String>,
    /// Optional bounded parallel sibling `CreateLeaf` execution inside absent / private scopes.
    #[cfg(feature = "parallel")]
    parallel_leaf_workers: ParallelLeafWorkers,
}

impl SyncStreamConfig {
    /// Configure the underlying [`WalkerConfig`].
    pub fn with_walker(mut self, walker: WalkerConfig) -> Self {
        self.walker = walker;
        self
    }

    /// Configure multi-lane failure handling (`ContinueOtherLanes` or `SoftFailFast`).
    pub fn with_fail_policy(mut self, fail_policy: FailPolicy) -> Self {
        self.fail_policy = fail_policy;
        self
    }

    /// Opt in to retaining every finished directory's relative path in [`StreamLaneReport::finishes`].
    pub fn with_retain_finished_paths(mut self, retain: bool) -> Self {
        self.retain_finished_paths = retain;
        self
    }

    /// Opt in to collecting a pre-application paired comparison [`Summary`] on `Sides::BOTH` lanes.
    pub fn with_collect_observed_summary(mut self, collect: bool) -> Self {
        self.collect_observed_summary = collect;
        self
    }

    /// Opt in to allowing overlapping source/writer, writer/writer, or reader/writer roots.
    pub fn with_allow_overlapping_roots(mut self, allow: bool) -> Self {
        self.allow_overlapping_roots = allow;
        self
    }

    /// Opt in to resolving symlinks at the top-level `source_root` and/or `target_root`
    /// once at [`SyncStream::bind`] while keeping interior traversal strictly no-follow.
    pub fn with_follow_root_symlinks(mut self, follow: bool) -> Self {
        self.follow_root_symlinks = follow;
        self
    }

    /// Attach a caller-owned policy/input identity persisted in `PartsV7` checkpoints and
    /// validated on resume before touching the filesystem.
    #[cfg(feature = "experimental-continuation")]
    pub fn with_policy_identity(mut self, id: impl Into<String>) -> Self {
        self.policy_identity = Some(id.into());
        self
    }

    /// Return the configured policy/input identity bound into checkpoints, if any.
    #[cfg(feature = "experimental-continuation")]
    pub fn policy_identity(&self) -> Option<&str> {
        self.policy_identity.as_deref()
    }

    /// Attach an explicit phase-diagnostics context to both `Walker` observation and
    /// physical effect execution.
    #[cfg(feature = "phase-diagnostics")]
    pub fn with_phases(mut self, phases: diff_dirs_tree_inspect::PhaseContext) -> Self {
        self.walker = self.walker.with_phases(phases);
        self
    }
}

#[cfg(feature = "parallel")]
impl SyncStreamConfig {
    /// Enable bounded parallel sibling leaf writes using `workers` threads (`<= 1` stays sequential).
    pub fn with_parallel_leaf_workers(mut self, workers: usize) -> Self {
        self.parallel_leaf_workers = if workers <= 1 {
            ParallelLeafWorkers::Sequential
        } else {
            ParallelLeafWorkers::Bounded(std::num::NonZeroUsize::new(workers).expect("workers > 1"))
        };
        self
    }

    /// Enable bounded parallel sibling leaf writes on a caller-owned Rayon thread pool.
    pub fn with_parallel_leaf_pool(mut self, pool: std::sync::Arc<rayon::ThreadPool>) -> Self {
        self.parallel_leaf_workers = ParallelLeafWorkers::Pool(pool);
        self
    }

    /// Configure the explicit [`ParallelLeafWorkers`] execution strategy.
    pub fn with_parallel_leaf_strategy(mut self, strategy: ParallelLeafWorkers) -> Self {
        self.parallel_leaf_workers = strategy;
        self
    }

    /// Return the configured [`ParallelLeafWorkers`] execution strategy.
    pub fn parallel_leaf_workers(&self) -> &ParallelLeafWorkers {
        &self.parallel_leaf_workers
    }
}

/// Read-only observation counts folded bottom-up on `Step::Finish` for read-only lanes
/// (and recorded cleanly alongside writer lanes).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOnlyCounts {
    pub dirs_finished: usize,
    pub entries_observed: usize,
    pub equal: usize,
    pub different: usize,
    pub source_only: usize,
    pub target_only: usize,
}

impl ReadOnlyCounts {
    pub fn merge_from(&mut self, other: &Self) {
        self.dirs_finished += other.dirs_finished;
        self.entries_observed += other.entries_observed;
        self.equal += other.equal;
        self.different += other.different;
        self.source_only += other.source_only;
        self.target_only += other.target_only;
    }
}

/// Record of one `Step::Cleanup` event emitted for a failed lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupEvent {
    pub relative: PathBuf,
    pub was_visited: bool,
}

/// Final per-lane report returned by [`SyncStream::run_to_completion`].
#[derive(Clone, Debug)]
pub struct StreamLaneReport {
    pub lane: usize,
    pub target_root: PathBuf,
    pub outcome: LaneOutcome,
    /// Structured typed [`EffectError`] when this lane failed during effect selection,
    /// opening, application, or finalization (`None` for completed or observation-only failures).
    pub primary_effect_error: Option<EffectError>,
    /// Ordered cold-path typed cleanup/restoration [`EffectError`]s emitted while unwinding
    /// this lane after failure (empty on every successful lane).
    pub secondary_cleanup_errors: Vec<EffectError>,
    pub accounting: ScopeAccounting,
    pub read_only_counts: ReadOnlyCounts,
    /// Exact count of directories finalized on `Step::Finish` (always maintained even when
    /// `SyncStreamConfig::retain_finished_paths` is `false`).
    pub finished_dirs: usize,
    /// Retained finished directory paths (populated only when `retain_finished_paths == true`).
    pub finishes: Vec<PathBuf>,
    pub cleanups: Vec<CleanupEvent>,
    /// Owning relative coordinates of shared `CreateIfNeeded` (`LazyAncestor`) directories
    /// materialized on disk (each materialized coordinate recorded once on its owning
    /// ancestor scope, independent of child traversal order).
    pub materialized_lazy_ancestors: Vec<PathBuf>,
    pub last_coverage: Option<Coverage>,
    /// Optional pre-application paired comparison [`Summary`] (populated only when
    /// `SyncStreamConfig::collect_observed_summary == true` and this lane entered as a
    /// paired `Sides::BOTH` walk).
    pub observed: Option<Summary>,
}

impl StreamLaneReport {
    /// Cold-path canonical conversion of a failed lane into a [`crate::Failure`] using
    /// `source_root` and this lane's bound `target_root`.
    ///
    /// Returns `None` if this lane did not fail.
    pub fn project_failure(&self, source_root: &Path) -> Option<crate::Failure> {
        crate::project_lane_failure(self, source_root, &self.target_root)
    }

    /// Cold-path canonical conversion of a failed lane into a [`crate::Failure`] against
    /// explicit bound `(source_root, target_root)`.
    ///
    /// Returns `None` if this lane did not fail.
    pub fn project_failure_with_roots(
        &self,
        source_root: &Path,
        target_root: &Path,
    ) -> Option<crate::Failure> {
        crate::project_lane_failure(self, source_root, target_root)
    }

    /// Cold-path canonical conversion of a failed lane into a serializable
    /// [`crate::LaneFailureReceipt`] using `source_root` and this lane's bound `target_root`.
    ///
    /// Returns `None` if this lane did not fail.
    pub fn project_failure_receipt(&self, source_root: &Path) -> Option<crate::LaneFailureReceipt> {
        crate::project_lane_failure_receipt(self, source_root, &self.target_root)
    }

    /// Cold-path canonical conversion of a failed lane into a serializable
    /// [`crate::LaneFailureReceipt`] against explicit bound `(source_root, target_root)`.
    ///
    /// Returns `None` if this lane did not fail.
    pub fn project_failure_receipt_with_roots(
        &self,
        source_root: &Path,
        target_root: &Path,
    ) -> Option<crate::LaneFailureReceipt> {
        crate::project_lane_failure_receipt(self, source_root, target_root)
    }
}

/// Complete report returned by [`SyncStream::run_to_completion`].
#[derive(Clone, Debug)]
pub struct StreamSyncReport {
    pub lanes: Vec<StreamLaneReport>,
    pub metrics: WalkerMetrics,
    pub peak_queued_prepared: usize,
    sharing_donor_cache_stats: DonorSharingCacheStats,
}

impl StreamSyncReport {
    /// Diagnostic counters for per-directory donor extent-sharing reuse accumulated across
    /// all directories visited by this stream (all zeroes when sharing probing is disabled).
    #[doc(hidden)]
    pub fn sharing_donor_cache_stats(&self) -> DonorSharingCacheStats {
        self.sharing_donor_cache_stats
    }
}

/// Consolidated per-lane state stored in ONE `Vec` inside [`SyncStream`] so binding avoids
/// parallel per-field heap allocations.
pub(crate) struct StreamLaneState {
    #[cfg(feature = "experimental-continuation")]
    pub(crate) mode: LaneMode,
    pub(crate) target_root: PathBuf,
    pub(crate) accounting: ScopeAccounting,
    pub(crate) ro_counts: ReadOnlyCounts,
    pub(crate) finished_dirs: usize,
    pub(crate) finishes: Vec<PathBuf>,
    pub(crate) cleanups: Vec<CleanupEvent>,
    pub(crate) materialized_lazy_ancestors: Vec<PathBuf>,
    pub(crate) last_coverage: Option<Coverage>,
    pub(crate) primary_effect_error: Option<EffectError>,
    pub(crate) secondary_cleanup_errors: Vec<EffectError>,
    pub(crate) observed: Option<Summary>,
    pub(crate) observed_recipe: ObservedRecipe,
    pub(crate) caller_pruned_children: usize,
}

/// Unified streaming synchronization driver over `Walker::next_step()`.
pub struct SyncStream<P: ObservationPolicy, E: EffectPolicy<P::Context>> {
    walker: Walker<P, LaneFrame, ReadOnlyCounts>,
    effect_policy: E,
    fail_policy: FailPolicy,
    retain_finished_paths: bool,
    route_validation: RouteValidation,
    #[cfg(feature = "experimental-continuation")]
    policy_identity: Option<String>,
    lanes: Vec<StreamLaneState>,
    leaf_scratch: scope::LeafPathScratch,
    sharing_donor_cache_stats: DonorSharingCacheStats,
    #[cfg(feature = "parallel")]
    leaf_pool: Option<std::sync::Arc<rayon::ThreadPool>>,
}

impl<P: ObservationPolicy, E: EffectPolicy<P::Context>> SyncStream<P, E> {
    /// Bind source and target roots and construct a streaming sync driver.
    ///
    /// Enforces explicit write-operation root binding for every writer lane BEFORE any
    /// directory listing:
    /// - `Mirror` and `CreateOnly` require an existing real non-symlink donor directory root.
    /// - Writer target roots must be existing real non-symlink directories or validated absent
    ///   placements (`CreateOnly` rejects existing targets; `Clear` requires an existing real dir).
    /// - Overlapping writer target roots, overlapping source/writer target roots, and read-only
    ///   lanes overlapping a writer target root are rejected; independent read-only aliases are allowed.
    /// - Admitted root sides must agree with the bound [`WriteOperation`] (unselected sides
    ///   cannot silently masquerade as `Absent`).
    pub fn bind(
        obs_policy: P,
        effect_policy: E,
        source_root: impl Into<PathBuf>,
        lanes: Vec<StreamLaneSpec>,
        config: SyncStreamConfig,
    ) -> Result<Self, WalkerError> {
        let mut source_root = absolutize_root_lexical(source_root.into())?;
        let lane_count = lanes.len();
        let cached_umask = scope::read_process_umask();
        let follow_root_symlinks = config.follow_root_symlinks;

        // 1. Validate donor root whenever any writer lane reads from the donor (and
        //    resolve top-level donor symlink once when `follow_root_symlinks == true`).
        let any_donor_writer = lanes.iter().any(|spec| {
            matches!(spec.mode, LaneMode::Writer(_))
                && matches!(
                    spec.operation,
                    WriteOperation::Mirror | WriteOperation::CreateOnly
                )
        });
        let canonical_source = if any_donor_writer {
            let (canon, _exists) = bind_dir_root(&source_root, false, follow_root_symlinks)?;
            if follow_root_symlinks {
                source_root = canon.clone();
            }
            Some(canon)
        } else if follow_root_symlinks {
            let (canon, _exists) = bind_dir_root(&source_root, true, true)?;
            source_root = canon.clone();
            Some(canon)
        } else {
            resolve_root_best_effort(&source_root)
        };

        // 2. Validate every writer lane's target root and resolve read-only roots for overlap checks.
        let mut bound_writers: Vec<(usize, PathBuf, WriteOperation, bool)> = Vec::new();
        let mut bound_readers: Vec<(usize, PathBuf)> = Vec::new();

        let mut lane_states = Vec::with_capacity(lane_count);
        let mut walker_specs = Vec::with_capacity(lane_count);

        for (idx, mut spec) in lanes.into_iter().enumerate() {
            spec.target_root = absolutize_root_lexical(spec.target_root)?;
            let (bound_target_root, frame) = match &spec.mode {
                LaneMode::ReadOnly => {
                    let resolved = if follow_root_symlinks {
                        let (canon, _exists) = bind_dir_root(&spec.target_root, true, true)?;
                        bound_readers.push((idx, canon.clone()));
                        canon
                    } else {
                        if let Some(canon) = resolve_root_best_effort(&spec.target_root) {
                            bound_readers.push((idx, canon));
                        }
                        spec.target_root
                    };
                    (resolved, LaneFrame::read_only())
                }
                LaneMode::Writer(opts) => {
                    let (canon, root_exists) = match spec.operation {
                        WriteOperation::Mirror => {
                            bind_dir_root(&spec.target_root, true, follow_root_symlinks)?
                        }
                        WriteOperation::CreateOnly => {
                            let (canon, exists) =
                                bind_dir_root(&spec.target_root, true, follow_root_symlinks)?;
                            if exists {
                                return Err(WalkerError::Policy(PolicyError::new(format!(
                                    "create-only target root already exists: {:?}",
                                    spec.target_root
                                ))));
                            }
                            (canon, false)
                        }
                        WriteOperation::Clear => {
                            bind_dir_root(&spec.target_root, false, follow_root_symlinks)?
                        }
                    };
                    let resolved = if follow_root_symlinks {
                        canon.clone()
                    } else {
                        spec.target_root
                    };
                    bound_writers.push((idx, canon, spec.operation, root_exists));
                    let root_xattrs = if let Some(ns) = opts.xattr_policy.namespace()
                        && matches!(
                            spec.operation,
                            WriteOperation::Mirror | WriteOperation::CreateOnly
                        )
                        && (!root_exists || opts.conform_existing_root_xattrs)
                    {
                        match diff_dirs_tree_inspect::read_xattrs_nofollow(&source_root, ns) {
                            Ok(diff_dirs_tree_inspect::XattrObservation::Supported(donor_set)) => {
                                if !root_exists {
                                    if donor_set.is_empty() {
                                        None
                                    } else {
                                        Some(Box::new(DesiredXattrs {
                                            policy: opts.xattr_policy,
                                            xattrs: std::sync::Arc::new(donor_set),
                                        }))
                                    }
                                } else {
                                    match diff_dirs_tree_inspect::read_xattrs_nofollow(
                                        &resolved, ns,
                                    ) {
                                        Ok(
                                            diff_dirs_tree_inspect::XattrObservation::Supported(
                                                target_set,
                                            ),
                                        ) => {
                                            if donor_set == target_set {
                                                None
                                            } else {
                                                Some(Box::new(DesiredXattrs {
                                                    policy: opts.xattr_policy,
                                                    xattrs: std::sync::Arc::new(donor_set),
                                                }))
                                            }
                                        }
                                        Ok(
                                            diff_dirs_tree_inspect::XattrObservation::Unsupported,
                                        ) => {
                                            if opts.xattr_policy.is_required() {
                                                return Err(WalkerError::Policy(PolicyError::new(
                                                    "extended attributes are unsupported on target root",
                                                )));
                                            }
                                            None
                                        }
                                        Err(err) => {
                                            return Err(WalkerError::Observe(InspectError::from(
                                                err,
                                            )));
                                        }
                                    }
                                }
                            }
                            Ok(diff_dirs_tree_inspect::XattrObservation::Unsupported) => {
                                if opts.xattr_policy.is_required() {
                                    return Err(WalkerError::Policy(PolicyError::new(
                                        "extended attributes are unsupported on donor root",
                                    )));
                                }
                                None
                            }
                            Err(err) => return Err(WalkerError::Observe(InspectError::from(err))),
                        }
                    } else {
                        None
                    };
                    let scope = if root_exists {
                        StreamScope::visible_root_with_umask_and_xattrs(
                            resolved.clone(),
                            root_xattrs,
                            opts.clone(),
                            cached_umask,
                        )
                    } else {
                        StreamScope::absent_root_with_umask_and_xattrs(
                            resolved.clone(),
                            spec.absent_root_mode,
                            root_xattrs,
                            opts.clone(),
                            cached_umask,
                        )
                    };
                    #[cfg(feature = "phase-diagnostics")]
                    let scope = scope.with_phases(config.walker.phases().cloned());
                    let frame = LaneFrame::writer(scope);
                    (resolved, frame)
                }
            };
            walker_specs.push(LaneSpec::with_state(
                bound_target_root.clone(),
                frame,
                ReadOnlyCounts::default(),
            ));
            lane_states.push(StreamLaneState {
                #[cfg(feature = "experimental-continuation")]
                mode: spec.mode,
                target_root: bound_target_root,
                accounting: ScopeAccounting::default(),
                ro_counts: ReadOnlyCounts::default(),
                finished_dirs: 0,
                finishes: Vec::new(),
                cleanups: Vec::new(),
                materialized_lazy_ancestors: Vec::new(),
                last_coverage: None,
                primary_effect_error: None,
                secondary_cleanup_errors: Vec::new(),
                observed: None,
                observed_recipe: ObservedRecipe::None,
                caller_pruned_children: 0,
            });
        }

        // 3. Reject overlapping writer target roots, source/writer target overlap (whenever any
        //    writer reads from `source_root`), and read-only/writer target overlap (independent
        //    read-only aliases remain allowed), unless `allow_overlapping_roots` is explicitly set.
        if !config.allow_overlapping_roots {
            for (pos, (w_idx, w_canon, _, _)) in bound_writers.iter().enumerate() {
                if any_donor_writer
                    && let Some(src_canon) = &canonical_source
                    && paths_overlap(src_canon, w_canon)
                {
                    return Err(WalkerError::Policy(PolicyError::new(format!(
                        "source root and writer lane {w_idx} target root overlap"
                    ))));
                }
                for (other_idx, other_canon, _, _) in &bound_writers[(pos + 1)..] {
                    if paths_overlap(w_canon, other_canon) {
                        return Err(WalkerError::Policy(PolicyError::new(format!(
                            "writer lanes {w_idx} and {other_idx} have overlapping target roots"
                        ))));
                    }
                }
                for (r_idx, r_canon) in &bound_readers {
                    if paths_overlap(w_canon, r_canon) {
                        return Err(WalkerError::Policy(PolicyError::new(format!(
                            "read-only lane {r_idx} overlaps writer lane {w_idx} target root"
                        ))));
                    }
                }
            }
        }

        let route_validation = config.walker.route_validation;
        #[cfg(feature = "parallel")]
        let mut walker_config = config.walker;
        #[cfg(not(feature = "parallel"))]
        let walker_config = config.walker;
        #[cfg(feature = "parallel")]
        if !bound_writers.is_empty() {
            // Sealed against target mutations: whenever any lane is mutating the target tree,
            // target-side prefetch stays strictly sealed.
            walker_config = walker_config.with_target_prefetch_sealed(true);
        }
        let walker =
            Walker::bind_roots_with_config(obs_policy, source_root, walker_specs, walker_config)?;

        // 3b. Active donor-read set overlap check: even if every writer is `WriteOperation::Clear`,
        //     if ANY admitted lane (including a `ReadOnly` lane) reads `source_root` (`sides.source`),
        //     reject every writer whose target overlaps `source_root` unless opted in.
        if !config.allow_overlapping_roots && !any_donor_writer && !bound_writers.is_empty() {
            let any_lane_reads_source = (0..lane_count).any(|idx| {
                walker
                    .root_lane_sides(idx)
                    .is_some_and(|sides| sides.source)
            });
            if any_lane_reads_source && let Some(src_canon) = &canonical_source {
                for (w_idx, w_canon, _, _) in &bound_writers {
                    if paths_overlap(src_canon, w_canon) {
                        return Err(WalkerError::Policy(PolicyError::new(format!(
                            "source root and writer lane {w_idx} target root overlap"
                        ))));
                    }
                }
            }
        }

        // 4. Verify admitted root sides agree with each writer lane's bound WriteOperation.
        for (w_idx, _, w_op, root_exists) in &bound_writers {
            if let Some(sides) = walker.root_lane_sides(*w_idx) {
                match w_op {
                    WriteOperation::Mirror => {
                        if !sides.source {
                            return Err(WalkerError::Policy(PolicyError::new(format!(
                                "mirror writer lane {w_idx} was admitted without observing donor root"
                            ))));
                        }
                        if *root_exists && !sides.target {
                            return Err(WalkerError::Policy(PolicyError::new(format!(
                                "mirror writer lane {w_idx} has an existing target root but was admitted without observing target"
                            ))));
                        }
                        if !*root_exists && sides.target {
                            return Err(WalkerError::Policy(PolicyError::new(format!(
                                "mirror writer lane {w_idx} has an absent target root but was admitted with target side enabled"
                            ))));
                        }
                    }
                    WriteOperation::CreateOnly => {
                        if !sides.source || sides.target {
                            return Err(WalkerError::Policy(PolicyError::new(format!(
                                "create-only writer lane {w_idx} must observe source-only (got source={}, target={})",
                                sides.source, sides.target
                            ))));
                        }
                    }
                    WriteOperation::Clear => {
                        if sides.source || !sides.target {
                            return Err(WalkerError::Policy(PolicyError::new(format!(
                                "clear writer lane {w_idx} must observe target-only (got source={}, target={})",
                                sides.source, sides.target
                            ))));
                        }
                    }
                }
            }
        }

        if config.collect_observed_summary {
            let initial_recipe = walker
                .policy()
                .fixed_recipe()
                .map_or(ObservedRecipe::None, ObservedRecipe::Single);
            for (idx, lane_state) in lane_states.iter_mut().enumerate() {
                if walker.root_lane_sides(idx) == Some(Sides::BOTH) {
                    lane_state.observed_recipe = initial_recipe;
                    lane_state.observed = Some(Summary::default());
                }
            }
        }

        #[cfg(feature = "parallel")]
        let leaf_pool = match config.parallel_leaf_workers {
            ParallelLeafWorkers::Sequential => None,
            ParallelLeafWorkers::Pool(pool) => (pool.current_num_threads() > 1).then_some(pool),
            ParallelLeafWorkers::Bounded(n) if n.get() <= 1 => None,
            ParallelLeafWorkers::Bounded(n) => {
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(n.get())
                    .build()
                    .map_err(|e| {
                        WalkerError::Policy(PolicyError::new(format!(
                            "failed to build leaf worker pool: {e}"
                        )))
                    })?;
                Some(std::sync::Arc::new(pool))
            }
        };

        Ok(Self {
            walker,
            effect_policy,
            fail_policy: config.fail_policy,
            retain_finished_paths: config.retain_finished_paths,
            route_validation,
            #[cfg(feature = "experimental-continuation")]
            policy_identity: config.policy_identity,
            lanes: lane_states,
            leaf_scratch: scope::LeafPathScratch::default(),
            sharing_donor_cache_stats: DonorSharingCacheStats::default(),
            #[cfg(feature = "parallel")]
            leaf_pool,
        })
    }

    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn walker(&self) -> &Walker<P, LaneFrame, ReadOnlyCounts> {
        &self.walker
    }

    pub fn metrics(&self) -> WalkerMetrics {
        self.walker.metrics()
    }

    pub fn is_finished(&self) -> bool {
        self.walker.is_finished()
    }

    /// Returns `true` if any active frame is inside a pinned region (`ExpandStage`,
    /// `LazyConditional`, `RemoveDir`, `PrivateStage`, unfinalized `CreateDir`, or a
    /// relaxed / `desired_mode` `Visible` dir) or any lane is unwinding.
    pub fn is_pinned(&self) -> bool {
        self.walker.has_unwinding_lanes() || self.walker.any_state(LaneFrame::is_pinned)
    }

    /// Returns `true` if the very next [`Self::step_once`] would enter an unentered pending
    /// child whose opening intent opens a pinned scope (`CreateDir`, `CreateIfNeeded`,
    /// `Expand`, `RemoveDir`, or `Visible` with a pending `desired_mode`).
    pub fn next_step_would_enter_pinned(&self) -> bool {
        self.walker.any_next_pending_child_state(|frame| {
            frame
                .as_pending_intent()
                .is_some_and(ChildOpenIntent::opens_pinned_scope)
        })
    }

    /// Safely suppress all unentered pending child descents for `lane` on the current top
    /// visited frame.
    ///
    /// Because all queued child edges are strictly inert (`LaneFrame::PendingWriter` /
    /// `LaneFrame::ReadOnly` with zero physical directories or stages created until entry),
    /// dropping them leaks zero disk resources, emits zero `Step::Cleanup` events, and
    /// records the pruned count on the top frame so subtree [`Coverage`] folds upward as
    /// [`Coverage::Partial`].
    ///
    /// Returns the number of pending child directories suppressed (`0` if the stream is
    /// finished, the top frame has not been visited yet, or `lane` is not active).
    pub fn prune_pending_children(&mut self, lane: usize) -> usize {
        if !matches!(self.walker.lane_outcome(lane), Some(LaneOutcome::Active)) {
            return 0;
        }
        // Refuse caller pruning while `lane`'s top active frame is inside an unpublished
        // `ExpandStage`, `PrivateStage`, or nested `inside_private` descendant so caller
        // pruning can never publish a half-empty private stage or replace an old leaf with
        // an empty `Expand` directory. Pruning unentered pending children from a `Visible`
        // parent before entering them remains allowed.
        if self
            .walker
            .top_frame_state(lane)
            .is_some_and(LaneFrame::is_unpublished_private)
        {
            return 0;
        }
        let pruned = self.walker.prune_top_children(lane);
        if pruned > 0
            && let Some(summary) = self.lanes.get_mut(lane).and_then(|l| l.observed.as_mut())
            && let Some((rel, state)) = self.walker.open_frame_states(lane).next_back()
            && state.obs_track().both_sides()
        {
            summary.pruned.push(rel.to_path_buf());
        }
        pruned
    }

    /// Abort all active lanes without admitting any fresh work, unwind all started scopes
    /// through `Step::Cleanup`, and return any secondary cleanup errors encountered.
    pub fn abort_and_drain(
        &mut self,
        reason: impl Into<String>,
    ) -> Result<Vec<LaneError>, WalkerError> {
        self.walker.abort_all(reason);
        while self.step_once()? {}
        let mut cleanup_errors = Vec::new();
        for outcome in self.walker.outcomes() {
            if let LaneOutcome::Failed {
                secondary_cleanup, ..
            } = outcome
            {
                cleanup_errors.extend(secondary_cleanup.iter().cloned());
            }
        }
        Ok(cleanup_errors)
    }

    /// Execute exactly one `Walker::next_step()` iteration.
    /// Returns `Ok(true)` if a step was processed, or `Ok(false)` when traversal is complete.
    pub fn step_once(&mut self) -> Result<bool, WalkerError> {
        #[cfg(feature = "parallel")]
        {
            let owned_pool = self.leaf_pool.clone();
            self.step_once_inner(owned_pool.as_deref())
        }
        #[cfg(not(feature = "parallel"))]
        {
            self.step_once_inner(std::marker::PhantomData)
        }
    }

    /// Execute one `Walker::next_step()` iteration using a caller-borrowed Rayon thread pool
    /// for disjoint sibling `CreateLeaf` batches inside absent/private scopes.
    #[cfg(feature = "parallel")]
    pub fn step_once_in_pool(&mut self, pool: &rayon::ThreadPool) -> Result<bool, WalkerError> {
        let active_pool = (pool.current_num_threads() > 1).then_some(pool);
        self.step_once_inner(active_pool)
    }

    /// Drive the stream to completion using a caller-borrowed Rayon thread pool for disjoint
    /// sibling `CreateLeaf` batches inside absent/private scopes.
    #[cfg(feature = "parallel")]
    pub fn run_to_completion_in_pool(
        mut self,
        pool: &rayon::ThreadPool,
    ) -> Result<StreamSyncReport, WalkerError> {
        while self.step_once_in_pool(pool)? {}
        Ok(self.into_report())
    }

    fn step_once_inner(&mut self, active_pool: LeafPoolRef<'_>) -> Result<bool, WalkerError> {
        #[cfg(not(feature = "parallel"))]
        let _ = active_pool;
        let mut trigger_soft_abort: Option<String> = None;
        let stepped = {
            let Some(step) = self.walker.next_step()? else {
                return Ok(false);
            };

            match step {
                Step::Group(mut visit) => {
                    // Unified `SoftFailFast`: if a peer lane failed during observation or route
                    // admission on this step, stop BEFORE mutating or committing any peer lane!
                    if self.fail_policy == FailPolicy::SoftFailFast && visit.has_unwinding_lanes() {
                        let reason = visit
                            .first_unwinding_error_message()
                            .unwrap_or_else(|| "observation or route failure".to_owned());
                        drop(visit);
                        trigger_soft_abort = Some(reason);
                    } else {
                        let participating = visit.participating_lanes();
                        let mut plan = CommitPlan::default();

                        for lane_id in participating {
                            let is_writer =
                                visit.lane_state(lane_id).is_some_and(LaneFrame::is_writer);
                            if !is_writer {
                                // Pure read-only lane: fold local counts & accept default descents.
                                let mut child_descents = Vec::new();
                                let mut local_counts = ReadOnlyCounts::default();
                                let mut obs_track = visit
                                    .lane_state(lane_id)
                                    .map_or_else(ObsTrack::new, LaneFrame::obs_track);
                                if let Some(obs) = visit.lane(lane_id) {
                                    let lane_state = &mut self.lanes[lane_id];
                                    if let Some(summary) = &mut lane_state.observed
                                        && obs.sides() == Sides::BOTH
                                    {
                                        lane_state.observed_recipe.merge(obs.observed_recipe());
                                        fold_observed_group(summary, &obs, None, &mut obs_track);
                                    }
                                    let child_obs = ObsTrack::child_of(obs_track);
                                    let mut stopped_paired = 0u64;
                                    let is_paired_dir_visit = obs.sides() == Sides::BOTH;
                                    for idx in 0..obs.len() {
                                        let entry = obs.entry(idx);
                                        if !entry.omitted {
                                            local_counts.entries_observed += 1;
                                            match (entry.source_kind(), entry.target_kind()) {
                                                (
                                                    SourceObservation::Observed(
                                                        Available::Present(_),
                                                    ),
                                                    Available::Absent,
                                                ) => {
                                                    local_counts.source_only += 1;
                                                }
                                                (
                                                    SourceObservation::Observed(Available::Absent),
                                                    Available::Present(_),
                                                ) => {
                                                    local_counts.target_only += 1;
                                                }
                                                _ => match entry.comparison {
                                                    Comparison::Equal => local_counts.equal += 1,
                                                    Comparison::Different => {
                                                        local_counts.different += 1
                                                    }
                                                    _ => {}
                                                },
                                            }
                                        }
                                        let descent_opt = obs.default_descent(idx);
                                        if let Some(descent) = descent_opt {
                                            child_descents.push(ChildChoice {
                                                name: entry.name.to_os_string(),
                                                sides: descent.sides,
                                                context: descent.context.clone(),
                                                state: LaneFrame::read_only_with_obs(child_obs),
                                                acc: ReadOnlyCounts::default(),
                                            });
                                        }
                                        if is_paired_dir_visit
                                            && obs.entry_summary(idx).is_paired_directory()
                                            && !descent_opt.is_some_and(|d| d.sides == Sides::BOTH)
                                        {
                                            stopped_paired += 1;
                                        }
                                    }
                                    if stopped_paired > 0
                                        && let Some(summary) = &mut self.lanes[lane_id].observed
                                    {
                                        summary.stopped_paired += stopped_paired;
                                        summary.scoped = true;
                                    }
                                }
                                if let Some(slot_obs) = visit
                                    .lane_state_mut(lane_id)
                                    .and_then(LaneFrame::obs_track_mut)
                                {
                                    *slot_obs = obs_track;
                                }
                                if let Some(acc) = visit.lane_acc_mut(lane_id) {
                                    acc.merge_from(&local_counts);
                                }
                                plan.lanes.push(LaneCommit {
                                    lane: lane_id,
                                    child_descents,
                                    extra_pruned_children: 0,
                                });
                                continue;
                            }

                            // Lazy child scope materialization: if this writer frame was queued as an
                            // inert `PendingWriter(ChildOpenIntent)`, materialize its physical scope
                            // NOW on entry (keeping active stages strictly `O(depth)`!).
                            let pending_intent = visit
                                .lane_state(lane_id)
                                .and_then(LaneFrame::as_pending_intent)
                                .cloned();
                            if let Some(intent) = pending_intent {
                                let rel = visit.relative().to_path_buf();
                                let name = rel
                                    .file_name()
                                    .expect("non-root pending child frame must have a basename")
                                    .to_os_string();
                                let open_res = {
                                    let (cur_state, parent_state) = visit
                                        .lane_and_parent_state_mut(lane_id)
                                        .expect("participating child lane");
                                    let parent_scope = parent_state
                                .and_then(LaneFrame::as_writer_mut)
                                .expect("pending writer child must have materialized writer parent");
                                    match parent_scope.open_child_from_intent(&name, rel, intent) {
                                        Ok(child_scope) => {
                                            *cur_state = LaneFrame::writer(child_scope);
                                            Ok(())
                                        }
                                        Err(err) => Err(err),
                                    }
                                };
                                if let Err(err) = open_res {
                                    let msg = err.to_string();
                                    let sec_errs: Vec<LaneError> = err
                                        .secondary
                                        .iter()
                                        .cloned()
                                        .map(EffectError::into_lane_error)
                                        .collect();
                                    self.lanes[lane_id]
                                        .primary_effect_error
                                        .get_or_insert(err.clone());
                                    if sec_errs.is_empty() {
                                        visit.fail_lane(lane_id, err.into_lane_error(), 0);
                                    } else {
                                        visit.fail_lane_with_secondary(
                                            lane_id,
                                            err.into_lane_error(),
                                            sec_errs,
                                            0,
                                        );
                                    }
                                    if self.fail_policy == FailPolicy::SoftFailFast {
                                        trigger_soft_abort.get_or_insert(msg);
                                        break;
                                    }
                                    continue;
                                }
                            }

                            // Writer lane: attach live active-ancestry `AdmittedRoute` to scope.
                            let target_route = visit.target_route(lane_id).cloned();
                            let (lane_xattr_policy, lane_copy_policy) =
                                if let Some(LaneFrame::Writer(scope)) =
                                    visit.lane_state_mut(lane_id)
                                {
                                    scope.attach_target_route(target_route);
                                    (scope.options.xattr_policy, scope.options.copy_policy)
                                } else {
                                    (XattrSyncPolicy::Disabled, crate::CopyPolicy::Copy)
                                };

                            // Slot-bound lowering: policy selects legal choices by `slot_idx` through
                            // `SelectionBuilder` (zero allocs for settled `Keep` leaves!), and we seal
                            // and validate the entire immediate batch BEFORE the first filesystem write!
                            let sealed = {
                                let enrichable =
                                    visit.lane_mut(lane_id).expect("participating lane");
                                let mut builder = SelectionBuilder::new_with_options(
                                    enrichable,
                                    lane_xattr_policy,
                                    lane_copy_policy,
                                );
                                self.effect_policy
                                    .select(&mut builder)
                                    .and_then(|()| builder.seal())
                            };

                            let mut sealed = match sealed {
                                Ok(batch) => batch,
                                Err(err) => {
                                    let msg = err.to_string();
                                    let sec_errs: Vec<LaneError> = err
                                        .secondary
                                        .iter()
                                        .cloned()
                                        .map(EffectError::into_lane_error)
                                        .collect();
                                    self.lanes[lane_id]
                                        .primary_effect_error
                                        .get_or_insert(err.clone());
                                    if sec_errs.is_empty() {
                                        visit.fail_lane(lane_id, err.into_lane_error(), 0);
                                    } else {
                                        visit.fail_lane_with_secondary(
                                            lane_id,
                                            err.into_lane_error(),
                                            sec_errs,
                                            0,
                                        );
                                    }
                                    if self.fail_policy == FailPolicy::SoftFailFast {
                                        trigger_soft_abort.get_or_insert(msg);
                                        break;
                                    }
                                    continue;
                                }
                            };

                            // Ensure absent root directory exists before applying entries (if any).
                            let mut child_descents: Vec<
                                ChildChoice<P::Context, LaneFrame, ReadOnlyCounts>,
                            > = Vec::new();
                            let mut lane_error: Option<EffectError> = None;

                            // Temporarily extract the writer scope so execution can borrow the live
                            // `ObservedLane` (`visit.lane(lane_id)`) and `&P` (`visit.policy()`) with
                            // ZERO basename/relative-path clones on leaf effects!
                            let mut scope =
                                match visit.lane_state_mut(lane_id).expect("writer state") {
                                    LaneFrame::Writer(s) => std::mem::replace(
                                        s.as_mut(),
                                        StreamScope::empty_placeholder(),
                                    ),
                                    LaneFrame::ReadOnly(_) | LaneFrame::PendingWriter(_) => {
                                        unreachable!()
                                    }
                                };

                            // Fold the sealed selection receipt (lending `sealed.planned_actions()` with
                            // ZERO extra `Vec` allocation!) and optional pre-application paired `Summary`
                            // BEFORE any filesystem write executes so mid-batch failures preserve truthful
                            // `planned`, `policy`, and `observed` totals!
                            {
                                let obs = visit.lane(lane_id).expect("participating lane");
                                let receipt = SelectionReceipt::from_sealed(&obs, &sealed);
                                scope.record_selection_receipt(receipt);
                                scope.record_sharing_accounting(sealed.sharing_accounting.take());
                                let lane_state = &mut self.lanes[lane_id];
                                if let Some(summary) = &mut lane_state.observed
                                    && obs.sides() == Sides::BOTH
                                {
                                    lane_state.observed_recipe.merge(obs.observed_recipe());
                                    fold_observed_group(
                                        summary,
                                        &obs,
                                        Some(receipt),
                                        scope.obs_track_mut(),
                                    );
                                    let stopped_paired = count_writer_stopped_paired(&obs, &sealed);
                                    if stopped_paired > 0 {
                                        summary.stopped_paired += stopped_paired;
                                        summary.scoped = true;
                                    }
                                }
                            }

                            // Refuse any `Collapse` whose directory coordinate does not have unrestricted
                            // recursive physical subtree authority under the active `DirectoryInput`
                            // BEFORE touching disk (before `ensure_root_exists`, preflight, `chmod`, or `unlink`).
                            {
                                let obs = visit.lane(lane_id).expect("participating lane");
                                for op in &sealed.ops {
                                    if matches!(op.action, BoundAction::Collapse { .. }) {
                                        let collapse_rel = obs.entry(op.slot_idx).rel;
                                        if !visit
                                            .config()
                                            .input
                                            .allows_unrestricted_subtree_collapse(collapse_rel)
                                        {
                                            lane_error = Some(EffectError::refused(
                                                "collapse",
                                                collapse_rel,
                                                "refusing directory-to-leaf collapse under narrowed manifest focus",
                                            ));
                                            break;
                                        }
                                    }
                                }
                            }

                            if lane_error.is_none()
                                && let Err(err) = scope.ensure_root_exists()
                            {
                                lane_error = Some(err);
                            }

                            if lane_error.is_none() {
                                let mut donor_sharing = visit.take_donor_sharing();
                                {
                                    let obs = visit.lane(lane_id).expect("participating lane");
                                    let avoid_stage_names: Option<
                                        std::sync::Arc<[std::ffi::OsString]>,
                                    > = if !scope.inside_private
                                        && sealed.ops.iter().any(|op| {
                                            matches!(op.action, BoundAction::CreateDir { .. })
                                        }) {
                                        let colliding: Vec<std::ffi::OsString> = obs
                                            .entries()
                                            .filter(|e| {
                                                e.name
                                                    .as_encoded_bytes()
                                                    .starts_with(b".diff-dirs-stage-")
                                            })
                                            .map(|e| e.name.to_os_string())
                                            .collect();
                                        if colliding.is_empty() {
                                            None
                                        } else {
                                            Some(colliding.into())
                                        }
                                    } else {
                                        None
                                    };
                                    #[cfg(feature = "parallel")]
                                    let run_parallel_leaves = if active_pool.is_some()
                                        && scope.allows_parallel_create_leaves()
                                    {
                                        let mut create_leaf_count = 0usize;
                                        let mut has_other_leaf_op = false;
                                        for op in &sealed.ops {
                                            match &op.action {
                                                BoundAction::CreateLeaf { .. } => {
                                                    create_leaf_count += 1
                                                }
                                                BoundAction::TraverseDir { .. }
                                                | BoundAction::KeepDir { .. }
                                                | BoundAction::CreateDir { .. }
                                                | BoundAction::CreateRouteIfNeeded { .. }
                                                | BoundAction::CreateIfNeeded { .. }
                                                | BoundAction::RemoveDir { .. }
                                                | BoundAction::Expand { .. } => {}
                                                _ => {
                                                    has_other_leaf_op = true;
                                                    break;
                                                }
                                            }
                                        }
                                        !has_other_leaf_op && create_leaf_count >= 2
                                    } else {
                                        false
                                    };
                                    #[cfg(feature = "parallel")]
                        let mut parallel_leaves: Vec<(&std::ffi::OsStr, &Path, &policy::LeafPayload)> =
                            if run_parallel_leaves { Vec::with_capacity(sealed.ops.len()) } else { Vec::new() };

                                    if sealed.kept_leaves > 0
                                        && matches!(scope.kind, ScopeKind::RemoveDir)
                                    {
                                        scope.note_retained_descendant();
                                    }
                                    for op in &sealed.ops {
                                        let view = obs.entry(op.slot_idx);
                                        match &op.action {
                                            BoundAction::TraverseDir {
                                                sides,
                                                child_context,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::Visible {
                                                            desired_mode: None,
                                                            desired_xattrs: None,
                                                        },
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            BoundAction::KeepDir {
                                                sides,
                                                child_context,
                                                desired_mode,
                                                desired_xattrs,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::Visible {
                                                            desired_mode: *desired_mode,
                                                            desired_xattrs: desired_xattrs.clone(),
                                                        },
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            BoundAction::CreateDir {
                                                mode,
                                                desired_mode,
                                                desired_xattrs,
                                                sides,
                                                child_context,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::CreateDir {
                                                            create_mode: *mode,
                                                            desired_mode: *desired_mode,
                                                            desired_xattrs: desired_xattrs.clone(),
                                                            avoid_stage_names: avoid_stage_names
                                                                .clone(),
                                                        },
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            BoundAction::CreateRouteIfNeeded {
                                                sides,
                                                child_context,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::CreateIfNeeded {
                                                            desired_mode: None,
                                                            desired_xattrs: None,
                                                        },
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            BoundAction::CreateIfNeeded {
                                                desired_mode,
                                                desired_xattrs,
                                                sides,
                                                child_context,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::CreateIfNeeded {
                                                            desired_mode: Some(*desired_mode),
                                                            desired_xattrs: desired_xattrs.clone(),
                                                        },
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            BoundAction::RemoveDir {
                                                sides,
                                                child_context,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::RemoveDir,
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            BoundAction::Expand {
                                                desired_mode,
                                                desired_xattrs,
                                                sides,
                                                child_context,
                                                old_kind,
                                            } => {
                                                child_descents.push(ChildChoice {
                                                    name: view.name.to_os_string(),
                                                    sides: *sides,
                                                    context: child_context.clone(),
                                                    state: LaneFrame::pending_writer(
                                                        ChildOpenIntent::Expand {
                                                            desired_mode: *desired_mode,
                                                            desired_xattrs: desired_xattrs.clone(),
                                                            old_kind: *old_kind,
                                                        },
                                                    ),
                                                    acc: ReadOnlyCounts::default(),
                                                });
                                            }
                                            #[cfg(feature = "parallel")]
                                            BoundAction::CreateLeaf { payload }
                                                if run_parallel_leaves =>
                                            {
                                                parallel_leaves
                                                    .push((view.name, view.rel, payload));
                                            }
                                            _ => {
                                                let (donor_abs, donor_meta) = match view.source {
                                                    SourceObservation::Observed(Some(s)) => {
                                                        (Some(s.abs), s.attributes.present())
                                                    }
                                                    _ => (None, None),
                                                };
                                                let target_meta = view
                                                    .target
                                                    .and_then(|t| t.attributes.present());
                                                let observed_leaf = ObservedLeafMeta {
                                                    donor_abs,
                                                    donor_meta,
                                                    target_meta,
                                                };
                                                let res = scope.apply_bound_leaf_action(
                                                    lane_id,
                                                    obs.group_slot_index(op.slot_idx),
                                                    view.name,
                                                    view.rel,
                                                    observed_leaf,
                                                    &op.action,
                                                    visit.policy(),
                                                    &self.effect_policy,
                                                    self.route_validation,
                                                    visit.resources(),
                                                    &mut donor_sharing,
                                                    &mut self.leaf_scratch,
                                                );
                                                if let Err(err) = res {
                                                    lane_error = Some(err);
                                                    break;
                                                }
                                            }
                                        }
                                    }

                                    #[cfg(feature = "parallel")]
                                    if lane_error.is_none()
                                        && run_parallel_leaves
                                        && let Some(pool) = active_pool
                                        && let Err(err) = scope
                                            .apply_parallel_create_leaves(pool, &parallel_leaves)
                                    {
                                        lane_error = Some(err);
                                    }
                                }
                                visit.restore_donor_sharing(donor_sharing);
                            }

                            // All queued `child_descents` are inert `PendingWriter` intents (0 disk resources),
                            // so failure mid-group has zero unentered sibling stages to clean up!
                            if let Some(err) = lane_error {
                                *visit.lane_state_mut(lane_id).expect("writer state") =
                                    LaneFrame::writer(scope);
                                let msg = err.to_string();
                                let sec_errs: Vec<LaneError> = err
                                    .secondary
                                    .iter()
                                    .cloned()
                                    .map(EffectError::into_lane_error)
                                    .collect();
                                self.lanes[lane_id]
                                    .primary_effect_error
                                    .get_or_insert(err.clone());
                                if sec_errs.is_empty() {
                                    visit.fail_lane(lane_id, err.into_lane_error(), 0);
                                } else {
                                    visit.fail_lane_with_secondary(
                                        lane_id,
                                        err.into_lane_error(),
                                        sec_errs,
                                        0,
                                    );
                                }
                                if self.fail_policy == FailPolicy::SoftFailFast {
                                    trigger_soft_abort.get_or_insert(msg);
                                    break;
                                }
                            } else {
                                *visit.lane_state_mut(lane_id).expect("writer state") =
                                    LaneFrame::writer(scope);
                                plan.lanes.push(LaneCommit {
                                    lane: lane_id,
                                    child_descents,
                                    extra_pruned_children: 0,
                                });
                            }
                            // `sealed` drops right here — 0 queued future prepared batches!
                        }

                        // Fold per-directory donor extent-sharing cache stats before dropping live group.
                        self.sharing_donor_cache_stats
                            .merge_from(visit.donor_sharing_stats());

                        // Commit drops the live observation slab immediately (`active_live_batches -> 0`).
                        visit.commit(plan);
                    }
                }

                Step::Finish(mut finish) => {
                    let lane_id = finish.lane;
                    let coverage = finish.coverage;
                    let caller_pruned = finish.caller_pruned_children();
                    let stopped_paired = finish.stopped_paired_children();
                    let focused_scope = finish.is_focused_scope();
                    let is_root = finish.parent_state.is_none();

                    match &mut finish.state {
                        LaneFrame::ReadOnly(obs_track) => {
                            let mut acc = finish.acc;
                            acc.dirs_finished += 1;
                            if let Some(parent_acc) = finish.parent_acc {
                                parent_acc.merge_from(&acc);
                            } else {
                                self.lanes[lane_id].ro_counts.merge_from(&acc);
                            }
                            if let Some(summary) = &mut self.lanes[lane_id].observed {
                                if obs_track.both_sides() && obs_track.subtree_changed() {
                                    summary.changed_dirs.push(finish.relative.clone());
                                    if let Some(parent_obs) = finish
                                        .parent_state
                                        .as_deref_mut()
                                        .and_then(LaneFrame::obs_track_mut)
                                    {
                                        parent_obs.mark_subtree_changed();
                                    }
                                }
                                if focused_scope
                                    || stopped_paired > 0
                                    || (coverage != Coverage::Complete
                                        && summary.pruned.is_empty()
                                        && summary.excluded == 0)
                                {
                                    summary.scoped = true;
                                }
                            }
                            self.lanes[lane_id].finished_dirs += 1;
                            if is_root {
                                self.lanes[lane_id].caller_pruned_children += caller_pruned;
                            }
                            if self.retain_finished_paths {
                                self.lanes[lane_id].finishes.push(finish.relative);
                            }
                            self.lanes[lane_id].last_coverage = Some(coverage);
                        }
                        LaneFrame::PendingWriter(_) => {
                            // Inert unmaterialized frame cannot legitimately reach `Step::Finish`.
                        }
                        LaneFrame::Writer(scope) => {
                            let parent_writer = finish
                                .parent_state
                                .as_deref_mut()
                                .and_then(LaneFrame::as_writer_mut);
                            match scope.finalize_with_coverage_and_pruning(
                                parent_writer,
                                coverage == Coverage::Complete,
                                caller_pruned,
                            ) {
                                Ok(()) => {
                                    if scope.did_materialize_lazy_self() {
                                        self.lanes[lane_id]
                                            .materialized_lazy_ancestors
                                            .push(finish.relative.clone());
                                    }
                                    if let Some(summary) = &mut self.lanes[lane_id].observed {
                                        if scope.obs_both_sides() && scope.obs_subtree_changed() {
                                            summary.changed_dirs.push(finish.relative.clone());
                                            if let Some(p) = finish
                                                .parent_state
                                                .as_deref_mut()
                                                .and_then(LaneFrame::as_writer_mut)
                                            {
                                                p.mark_obs_subtree_changed();
                                            }
                                        }
                                        if focused_scope
                                            || stopped_paired > 0
                                            || (coverage != Coverage::Complete
                                                && summary.pruned.is_empty()
                                                && summary.excluded == 0)
                                        {
                                            summary.scoped = true;
                                        }
                                    }
                                    if is_root {
                                        self.lanes[lane_id]
                                            .accounting
                                            .merge_from(&scope.accounting);
                                        self.lanes[lane_id].caller_pruned_children += caller_pruned;
                                    }
                                    self.lanes[lane_id].finished_dirs += 1;
                                    if self.retain_finished_paths {
                                        self.lanes[lane_id].finishes.push(finish.relative);
                                    }
                                    self.lanes[lane_id].last_coverage = Some(coverage);
                                }
                                Err(err) => {
                                    let msg = err.to_string();
                                    let mut sec_errs: Vec<LaneError> = err
                                        .secondary
                                        .iter()
                                        .cloned()
                                        .map(EffectError::into_lane_error)
                                        .collect();
                                    self.lanes[lane_id]
                                        .primary_effect_error
                                        .get_or_insert(err.clone());
                                    // Best-effort cleanup of this scope's stage if finalize failed on a private/expand stage!
                                    let parent_for_cleanup = finish
                                        .parent_state
                                        .as_deref_mut()
                                        .and_then(LaneFrame::as_writer_mut);
                                    if let Err(ce) =
                                        scope.cleanup_on_failure_effect(parent_for_cleanup)
                                    {
                                        self.lanes[lane_id]
                                            .secondary_cleanup_errors
                                            .push(ce.clone());
                                        sec_errs.push(ce.into_lane_error());
                                    }
                                    if scope.did_materialize_lazy_self() {
                                        self.lanes[lane_id]
                                            .materialized_lazy_ancestors
                                            .push(finish.relative.clone());
                                    }
                                    if let Some(summary) = &mut self.lanes[lane_id].observed {
                                        if scope.obs_both_sides() && scope.obs_subtree_changed() {
                                            summary.changed_dirs.push(finish.relative.clone());
                                            if let Some(p) = finish
                                                .parent_state
                                                .as_deref_mut()
                                                .and_then(LaneFrame::as_writer_mut)
                                            {
                                                p.mark_obs_subtree_changed();
                                            }
                                        }
                                        if focused_scope || stopped_paired > 0 {
                                            summary.scoped = true;
                                        }
                                    }
                                    if is_root {
                                        self.lanes[lane_id]
                                            .accounting
                                            .merge_from(&scope.accounting);
                                        self.lanes[lane_id].caller_pruned_children += caller_pruned;
                                    }
                                    let visible = self.lanes[lane_id].accounting.visible_completed;
                                    finish.fail_finalization_with_secondary(
                                        err.into_lane_error(),
                                        sec_errs,
                                        visible,
                                    );
                                    if self.fail_policy == FailPolicy::SoftFailFast {
                                        trigger_soft_abort.get_or_insert(msg);
                                    }
                                }
                            }
                        }
                    }
                }

                Step::Cleanup(mut cleanup) => {
                    let lane_id = cleanup.lane;
                    let rel = cleanup.relative.clone();
                    let was_visited = cleanup.was_visited;
                    let focused_scope = cleanup.is_focused_scope();
                    let stopped_paired = cleanup.stopped_paired_children();
                    let is_root = cleanup.parent_state.is_none();
                    let primary_msg = cleanup.primary_error.to_string();
                    self.lanes[lane_id].caller_pruned_children += cleanup.caller_pruned_children();
                    self.lanes[lane_id].cleanups.push(CleanupEvent {
                        relative: rel.clone(),
                        was_visited,
                    });

                    let mut secondary: Option<LaneError> = None;
                    let mut visible_override: Option<usize> = None;

                    if (focused_scope || stopped_paired > 0)
                        && let Some(summary) = &mut self.lanes[lane_id].observed
                    {
                        summary.scoped = true;
                    }

                    if let LaneFrame::Writer(scope) = &mut cleanup.state {
                        let parent_writer = cleanup
                            .parent_state
                            .as_deref_mut()
                            .and_then(LaneFrame::as_writer_mut);
                        if let Err(sec) = scope.cleanup_on_failure_effect(parent_writer) {
                            self.lanes[lane_id]
                                .secondary_cleanup_errors
                                .push(sec.clone());
                            secondary = Some(sec.into_lane_error());
                        }
                        if scope.did_materialize_lazy_self() {
                            self.lanes[lane_id]
                                .materialized_lazy_ancestors
                                .push(rel.clone());
                        }
                        if let Some(summary) = &mut self.lanes[lane_id].observed
                            && scope.obs_both_sides()
                            && scope.obs_subtree_changed()
                        {
                            summary.changed_dirs.push(rel);
                            if let Some(p) = cleanup
                                .parent_state
                                .as_deref_mut()
                                .and_then(LaneFrame::as_writer_mut)
                            {
                                p.mark_obs_subtree_changed();
                            }
                        }
                        if is_root {
                            self.lanes[lane_id].accounting.merge_from(&scope.accounting);
                            visible_override =
                                Some(self.lanes[lane_id].accounting.visible_completed);
                        }
                    } else if let LaneFrame::ReadOnly(obs_track) = &cleanup.state
                        && let Some(summary) = &mut self.lanes[lane_id].observed
                        && obs_track.both_sides()
                        && obs_track.subtree_changed()
                    {
                        summary.changed_dirs.push(rel);
                        if let Some(parent_obs) = cleanup
                            .parent_state
                            .as_deref_mut()
                            .and_then(LaneFrame::obs_track_mut)
                        {
                            parent_obs.mark_subtree_changed();
                        }
                    }
                    cleanup.finish(secondary, visible_override);

                    // Unified `SoftFailFast`: also catch observation/route failures that went
                    // directly to `Step::Cleanup` while peer lanes remain active elsewhere.
                    if self.fail_policy == FailPolicy::SoftFailFast {
                        trigger_soft_abort.get_or_insert(primary_msg);
                    }
                }
            }
            true
        };

        if let Some(reason) = trigger_soft_abort
            && self.walker.has_active_lanes()
        {
            self.walker.abort_all(format!("soft fail-fast: {reason}"));
        }

        Ok(stepped)
    }

    /// Drive the stream to completion and return per-lane reports and exact walker metrics.
    pub fn run_to_completion(mut self) -> Result<StreamSyncReport, WalkerError> {
        while self.step_once()? {}
        Ok(self.into_report())
    }

    /// Build a non-consuming point-in-time [`StreamSyncReport`] folding currently open
    /// frames' accounting, read-only counts, and observed summary without mutating or
    /// consuming the stream.
    pub fn report_snapshot(&self) -> StreamSyncReport {
        let metrics = self.walker.metrics();
        let outcomes = self.walker.outcomes();
        let lanes = outcomes
            .iter()
            .zip(&self.lanes)
            .enumerate()
            .map(|(lane, (outcome, state))| {
                let mut accounting = state.accounting.clone();
                let mut materialized_lazy_ancestors = state.materialized_lazy_ancestors.clone();
                for (rel, frame_state) in self.walker.open_frame_states(lane) {
                    if let LaneFrame::Writer(scope) = frame_state {
                        scope.fold_into_snapshot_accounting(&mut accounting);
                        if scope.has_uncredited_lazy_materialization() {
                            materialized_lazy_ancestors.push(rel.to_path_buf());
                        }
                    }
                }
                let total_caller_pruned =
                    state.caller_pruned_children + self.walker.open_caller_pruned_children(lane);
                accounting.caller_pruned_children = total_caller_pruned;
                accounting.policy.satisfied =
                    matches!(outcome, LaneOutcome::Completed | LaneOutcome::PrunedAtRoot)
                        && total_caller_pruned == 0;
                if *outcome == LaneOutcome::PrunedAtRoot {
                    accounting.policy.excluded += 1;
                }

                let mut read_only_counts = state.ro_counts.clone();
                for (_, frame_ro) in self.walker.open_frame_accs(lane) {
                    read_only_counts.merge_from(frame_ro);
                }

                let open_pruned = self.walker.open_pruned_children(lane);
                let open_stopped_paired = self.walker.open_stopped_paired_children(lane);
                let open_focused = self.walker.open_focused_scope(lane);
                let open_partial = open_pruned > 0 || open_stopped_paired > 0 || open_focused;

                let last_coverage = match (state.last_coverage, open_partial) {
                    (Some(Coverage::Partial { pruned_children }), true) => {
                        Some(Coverage::Partial {
                            pruned_children: pruned_children.max(open_pruned),
                        })
                    }
                    (Some(Coverage::Complete) | None, true) => Some(Coverage::Partial {
                        pruned_children: open_pruned,
                    }),
                    (existing, false) => existing,
                };

                let observed = state.observed.clone().map(|mut summary| {
                    let mut propagated = false;
                    for (rel, frame_state) in self.walker.open_frame_states(lane).rev() {
                        let obs = frame_state.obs_track();
                        if obs.both_sides() && (obs.subtree_changed() || propagated) {
                            summary.changed_dirs.push(rel.to_path_buf());
                            propagated = true;
                        }
                    }
                    if open_focused || open_stopped_paired > 0 || summary.stopped_paired > 0 {
                        summary.scoped = true;
                    }
                    summary.comparator = state
                        .observed_recipe
                        .single()
                        .map(ComparisonRecipe::identity);
                    summary.state = match outcome {
                        LaneOutcome::Completed | LaneOutcome::PrunedAtRoot => ScanState::Complete,
                        LaneOutcome::Failed { .. } => ScanState::Failed,
                        LaneOutcome::Active => ScanState::Incomplete,
                    };
                    summary
                });

                StreamLaneReport {
                    lane,
                    target_root: state.target_root.clone(),
                    outcome: outcome.clone(),
                    primary_effect_error: state.primary_effect_error.clone(),
                    secondary_cleanup_errors: state.secondary_cleanup_errors.clone(),
                    accounting,
                    read_only_counts,
                    finished_dirs: state.finished_dirs,
                    finishes: state.finishes.clone(),
                    cleanups: state.cleanups.clone(),
                    materialized_lazy_ancestors,
                    last_coverage,
                    observed,
                }
            })
            .collect();

        StreamSyncReport {
            lanes,
            metrics,
            peak_queued_prepared: 0,
            sharing_donor_cache_stats: self.sharing_donor_cache_stats,
        }
    }

    /// Consume a stream into its [`StreamSyncReport`] (folding any open frames identically to
    /// [`Self::report_snapshot`]).
    pub fn into_report(self) -> StreamSyncReport {
        self.report_snapshot()
    }

    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn source_root(&self) -> &Path {
        self.walker
            .source_root()
            .expect("SyncStream walker always binds a donor source_root")
    }

    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn lanes(&self) -> &[StreamLaneState] {
        &self.lanes
    }

    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn retain_finished_paths(&self) -> bool {
        self.retain_finished_paths
    }

    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn effect_policy(&self) -> &E {
        &self.effect_policy
    }

    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn policy_identity(&self) -> Option<&str> {
        self.policy_identity.as_deref()
    }

    #[cfg(feature = "experimental-continuation")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_resumed(
        walker: Walker<P, LaneFrame, ReadOnlyCounts>,
        effect_policy: E,
        fail_policy: FailPolicy,
        retain_finished_paths: bool,
        route_validation: RouteValidation,
        policy_identity: Option<String>,
        lanes: Vec<StreamLaneState>,
    ) -> Self {
        Self {
            walker,
            effect_policy,
            fail_policy,
            retain_finished_paths,
            route_validation,
            policy_identity,
            lanes,
            leaf_scratch: scope::LeafPathScratch::default(),
            sharing_donor_cache_stats: DonorSharingCacheStats::default(),
            #[cfg(feature = "parallel")]
            leaf_pool: None,
        }
    }
}

/// Count admitted paired directories in `obs` that lack an actual paired (`Sides::BOTH`)
/// continuation in the sealed writer batch (independent of observation `default_descent`).
fn count_writer_stopped_paired<C>(
    obs: &ObservedLane<'_, C>,
    sealed: &policy::SealedLaneSelection<C>,
) -> u64 {
    let total_paired_dirs = (0..obs.len())
        .filter(|&i| obs.entry_summary(i).is_paired_directory())
        .count();
    if total_paired_dirs == 0 {
        return 0;
    }
    let continued_paired_dirs = sealed
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op.action,
                BoundAction::TraverseDir {
                    sides: Sides::BOTH,
                    ..
                } | BoundAction::KeepDir {
                    sides: Sides::BOTH,
                    ..
                }
            ) && obs.entry_summary(op.slot_idx).is_paired_directory()
        })
        .count();
    total_paired_dirs.saturating_sub(continued_paired_dirs) as u64
}

/// Fold pre-application paired comparison counts into `summary` for a `Sides::BOTH` directory.
fn fold_observed_group<C>(
    summary: &mut Summary,
    obs: &ObservedLane<'_, C>,
    receipt: Option<SelectionReceipt>,
    obs_track: &mut ObsTrack,
) {
    summary.examined_directories += 1;
    summary.excluded += obs.pruned_names() as u64;

    let mut changed = false;
    let mut different_entries = 0u64;
    for idx in 0..obs.len() {
        let entry = obs.entry(idx);
        match entry.comparison {
            Comparison::Equal => summary.equal += 1,
            Comparison::Different => {
                let s = entry.source_kind().observed().and_then(|a| a.present());
                let t = entry.target_kind().present();
                if s.is_none() && t.is_none() {
                    continue;
                }
                summary.different += 1;
                different_entries += 1;
                changed = true;
                if s.is_some_and(Kind::is_leaf) && t.is_some_and(Kind::is_leaf) {
                    summary.counts.files.changed += 1;
                } else {
                    if let Some(sk) = s {
                        if sk == Kind::Directory {
                            summary.counts.dirs.added += 1;
                        } else {
                            summary.counts.files.added += 1;
                        }
                    }
                    if let Some(tk) = t {
                        if tk == Kind::Directory {
                            summary.counts.dirs.removed += 1;
                        } else {
                            summary.counts.files.removed += 1;
                        }
                    }
                }
            }
            Comparison::NotAssessed => summary.not_assessed += 1,
            Comparison::Unsupported { .. } => summary.unsupported += 1,
            Comparison::Unresolved { .. } => summary.unresolved += 1,
        }
    }

    if let Some(r) = receipt {
        summary.planned += r.planned;
        summary.deviated += r.deviated;
        summary.retained += r.retained;
    } else {
        summary.planned += different_entries;
    }

    if obs_track.mark_group(changed) {
        summary.topmost_divergent.push(obs.relative().to_path_buf());
    }
}

/// Absolutize a caller-supplied root path lexically against `std::env::current_dir()`
/// without calling `fs::canonicalize`, preserving exact native OS bytes and all
/// no-follow symlink checks.
fn absolutize_root_lexical(path: PathBuf) -> Result<PathBuf, WalkerError> {
    if path.is_absolute() {
        return Ok(path);
    }
    if path.as_os_str().is_empty() {
        return Err(WalkerError::Observe(InspectError::Io {
            path,
            operation: "resolve root",
            source: io::Error::new(io::ErrorKind::InvalidInput, "empty root path"),
        }));
    }
    let cwd = std::env::current_dir().map_err(|source| {
        WalkerError::Observe(InspectError::Io {
            path: path.clone(),
            operation: "resolve root",
            source,
        })
    })?;
    Ok(cwd.join(path))
}

fn bind_dir_root(
    path: &Path,
    allow_missing: bool,
    follow_root_symlinks: bool,
) -> Result<(PathBuf, bool), WalkerError> {
    if follow_root_symlinks {
        bind_dir_root_following_symlinks(path, allow_missing)
    } else {
        bind_real_dir_root(path, allow_missing)
    }
}

/// Opt-in root binder when `SyncStreamConfig::follow_root_symlinks == true`:
/// resolves symlinks at the top-level root (or its existing ancestor for absent targets)
/// once at bind time, returning `(canonical_real_path, root_exists)`.
///
/// Still strictly refuses broken symlinks, symlinks to non-directories, non-directory
/// roots/ancestors, and missing roots when `allow_missing == false`.
fn bind_dir_root_following_symlinks(
    path: &Path,
    allow_missing: bool,
) -> Result<(PathBuf, bool), WalkerError> {
    let absolute = std::path::absolute(path).map_err(|source| {
        WalkerError::Observe(InspectError::Io {
            path: path.to_owned(),
            operation: "resolve root",
            source,
        })
    })?;

    match fs::symlink_metadata(&absolute) {
        Ok(meta) if meta.is_dir() || meta.is_symlink() => {
            let canonical = fs::canonicalize(&absolute).map_err(|source| {
                WalkerError::Observe(InspectError::Io {
                    path: absolute.clone(),
                    operation: "canonicalize root",
                    source,
                })
            })?;
            let resolved_meta = fs::symlink_metadata(&canonical).map_err(|source| {
                WalkerError::Observe(InspectError::Io {
                    path: canonical.clone(),
                    operation: "bind root",
                    source,
                })
            })?;
            if !resolved_meta.is_dir() {
                return Err(WalkerError::Observe(InspectError::NotDirectory {
                    path: canonical,
                }));
            }
            Ok((canonical, true))
        }
        Ok(_) => Err(WalkerError::Observe(InspectError::NotDirectory {
            path: absolute,
        })),
        Err(source) if allow_missing && source.kind() == io::ErrorKind::NotFound => {
            let mut existing = absolute.as_path();
            let mut suffix = Vec::new();
            loop {
                match fs::symlink_metadata(existing) {
                    Ok(meta) => {
                        if !meta.is_dir() && !meta.is_symlink() {
                            return Err(WalkerError::Observe(InspectError::NotDirectory {
                                path: existing.to_owned(),
                            }));
                        }
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        let name = existing.file_name().ok_or_else(|| {
                            WalkerError::Policy(PolicyError::new("root has no existing ancestor"))
                        })?;
                        suffix.push(name.to_os_string());
                        existing = existing.parent().ok_or_else(|| {
                            WalkerError::Policy(PolicyError::new("root has no existing ancestor"))
                        })?;
                    }
                    Err(err) => {
                        return Err(WalkerError::Observe(InspectError::Io {
                            path: existing.to_owned(),
                            operation: "bind root",
                            source: err,
                        }));
                    }
                }
            }

            let mut canonical = fs::canonicalize(existing).map_err(|err| {
                WalkerError::Observe(InspectError::Io {
                    path: existing.to_owned(),
                    operation: "canonicalize root",
                    source: err,
                })
            })?;
            let resolved_meta = fs::symlink_metadata(&canonical).map_err(|err| {
                WalkerError::Observe(InspectError::Io {
                    path: canonical.clone(),
                    operation: "bind root",
                    source: err,
                })
            })?;
            if !resolved_meta.is_dir() {
                return Err(WalkerError::Observe(InspectError::NotDirectory {
                    path: canonical,
                }));
            }
            for name in suffix.into_iter().rev() {
                canonical.push(name);
            }
            match fs::symlink_metadata(&canonical) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((canonical, false)),
                Ok(meta) if meta.is_dir() => Ok((canonical, true)),
                Ok(_) => Err(WalkerError::Observe(InspectError::NotDirectory {
                    path: canonical,
                })),
                Err(err) => Err(WalkerError::Observe(InspectError::Io {
                    path: canonical,
                    operation: "bind root",
                    source: err,
                })),
            }
        }
        Err(source) => Err(WalkerError::Observe(InspectError::Io {
            path: absolute,
            operation: "bind root",
            source,
        })),
    }
}

/// Validate a directory root and every existing ancestor component using `symlink_metadata`,
/// rejecting symlinks and non-directory leaves before canonicalizing the deepest existing
/// ancestor. Returns `(canonical_path, root_exists)`.
fn bind_real_dir_root(path: &Path, allow_missing: bool) -> Result<(PathBuf, bool), WalkerError> {
    let absolute = std::path::absolute(path).map_err(|source| {
        WalkerError::Observe(InspectError::Io {
            path: path.to_owned(),
            operation: "resolve root",
            source,
        })
    })?;
    let mut bound = PathBuf::new();
    let mut root_exists = true;
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                bound.pop();
            }
            Component::CurDir => {}
            component => bound.push(component),
        }
        match fs::symlink_metadata(&bound) {
            Ok(meta) if meta.is_dir() => {
                root_exists = true;
            }
            Ok(_) => {
                return Err(WalkerError::Observe(InspectError::NotDirectory {
                    path: bound,
                }));
            }
            Err(source) if allow_missing && source.kind() == io::ErrorKind::NotFound => {
                root_exists = false;
            }
            Err(source) => {
                return Err(WalkerError::Observe(InspectError::Io {
                    path: bound,
                    operation: "bind root",
                    source,
                }));
            }
        }
    }

    let mut existing = bound.as_path();
    let mut suffix = Vec::new();
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let name = existing.file_name().ok_or_else(|| {
                    WalkerError::Policy(PolicyError::new("root has no existing ancestor"))
                })?;
                suffix.push(name.to_os_string());
                existing = existing.parent().ok_or_else(|| {
                    WalkerError::Policy(PolicyError::new("root has no existing ancestor"))
                })?;
            }
            Err(source) => {
                return Err(WalkerError::Observe(InspectError::Io {
                    path: existing.to_owned(),
                    operation: "bind root",
                    source,
                }));
            }
        }
    }

    let mut canonical = fs::canonicalize(existing).map_err(|source| {
        WalkerError::Observe(InspectError::Io {
            path: existing.to_owned(),
            operation: "canonicalize root",
            source,
        })
    })?;
    for name in suffix.into_iter().rev() {
        canonical.push(name);
    }
    Ok((canonical, root_exists))
}

/// Best-effort canonical resolution for read-only lanes (used solely for writer-overlap checks).
fn resolve_root_best_effort(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    let mut existing = absolute.as_path();
    let mut suffix = Vec::new();
    loop {
        match fs::metadata(existing) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                suffix.push(existing.file_name()?.to_os_string());
                existing = existing.parent()?;
            }
            Err(_) => return Some(absolute),
        }
    }
    let mut canonical = fs::canonicalize(existing).ok()?;
    for name in suffix.into_iter().rev() {
        canonical.push(name);
    }
    Some(canonical)
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
