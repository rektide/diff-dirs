//! Deterministic comparison of two existing directory trees, metadata-based by default.
//!
//! `original` is the source of truth: added entries need copying to `target`,
//! removed entries exist only in `target`. Default walkers never open contents:
//! files compare by size and exact modification time; symlinks by native target
//! spelling. Applications can explicitly select [`ComparisonRecipe`] through
//! [`ObservationPolicy`] and the unified [`Walker`]. Its optional `file-comparison`
//! backend adds content/layout checks without changing default walkers or the CLI.
//!
//! ```no_run
//! # fn main() -> Result<(), diff_dirs_tree_api::Error> {
//! let mut walk = diff_dirs_tree_api::walk("original", "target")?;
//! while let Some(diff) = walk.next() {
//!     let diff = diff?;
//!     println!("{:?}: {:?}", diff.dir, diff.files);
//!     // Immediate children have already been examined; apply policy here.
//!     // walk.prune_here(); // optionally skip this record's paired subdirs
//! }
//! let summary = walk.into_summary();
//! assert!(summary.is_complete());
//! # Ok(())
//! # }
//! ```
//!
//! The walker is not a snapshot or a security boundary. Callers own quiescence,
//! confinement, mutation, and absent/non-directory root dispatch. Symlink leaves
//! are never followed; symlink roots are rejected.

#[cfg(feature = "parallel")]
pub use diff_dirs_tree_compare::{
    ParallelLimits, PoolWalk, walk_in_pool, walk_in_pool_checked, walk_in_pool_scoped,
};
#[cfg(feature = "phase-diagnostics")]
pub use diff_dirs_tree_inspect::{
    PHASE_WORK_COUNTERS, PhaseClass, PhaseContext, PhaseDenominators, PhaseDomain, PhaseMergeError,
    PhaseOutcome, PhaseRecorderConfig, PhaseRunRecorder, PhaseSnapshot, PhaseStatus, PhaseValidity,
    PhaseWorkCounter,
};

pub use diff_dirs_tree_compare::{
    Audit, AuditFailure, ScanState, Summary, WalkOptions, audit, audit_scoped,
};
pub use diff_dirs_tree_compare::{
    ChildChoice, CleanupFrame, CommitPlan, Coverage, DirFinish, GroupVisit, LaneCommit, LaneError,
    LaneOutcome, LaneSpec, PrefetchMetrics, SnapshotFrame, SnapshotLane, SnapshotPendingChild,
    Step, Walk, Walker, WalkerConfig, WalkerError, WalkerMetrics, walk, walk_checked, walk_scoped,
    walk_with_options, walk_with_options_checked, walk_with_options_scoped,
};
pub use diff_dirs_tree_inspect::observation;
pub use diff_dirs_tree_inspect::{
    AddedRemoved, AdmittedRoute, Assessment, Available, ChangedAddedRemoved, Check, CheckError,
    CheckRef, ChildDescent, Comparator, Comparison, ComparisonInput, ComparisonRecipe,
    ContentCheck, CorrespondenceMembers, CorrespondenceRow, CorrespondenceScratch, Correspondences,
    DeclaredDirectory, DeclaredEntry, DeclaredRole, Demand, DesiredInput, DirDiff, DirectoryInput,
    DirectoryManifest, DirectoryManifestError, EarlyFacts, EarlyHints, EarlySidePresence,
    EnrichableLane, Entry, EntryCounts, EntryFacts, EntrySummary, EntryView, Error, Execution,
    FactOrigin, FileComparisonFacts, FileKind, FocusedEntry, FullDigest, GroupLaneFailure,
    GroupLaneRequest, GroupObservation, InodeRelation, Kind, LaneCountersSnapshot, LayoutBinding,
    LayoutCheck, LayoutDomain, LeafExpectation, LeafId, LeafKind, ManifestId, NameAdmission,
    NativePlatform, NoCheck, NoScope, NodeId, ObjectStamp, ObservationBackend, ObservationConfig,
    ObservationCounters, ObservationCountersSnapshot, ObservationPolicy, ObservationResources,
    ObserveAll, Observed, ObservedGroup, ObservedLane, PairComparisonFacts, PairProbeError,
    PairSharing,
    PolicyError, Purpose, RebasedLane, RecipeComparator, RecipeTerminal, ResourceError,
    RootAdmission, RootBinding, RouteValidation, RouteValidator, SampleBytes, SampleDigest, Scope,
    ScopeRef, SemanticId, Shape, ShapeDecision, ShapeInput, SharingUnknownReason, SharingVerdict,
    Side, SideDemands, SideFacts, SidePresence, SideView, Sides, SizeAndLink, SourceCacheLimits,
    SourceDiagnostics, SourceObservation, SourceSession, SourceWork, SourceWorkDiagnostics,
    StatChecks, StatComparator, StatKey, Visit, XattrNamespace, XattrObservation, XattrSet,
    classify_inode_relation, compare_bound_extent_runs, compare_extent_runs,
    inode_privacy_backend_available, observe_group, pair_sharing_backend_available,
    probe_pair_sharing_fresh, read_xattrs_nofollow, scope_includes, xattrs_equal,
};
