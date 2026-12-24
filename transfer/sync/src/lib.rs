//! Explicit filesystem synchronization under caller-owned stable trees, driven
//! solely by the unified [`Walker`](diff_dirs_tree_compare::Walker) and streaming
//! [`SyncStream`] engine.

mod binding;
mod facade;
mod kernel;
mod listed;
mod model;
mod native_wire;
mod paths;
mod platform;
mod seed;
pub mod stream;

pub use binding::{EffectBinding, Postcheck, Postcheck as InstallPostcheck};
pub use diff_dirs_tree_inspect::{
    DonorSharingCache, DonorSharingCacheStats, InodeRelation, PairProbeError, PairSharing,
    SharingUnknownReason, SharingVerdict, XattrNamespace, XattrObservation, XattrSet,
    classify_inode_relation_metadata, inode_privacy_backend_available,
    pair_sharing_backend_available, probe_pair_inode_relation_fresh, probe_pair_sharing_fresh,
    probe_pair_sharing_verify_repaired,
};
pub use facade::{clear, clear_with_policy, mirror, mirror_checked, update};
#[cfg(feature = "phase-diagnostics")]
pub use facade::{mirror_checked_diagnosed, mirror_diagnosed};
#[cfg(feature = "parallel")]
pub use facade::{mirror_checked_in_pool, mirror_in_pool};
#[cfg(all(feature = "parallel", feature = "phase-diagnostics"))]
pub use facade::{mirror_checked_in_pool_diagnosed, mirror_in_pool_diagnosed};
pub use listed::{
    DesiredLeaf, LeafExpectation, LeafKind, ListedCandidate, ListedEntryCandidate, ListedError,
    ListedFacts, ListedGuard, ListedIntent, ListedMode, ListedObserved, ListedOutcome,
    ListedRelation, ListedReport, ListedRouteCandidate, ListedSideFacts, ListedTarget,
    ManifestCoverage, ManifestId, NoListedGuard, OwnedLeafSet, PreparedLeafList,
    RetainedAttributes, TargetId, reconcile_listed,
};
pub use model::{
    CopyPolicy, EffectFailureCause, Failure, Issue, IssueReceipt, LaneFailureReceipt, Policy,
    Progress, Report, project_lane_failure, project_lane_failure_receipt,
};
pub use seed::seed_leaves;
#[cfg(feature = "parallel")]
pub use stream::ParallelLeafWorkers;
#[cfg(feature = "experimental-continuation")]
pub use stream::{
    CheckpointError, PartsV7, PauseStatus, QuiescentSync, checkpoint::PARTS_V7_VERSION,
};
pub use stream::{
    ChildOpenIntent, CleanupEvent, CreateMode, DesiredXattrs, EffectError, EffectErrorKind,
    EffectPolicy, EqualFileSharingDecision, ExpandStageState, FailPolicy, FailureDisposition,
    FailureSide, LaneFrame, LaneMode, LanePreview, LazyAncestor, MirrorEffectPolicy, PlannedAction,
    PlannedDescent, PrivateStageLayout, PrivateStageState, PublicationPolicy, ReadOnlyCounts,
    ReplaceMode, ScopeAccounting, ScopeKind, ScopeOptions, SelectionBuilder, SharingAccounting,
    SharingPolicy, SharingRenewalTrigger, SharingSlotAction, SharingUnknownBreakdown,
    SharingUnknownCount, SharingValidation, StreamFaults, StreamLaneReport, StreamLaneSpec,
    StreamScope, StreamSyncReport, SyncStream, SyncStreamConfig, UnknownSharingAction,
    WriteOperation, XattrSyncPolicy, evaluate_inode_privacy, evaluate_pair_sharing,
    validate_sharing_policy,
};

#[cfg(feature = "phase-diagnostics")]
pub use diff_dirs_tree_inspect::{PhaseRecorderConfig, PhaseRunRecorder};
