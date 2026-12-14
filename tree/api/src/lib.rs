//! Deterministic comparison of two existing directory trees, metadata-based by default.
//!
//! `original` is the source of truth: added entries need copying to `target`,
//! removed entries exist only in `target`. Default walkers never open contents:
//! files compare by size and exact modification time; symlinks by native target
//! spelling. Applications can explicitly select [`ComparisonRecipe`] through the
//! contextual APIs. Its optional `file-comparison` backend adds content/layout
//! checks without changing default walkers or the CLI.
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

#[cfg(feature = "parallel-diagnostics")]
pub use diff_dirs_tree_compare::ParallelDiagnostics;
#[cfg(feature = "parallel")]
pub use diff_dirs_tree_compare::{
    ParallelLimits, ParallelPlanWalk, ParallelPolicyWalk, ParallelWalk, walk_in_pool, walk_in_pool_checked, walk_in_pool_policy, walk_in_pool_scoped,
    walk_in_pool_visitor,
};
#[cfg(feature = "phase-diagnostics")]
pub use diff_dirs_tree_inspect::PhaseContext;
#[cfg(feature = "phase-diagnostics")]
pub use diff_dirs_tree_inspect::{PHASE_WORK_COUNTERS, PhaseWorkCounter};
#[cfg(feature = "phase-diagnostics")]
pub use diff_dirs_tree_inspect::{
    PhaseClass, PhaseDenominators, PhaseDomain, PhaseMergeError, PhaseOutcome, PhaseRecorderConfig, PhaseRunRecorder, PhaseSnapshot, PhaseStatus, PhaseValidity,
};

pub use diff_dirs_tree_compare::coordinated;
#[doc(hidden)]
#[cfg(feature = "parallel-bench")]
pub use diff_dirs_tree_compare::walk_per_frame;
pub use diff_dirs_tree_compare::{Audit, AuditFailure, ScanState, Summary, WalkOptions, audit, audit_scoped, audit_with_visitor};
pub use diff_dirs_tree_compare::{
    ChildChoice, CleanupFrame, CommitPlan, Coverage, DirFinish, GroupVisit, LaneCommit, LaneError, LaneOutcome, LaneSpec, PlanWalk, PolicyWalk,
    PrefetchMetrics, Step, Walk, Walker, WalkerConfig, WalkerError, WalkerMetrics, walk, walk_checked, walk_scoped, walk_with_options,
    walk_with_options_checked, walk_with_options_scoped, walk_with_options_visitor, walk_with_policy, walk_with_source, walk_with_visitor,
};
pub use diff_dirs_tree_inspect::observation;
pub use diff_dirs_tree_inspect::{
    AdmittedRoute, ChildDescent, DeclaredDirectory, DeclaredEntry, DirectoryInput, EarlyHints, EarlySidePresence, EnrichableLane, EntrySummary, EntryView,
    GroupLaneFailure, GroupLaneRequest, GroupObservation, LaneCountersSnapshot, NameAdmission, ObservationCounters, ObservationCountersSnapshot,
    ObservationPolicy, ObserveAll, ObservedGroup, ObservedLane, PolicyError, RootAdmission, RootBinding, RouteValidation, RouteValidator, ShapeDecision,
    ShapeInput, SidePresence, SideView, Sides, observe_group,
};
pub use diff_dirs_tree_inspect::{
    Action, AddedRemoved, Admission, ChangedAddedRemoved, Check, CheckError, CheckRef, CheckedScope, Container, DirDiff, DirectoryPlan, EarlyFacts, Entry,
    EntryCounts, Error, Execution, FactOrigin, Facts, FileKind, Name, Names, NoCheck, NoScope, NoVisitor, Operation, Operations, Presence, Purpose, Scope,
    ScopeRef, Side, Visit, Visitor, VisitorRef, inspect_directory, inspect_root, inspect_single_root, scope_includes,
};
pub use diff_dirs_tree_inspect::{
    ApplicationNeed, Assessment, Available, BatchInfo, Choices, Comparator, Comparison, ComparisonInput, ComparisonRecipe, ContentCheck, ContextSite,
    Coordinate, Demand, DesiredInput, DestinationGrant, DirectoryAdmission, DirectoryCoverage, DirectoryRequest, DirectorySelection, EntryFacts, EntryParts,
    EntrySelection, EntrySelectionRef, ExecutionDemand, FileComparisonFacts, FullDigest, FullVisitor, InspectionEpoch, InstallAuthority, InstallIntent,
    Interior, InteriorInput, InteriorRole, Kind, LayoutBinding, LayoutCheck, LayoutDomain, LeafExpectation, LeafId, LeafKind, ManifestId, Mirror,
    NativePlatform, NoExecutionDemand, NodeId, ObjectStamp, ObservationBackend, ObservationConfig, ObservationProfile, ObservationResources, Observed,
    PairComparisonFacts, Policy, PreparedDirectory, PreparedEntries, PreparedIter, PreparedOperation, PreparedOperations, RecipeComparator, RecipeTerminal,
    RemovalAuthority, ResourceError, SampleBytes, SampleDigest, SelectionChoice, SelectionDomain, SelectionError, SelectionParts, SemanticId, Shape,
    ShapeChoice, ShapeChoices, SideDemands, SideFacts, SizeAndLink, SlotId, SourceCacheLimits, SourceObservation, SourceSession, StatChecks, StatComparator,
    StatKey, TargetInspection, inspect_group,
};
