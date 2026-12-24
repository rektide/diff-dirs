//! Deterministic paired-directory comparison, unified pull traversal, and prefix summaries.
//!
//! Neutral observation primitives come from [`diff_dirs_tree_inspect`]. This crate
//! owns the single [`Walker`] recursion engine, bounded read-only prefetch,
//! summaries, and pruning, never filesystem mutation.

mod audit;
mod model;
mod walk;
mod walker;

/// Effective build feature; also reflects Cargo feature unification.
#[doc(hidden)]
pub const PROFILE_ZONES: bool = cfg!(feature = "profile-zones");

#[cfg(feature = "parallel")]
mod parallel;
#[cfg(feature = "parallel")]
mod walker_prefetch;

// Re-export the same inspection type identities for convenient composition.
pub use audit::{Audit, AuditFailure, audit, audit_scoped};
pub use diff_dirs_tree_inspect::*;
pub use model::{ScanState, Summary, WalkOptions};
#[cfg(feature = "parallel")]
pub use parallel::{
    ParallelLimits, PoolWalk, walk_in_pool, walk_in_pool_checked, walk_in_pool_scoped,
};
pub use walk::{
    Walk, walk, walk_checked, walk_scoped, walk_with_options, walk_with_options_checked,
    walk_with_options_scoped,
};
#[cfg(feature = "experimental-continuation")]
pub use walker::{SnapshotFrame, SnapshotLane, SnapshotPendingChild};
pub use walker::{
    ChildChoice, CleanupFrame, CommitPlan, Coverage, DirFinish, GroupVisit, LaneCommit, LaneError,
    LaneOutcome, LaneSpec, PrefetchMetrics, Step, Walker, WalkerConfig, WalkerError, WalkerMetrics,
};

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod walker_tests;
