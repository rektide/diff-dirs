//! Neutral, sync-free directory observation, active-ancestry routes, and comparison recipes.
//!
//! No recursive traversal or filesystem mutation occurs here. Physical acquisition
//! belongs to observation; this crate decides demands and comparison policy.

/// Effective build feature; also reflects Cargo feature unification.
#[doc(hidden)]
pub const PROFILE_ZONES: bool = cfg!(feature = "profile-zones");

mod acquire;
mod check;
mod comparison;
mod epoch;
mod error;
mod model;
pub mod observation;
#[cfg(feature = "phase-diagnostics")]
pub(crate) mod phase;
mod recipe;
mod recipe_acquire;
mod scope;
pub mod selection;
mod sharing;
mod source;

pub use acquire::{Demand, EntryFacts, SideDemands, SideFacts, xattrs_equal};
pub use check::{Check, CheckError, CheckRef, Entry, NoCheck, Purpose, Side};
pub use comparison::{
    Comparator, Comparison, ComparisonInput, SemanticId, SizeAndLink, StatChecks, StatComparator,
    StatKey,
};
#[cfg(feature = "phase-diagnostics")]
pub use diff_dirs_measure_phases::{
    Class as PhaseClass, Denominators as PhaseDenominators, Domain as PhaseDomain,
    MergeError as PhaseMergeError, Outcome as PhaseOutcome, PhaseContext, PhaseSnapshot,
    RecorderConfig as PhaseRecorderConfig, RunRecorder as PhaseRunRecorder, Status as PhaseStatus,
    Validity as PhaseValidity, WORK_COUNTERS as PHASE_WORK_COUNTERS,
    WorkCounter as PhaseWorkCounter,
};
pub use diff_dirs_tree_observe::{
    EarlyFacts, FactOrigin, FileKind, ObservationBackend, ObservationConfig, ObservationResources,
    ResourceError, XattrNamespace, XattrObservation, XattrSet, read_xattrs_nofollow,
};
pub use epoch::{AdmittedRoute, RouteValidation, RouteValidator};
pub use error::Error;
pub use model::{AddedRemoved, ChangedAddedRemoved, DirDiff, EntryCounts, Execution};
pub use observation::{
    Assessment, Available, ChildDescent, CorrespondenceMembers, CorrespondenceRow,
    CorrespondenceScratch, Correspondences, DeclaredDirectory, DeclaredEntry, DeclaredRole,
    DirectoryInput, DirectoryManifest, DirectoryManifestError, EarlyHints, EarlySidePresence,
    EnrichableLane, EntrySummary, EntryView, FocusedEntry, GroupLaneFailure, GroupLaneRequest,
    GroupObservation, LaneCountersSnapshot, NameAdmission, ObservationCounters,
    ObservationCountersSnapshot, ObservationPolicy, ObserveAll, ObservedGroup, ObservedLane,
    ObservedRecipe, PolicyError, RebasedLane, RootAdmission, RootBinding, ShapeDecision,
    ShapeInput, SidePresence, SideView, Sides, SourceObservation, observe_group,
    observe_peer_group,
};
#[cfg(feature = "phase-diagnostics")]
pub use observation::{observe_group_with_phases, observe_peer_group_with_phases};
pub use recipe::{
    ComparisonRecipe, ContentCheck, FileComparisonFacts, FullDigest, LayoutBinding, LayoutCheck,
    LayoutDomain, ObjectStamp, Observed, PairComparisonFacts, RecipeComparator, RecipeTerminal,
    SampleBytes, SampleDigest,
};
pub use scope::{NoScope, Scope, ScopeRef, Visit, scope_includes};
pub use selection::{
    DesiredInput, Kind, LeafExpectation, LeafId, LeafKind, ManifestId, NativePlatform, NodeId,
    Shape,
};
pub use sharing::{
    InodeRelation, PairProbeError, PairSharing, SharingUnknownReason, SharingVerdict,
    classify_inode_relation, classify_inode_relation_metadata, compare_bound_extent_runs,
    compare_extent_runs, inode_privacy_backend_available, pair_sharing_backend_available,
    probe_pair_inode_relation_fresh, probe_pair_sharing_fresh,
    probe_pair_sharing_fresh_with_resources,
};
#[doc(hidden)]
pub use sharing::{DonorSharingCache, DonorSharingCacheStats, probe_pair_sharing_verify_repaired};
pub use source::{
    SourceCacheLimits, SourceDiagnostics, SourceSession, SourceWork, SourceWorkDiagnostics,
};

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod observation_tests;

#[cfg(all(test, feature = "file-comparison"))]
mod recipe_observation_tests;
