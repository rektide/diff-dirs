//! Slice 1 Core Observation & Neutral Pull-Step Walker.
//!
//! Compile-time isolation guarantee: this crate depends ONLY on `std` and contains
//! zero sync, `Action`, `InstallAuthority`, `DirectoryScope`, or filesystem mutation types.

pub mod cell;
pub mod fs;
pub mod policy;
pub mod walker;

pub use cell::{
    AcquisitionCell, Available, Comparison, ComparisonRecipe, Demand, EntryView, SideDemands, SidePresence,
    SideView, SourceObservation,
};
pub use fs::{DirEntryItem, EarlyHints, ExtentSharing, FileMeta, FsBackend, FsCounters, FsError, InstrumentedFs, Kind, Side, StatKey};
pub use policy::{
    Assessment, ChildDescent, DeclaredEntry, DirectoryInput, NameAdmission, ObservationPolicy, ObserveAll,
    PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput, Sides,
};
pub use walker::{
    ChildChoice, CleanupFrame, CommitPlan, Coverage, DirFinish, EnrichableLane, GroupVisit, LaneCommit,
    LaneError, LaneOutcome, LaneSpec, ObservedLane, RouteNode, Step, Walker, WalkerError, WalkerMetrics,
};
