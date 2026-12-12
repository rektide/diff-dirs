//! Slice 1 Streaming Sync/Effect Adapter built strictly on top of `observe-walk`.
//!
//! Demonstrates:
//! - Optional `EffectPolicy` lowering live `EnrichableLane`s and enriching execution demands
//!   (`literal_link`, `attributes`) on the same live `AcquisitionCell`s.
//! - Streaming `DirectoryScope` (visible, lazy `CreateIfNeeded`, and private stage) owned in
//!   walker frames with explicit `Step::Finish` vs. `Step::Cleanup` separation.

pub mod policy;
pub mod scope;

pub use policy::{EffectError, EffectPolicy, EntryEffect, MirrorEffectPolicy, PreparedEntry, PreparedGroup};
pub use scope::{DirectoryScope, LaneFrame, LazyAncestor, PrivateStage, WriterFaults, open_child_frame};
