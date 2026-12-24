//! Unified lending pull traversal engine (`Walker::next_step()`).
//!
//! Replaces separate single-target, multi-target, audit, and manifest schedulers
//! with one neutral, observation-driven DFS state machine:
//! - Explicit per-lane `bind_roots` before any directory listing.
//! - Active-ancestry `AdmittedRoute` stack bounded strictly to `O(depth)` live routes.
//! - 3-variant `Step::{Group, Finish, Cleanup}` with uncommitted `GroupVisit` drop
//!   semantics and mandatory postorder `Cleanup` (including pre-opened pending siblings).
//! - Unified support for `DirectoryInput::{Physical, DeclaredExact, TargetCensus, Manifest}`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_inspect::observation::{
    CorrespondenceScratch, Correspondences, DirectoryInput, EnrichableLane, GroupLaneFailure,
    GroupLaneRequest, ObservationCounters, ObservationCountersSnapshot, ObservationPolicy,
    ObservedGroup, ObservedLane, PolicyError, RootAdmission, RootBinding, Sides, SourceObservation,
};
#[cfg(not(feature = "phase-diagnostics"))]
use diff_dirs_tree_inspect::observation::{observe_group, observe_peer_group};
#[cfg(feature = "phase-diagnostics")]
use diff_dirs_tree_inspect::observation::{
    observe_group_with_phases, observe_peer_group_with_phases,
};
use diff_dirs_tree_inspect::{
    AdmittedRoute, Error, Execution, Kind, ObservationResources, RouteValidation, RouteValidator,
};

/// Configuration for [`Walker::bind_roots_with_config`].
#[derive(Clone)]
#[non_exhaustive]
pub struct WalkerConfig {
    pub execution: Execution,
    pub route_validation: RouteValidation,
    pub input: DirectoryInput,
    pub resources: Option<Arc<ObservationResources>>,
    /// Optional explicit phase-diagnostics context for attribution of physical observation work.
    #[cfg(feature = "phase-diagnostics")]
    pub(crate) phases: Option<diff_dirs_tree_inspect::PhaseContext>,
    /// Optional bounded `J`/`K` + demand-reserve read-only directory prefetch (`Frontier` model).
    #[cfg(feature = "parallel")]
    pub(crate) prefetch: Option<crate::ParallelLimits>,
    /// Optional caller-owned Rayon thread pool used by `prefetch` (defaults to current Rayon pool).
    #[cfg(feature = "parallel")]
    pub(crate) prefetch_pool: Option<Arc<rayon::ThreadPool>>,
    /// When `true`, target-side prefetch is strictly sealed (required whenever any lane may mutate
    /// the target tree).
    #[cfg(feature = "parallel")]
    pub(crate) seal_target_prefetch: bool,
}

impl std::fmt::Debug for WalkerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("WalkerConfig");
        s.field("execution", &self.execution)
            .field("route_validation", &self.route_validation)
            .field("input", &self.input)
            .field("resources", &self.resources);
        #[cfg(feature = "phase-diagnostics")]
        s.field("phases", &self.phases.is_some());
        #[cfg(feature = "parallel")]
        s.field("prefetch", &self.prefetch)
            .field("prefetch_pool", &self.prefetch_pool.is_some())
            .field("seal_target_prefetch", &self.seal_target_prefetch);
        s.finish()
    }
}

impl Default for WalkerConfig {
    fn default() -> Self {
        Self {
            execution: Execution::Sequential,
            route_validation: RouteValidation::ScopeStable,
            input: DirectoryInput::Physical,
            resources: None,
            #[cfg(feature = "phase-diagnostics")]
            phases: None,
            #[cfg(feature = "parallel")]
            prefetch: None,
            #[cfg(feature = "parallel")]
            prefetch_pool: None,
            #[cfg(feature = "parallel")]
            seal_target_prefetch: false,
        }
    }
}

impl WalkerConfig {
    /// Set execution mode (`Sequential` or `Parallel`).
    pub fn with_execution(mut self, execution: Execution) -> Self {
        self.execution = execution;
        self
    }

    /// Set route-validation strategy for active ancestry routes.
    pub fn with_route_validation(mut self, route_validation: RouteValidation) -> Self {
        self.route_validation = route_validation;
        self
    }

    /// Set directory input source (`Physical`, `DeclaredExact`, `TargetCensus`, or `Manifest`).
    pub fn with_input(mut self, input: DirectoryInput) -> Self {
        self.input = input;
        self
    }

    /// Attach caller-owned [`ObservationResources`] (buffer pool and layout binding cache).
    pub fn with_resources(mut self, resources: Arc<ObservationResources>) -> Self {
        self.resources = Some(resources);
        self
    }

    /// Attach an explicit phase-diagnostics context for attribution of physical observation work.
    #[cfg(feature = "phase-diagnostics")]
    pub fn with_phases(mut self, phases: diff_dirs_tree_inspect::PhaseContext) -> Self {
        self.phases = Some(phases);
        self
    }

    /// Return the configured phase-diagnostics context, if any.
    #[cfg(feature = "phase-diagnostics")]
    pub fn phases(&self) -> Option<&diff_dirs_tree_inspect::PhaseContext> {
        self.phases.as_ref()
    }
}

#[cfg(feature = "parallel")]
impl WalkerConfig {
    /// Enable bounded `J`/`K` + demand-reserve read-only directory prefetch on `Walker`.
    pub fn with_prefetch(mut self, limits: crate::ParallelLimits) -> Self {
        self.prefetch = Some(limits);
        self
    }

    /// Enable bounded `J`/`K` + demand-reserve read-only directory prefetch using a caller-owned
    /// Rayon thread pool.
    pub fn with_prefetch_in_pool(
        mut self,
        limits: crate::ParallelLimits,
        pool: Arc<rayon::ThreadPool>,
    ) -> Self {
        self.prefetch = Some(limits);
        self.prefetch_pool = Some(pool);
        self
    }

    /// Strictly seal target-side prefetch against pending target mutations.
    pub fn with_target_prefetch_sealed(mut self, sealed: bool) -> Self {
        self.seal_target_prefetch = sealed;
        self
    }

    /// Return the configured read-only directory prefetch limits, if enabled.
    pub fn prefetch(&self) -> Option<crate::ParallelLimits> {
        self.prefetch
    }

    /// Return the caller-owned Rayon thread pool configured for prefetch, if any.
    pub fn prefetch_pool(&self) -> Option<&Arc<rayon::ThreadPool>> {
        self.prefetch_pool.as_ref()
    }

    /// Returns `true` when target-side prefetch is sealed against pending target mutations.
    pub fn is_target_prefetch_sealed(&self) -> bool {
        self.seal_target_prefetch
    }
}

/// Bounded `J`/`K` + demand-reserve prefetch instrumentation on [`WalkerMetrics`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrefetchMetrics {
    pub jobs_admitted: u64,
    pub jobs_completed: u64,
    pub cache_hits: u64,
    pub demand_reserve_uses: u64,
    pub divergence_seals: u64,
    pub peak_outstanding: usize,
    pub peak_speculative: usize,
    pub peak_buffered: usize,
}

/// Live instrumentation and exact physical I/O counters for [`Walker`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WalkerMetrics {
    pub active_live_batches: usize,
    pub peak_live_batches: usize,
    pub queued_prepared_batches: usize,
    pub peak_queued_prepared_batches: usize,
    pub active_route_nodes: usize,
    pub peak_route_nodes: usize,
    pub route_checks: u64,
    pub groups_presented: usize,
    pub groups_committed: usize,
    pub uncommitted_drops: usize,
    pub finishes_emitted: usize,
    pub cleanups_emitted: usize,
    pub observation: ObservationCountersSnapshot,
    pub prefetch: PrefetchMetrics,
}

/// Coverage status reported at postorder [`Step::Finish`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Complete,
    Partial { pruned_children: usize },
}

/// Error belonging to one specific lane.
#[derive(Clone, Debug)]
pub struct LaneError {
    pub stage: &'static str,
    pub relative: PathBuf,
    pub message: String,
    pub source: Option<Arc<Error>>,
}

impl PartialEq for LaneError {
    fn eq(&self, other: &Self) -> bool {
        self.stage == other.stage
            && self.relative == other.relative
            && self.message == other.message
    }
}

impl Eq for LaneError {}

impl LaneError {
    pub fn new(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: message.into(),
            source: None,
        }
    }

    pub fn from_inspect(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        error: Arc<Error>,
    ) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: error.to_string(),
            source: Some(error),
        }
    }

    fn from_group_failure(fail: GroupLaneFailure) -> Self {
        Self::from_inspect(fail.stage, fail.relative, fail.error)
    }

    /// Returns `true` when this error represents an explicit traversal or lane abort
    /// (e.g. from [`Walker::abort_all`] or [`Walker::abort_lane`]).
    pub fn is_abort(&self) -> bool {
        matches!(self.stage, "abort_all" | "abort_lane")
    }
}

impl std::fmt::Display for LaneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {:?}: {}", self.stage, self.relative, self.message)
    }
}

impl std::error::Error for LaneError {}

/// Final per-lane outcome tracked by [`Walker`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaneOutcome {
    Active,
    PrunedAtRoot,
    Completed,
    Failed {
        primary: LaneError,
        secondary_cleanup: Vec<LaneError>,
        visible_completed: usize,
    },
}

/// Top-level setup error returned by [`Walker::bind_roots`].
#[derive(Debug)]
pub enum WalkerError {
    Policy(PolicyError),
    Observe(Error),
    InvalidLane(usize),
}

impl std::fmt::Display for WalkerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Policy(e) => write!(f, "policy error: {e}"),
            Self::Observe(e) => e.fmt(f),
            Self::InvalidLane(i) => write!(f, "invalid lane index: {i}"),
        }
    }
}

impl std::error::Error for WalkerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Policy(e) => Some(e),
            Self::Observe(e) => Some(e),
            Self::InvalidLane(_) => None,
        }
    }
}

impl From<PolicyError> for WalkerError {
    fn from(e: PolicyError) -> Self {
        Self::Policy(e)
    }
}

impl From<Error> for WalkerError {
    fn from(e: Error) -> Self {
        Self::Observe(e)
    }
}

/// Per-lane specification passed to [`Walker::bind_roots`].
pub struct LaneSpec<S = (), A = ()> {
    pub target_root: PathBuf,
    pub root_state: S,
    pub root_acc: A,
}

impl LaneSpec<(), ()> {
    pub fn new(target_root: impl Into<PathBuf>) -> Self {
        Self {
            target_root: target_root.into(),
            root_state: (),
            root_acc: (),
        }
    }
}

impl<S, A> LaneSpec<S, A> {
    pub fn with_state(target_root: impl Into<PathBuf>, root_state: S, root_acc: A) -> Self {
        Self {
            target_root: target_root.into(),
            root_state,
            root_acc,
        }
    }
}

/// Consumer's explicit descent choice for one child directory in a lane.
pub struct ChildChoice<C, S = (), A = ()> {
    pub name: OsString,
    pub sides: Sides,
    pub context: C,
    pub state: S,
    pub acc: A,
}

/// What a consumer returns for one lane when committing a [`GroupVisit`].
pub struct LaneCommit<C, S = (), A = ()> {
    pub lane: usize,
    pub child_descents: Vec<ChildChoice<C, S, A>>,
    pub extra_pruned_children: usize,
}

/// Commit plan passed to [`GroupVisit::commit`].
pub struct CommitPlan<C, S = (), A = ()> {
    pub lanes: Vec<LaneCommit<C, S, A>>,
}

impl<C, S, A> Default for CommitPlan<C, S, A> {
    fn default() -> Self {
        Self { lanes: Vec::new() }
    }
}

/// Pure, handle-free snapshot of one lane participating in a walker frame.
#[cfg(feature = "experimental-continuation")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotLane<C> {
    pub lane: usize,
    pub sides: Sides,
    pub context: C,
    pub pruned_children: usize,
    pub caller_pruned_children: usize,
    pub stopped_paired_children: usize,
    pub focused_scope: bool,
    pub visited: bool,
}

/// Pure, handle-free snapshot of an unentered pending child directory.
#[cfg(feature = "experimental-continuation")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotPendingChild<C> {
    pub name: OsString,
    pub relative: PathBuf,
    pub lanes: Vec<SnapshotLane<C>>,
}

/// Pure, handle-free snapshot of one active DFS frame on the walker stack.
#[cfg(feature = "experimental-continuation")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotFrame<C> {
    pub relative: PathBuf,
    pub unvisited: bool,
    pub lanes: Vec<SnapshotLane<C>>,
    pub pending_children: Vec<SnapshotPendingChild<C>>,
}

struct PendingLane<C, S, A> {
    lane: usize,
    sides: Sides,
    context: C,
    state: S,
    acc: A,
}

/// Unentered child directory queued under its parent frame.
///
/// Crucially holds NO `AdmittedRoute` yet: child routes are admitted ONLY when
/// the walker actually enters the child, keeping live routes strictly `O(depth)`
/// even on wide directories with hundreds or thousands of sibling subdirectories.
struct PendingChildFrame<C, S, A> {
    name: OsString,
    relative: PathBuf,
    lanes: Vec<PendingLane<C, S, A>>,
}

struct OpenLaneFrame<C, S, A> {
    lane: usize,
    sides: Sides,
    context: C,
    state: S,
    acc: A,
    target_route: Option<Arc<AdmittedRoute>>,
    pruned_children: usize,
    caller_pruned_children: usize,
    stopped_paired_children: usize,
    focused_scope: bool,
    visited: bool,
}

struct ActiveFrame<C, S, A> {
    relative: PathBuf,
    source_route: Option<Arc<AdmittedRoute>>,
    unvisited: bool,
    lanes: Vec<OpenLaneFrame<C, S, A>>,
    /// Unentered child directories in reverse native-byte order (popped from back).
    pending_children: Vec<PendingChildFrame<C, S, A>>,
}

/// Lending pull step returned by [`Walker::next_step`].
pub enum Step<'w, P: ObservationPolicy, S = (), A = ()> {
    /// Live pre-order observation of one directory across participating lanes.
    Group(GroupVisit<'w, P, S, A>),
    /// Postorder completion for one `(lane, coordinate)` after all children succeed.
    Finish(DirFinish<'w, P::Context, S, A>),
    /// Mandatory postorder unwinding of open `FrameState` on lane failure.
    Cleanup(CleanupFrame<'w, P::Context, S, A>),
}

/// Live borrowed group visit.
///
/// Uncommitted drop semantics: dropping [`GroupVisit`] without calling [`Self::commit`]
/// immediately drops the live observation group (`active_live_batches` returns to `0`),
/// performs zero writes, emits zero [`Step::Finish`] events, and leaves the coordinate
/// pending at the top of the stack so the next [`Walker::next_step`] re-presents it
/// (or the caller may explicitly invoke [`Walker::abort_lane`] / [`Walker::abort_all`]).
pub struct GroupVisit<'w, P: ObservationPolicy, S = (), A = ()> {
    walker: &'w mut Walker<P, S, A>,
    committed: bool,
}

impl<P: ObservationPolicy, S, A> GroupVisit<'_, P, S, A> {
    pub fn policy(&self) -> &P {
        &self.walker.policy
    }

    pub fn config(&self) -> &WalkerConfig {
        &self.walker.config
    }

    pub fn resources(&self) -> &Arc<ObservationResources> {
        &self.walker.resources
    }

    #[doc(hidden)]
    pub fn take_donor_sharing(&mut self) -> diff_dirs_tree_inspect::DonorSharingCache {
        self.walker
            .live_group
            .as_mut()
            .expect("live group")
            .take_donor_sharing()
    }

    #[doc(hidden)]
    pub fn restore_donor_sharing(&mut self, cache: diff_dirs_tree_inspect::DonorSharingCache) {
        self.walker
            .live_group
            .as_mut()
            .expect("live group")
            .restore_donor_sharing(cache);
    }

    #[doc(hidden)]
    pub fn donor_sharing_stats(&self) -> diff_dirs_tree_inspect::DonorSharingCacheStats {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .donor_sharing_stats()
    }

    pub fn relative(&self) -> &Path {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .relative()
    }

    pub fn source_route(&self) -> Option<&Arc<AdmittedRoute>> {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .source_route()
    }

    pub fn target_route(&self, lane: usize) -> Option<&Arc<AdmittedRoute>> {
        self.walker
            .stack
            .last()?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .and_then(|l| l.target_route.as_ref())
    }

    pub fn participating_lanes(&self) -> Vec<usize> {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .participating_lanes()
    }

    pub fn lane(&self, lane: usize) -> Option<ObservedLane<'_, P::Context>> {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .lane(lane)
    }

    pub fn lane_mut(&mut self, lane: usize) -> Option<EnrichableLane<'_, P::Context>> {
        self.walker
            .live_group
            .as_mut()
            .expect("live group")
            .lane_mut(lane)
    }

    /// Iterate sparse integer-slot-ID-merged correspondence rows across `participants`
    /// in native basename order, reusing caller-owned lifetime-free `scratch`.
    ///
    /// See [`ObservedGroup::correspondences_with`] for missing-member and demand-mask semantics.
    pub fn correspondences_with<'g, 's>(
        &'g self,
        participants: &[usize],
        scratch: &'s mut CorrespondenceScratch,
    ) -> Correspondences<'g, 's, P::Context> {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .correspondences_with(participants, scratch)
    }

    /// Convenience sparse correspondence reader allocating a local [`CorrespondenceScratch`].
    /// Prefer [`Self::correspondences_with`] inside traversal loops to reuse scratch across visits.
    pub fn correspondences<'g>(
        &'g self,
        participants: &[usize],
    ) -> Correspondences<'g, 'static, P::Context> {
        self.walker
            .live_group
            .as_ref()
            .expect("live group")
            .correspondences(participants)
    }

    pub fn lane_state(&self, lane: usize) -> Option<&S> {
        self.walker
            .stack
            .last()?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .map(|l| &l.state)
    }

    pub fn lane_state_mut(&mut self, lane: usize) -> Option<&mut S> {
        self.walker
            .stack
            .last_mut()?
            .lanes
            .iter_mut()
            .find(|l| l.lane == lane)
            .map(|l| &mut l.state)
    }

    /// Simultaneously borrow the current frame's `S` state and (if non-root) the
    /// enclosing parent frame's `S` state for `lane`.
    pub fn lane_and_parent_state_mut(&mut self, lane: usize) -> Option<(&mut S, Option<&mut S>)> {
        let len = self.walker.stack.len();
        if len == 0 {
            return None;
        }
        let (parents, current_slice) = self.walker.stack.split_at_mut(len - 1);
        let current = current_slice[0]
            .lanes
            .iter_mut()
            .find(|l| l.lane == lane)
            .map(|l| &mut l.state)?;
        let parent = parents
            .iter_mut()
            .rev()
            .find_map(|f| f.lanes.iter_mut().find(|l| l.lane == lane))
            .map(|l| &mut l.state);
        Some((current, parent))
    }

    /// Returns `true` if any lane is currently unwinding (for example after an
    /// observation or route failure during the current step).
    pub fn has_unwinding_lanes(&self) -> bool {
        self.walker.has_unwinding_lanes()
    }

    /// Returns the primary error message of the first unwinding lane, if any.
    pub fn first_unwinding_error_message(&self) -> Option<String> {
        let &lane = self.walker.unwinding_lanes.iter().next()?;
        match self.walker.outcomes.get(lane)? {
            LaneOutcome::Failed { primary, .. } => Some(primary.to_string()),
            _ => None,
        }
    }

    pub fn lane_acc(&self, lane: usize) -> Option<&A> {
        self.walker
            .stack
            .last()?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .map(|l| &l.acc)
    }

    pub fn lane_acc_mut(&mut self, lane: usize) -> Option<&mut A> {
        self.walker
            .stack
            .last_mut()?
            .lanes
            .iter_mut()
            .find(|l| l.lane == lane)
            .map(|l| &mut l.acc)
    }

    pub fn metrics(&self) -> WalkerMetrics {
        self.walker.metrics()
    }

    /// Late execution enrichment on the shared donor `AcquisitionCell` strictly for `lane`.
    pub fn enrich_donor_link(
        &mut self,
        lane: usize,
        entry_idx: usize,
    ) -> Result<PathBuf, Arc<Error>> {
        self.lane_mut(lane)
            .expect("valid lane")
            .enrich_donor_link(entry_idx)
    }

    /// Late execution enrichment for donor metadata on the shared donor `AcquisitionCell`.
    pub fn enrich_donor_attributes(
        &mut self,
        lane: usize,
        entry_idx: usize,
    ) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        self.lane_mut(lane)
            .expect("valid lane")
            .enrich_donor_attributes(entry_idx)
    }

    /// Late execution enrichment for target symlink target on `lane`'s `AcquisitionCell`.
    pub fn enrich_target_link(
        &mut self,
        lane: usize,
        entry_idx: usize,
    ) -> Result<PathBuf, Arc<Error>> {
        self.lane_mut(lane)
            .expect("valid lane")
            .enrich_target_link(entry_idx)
    }

    /// Late execution enrichment for target metadata on `lane`'s `AcquisitionCell`.
    pub fn enrich_target_attributes(
        &mut self,
        lane: usize,
        entry_idx: usize,
    ) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        self.lane_mut(lane)
            .expect("valid lane")
            .enrich_target_attributes(entry_idx)
    }

    /// Mark one lane as failed during this group visit. Its open frames (including this one
    /// and any pre-opened pending siblings) will unwind in strict postorder via [`Step::Cleanup`]
    /// and NEVER receive [`Step::Finish`]. Peer lanes remain unaffected.
    pub fn fail_lane(&mut self, lane: usize, error: LaneError, visible_completed: usize) {
        self.walker.mark_lane_failed(lane, error, visible_completed);
    }

    /// Mark one lane as failed during this group visit while also preserving any
    /// secondary cleanup errors produced during immediate intra-group rollback.
    pub fn fail_lane_with_secondary(
        &mut self,
        lane: usize,
        error: LaneError,
        secondary_errors: Vec<LaneError>,
        visible_completed: usize,
    ) {
        self.walker.mark_lane_failed(lane, error, visible_completed);
        for sec in secondary_errors {
            self.walker.record_secondary_error(lane, sec);
        }
    }

    /// Attach a secondary cleanup error to an already-failed lane.
    pub fn record_secondary_error(&mut self, lane: usize, error: LaneError) {
        self.walker.record_secondary_error(lane, error);
    }

    /// Commit descent choices, drop the live observation group immediately
    /// (`active_live_batches -> 0`), and attach compact unentered child edges to the
    /// current frame.
    ///
    /// On peer-only walkers ([`Walker::bind_peers`] / [`Walker::bind_peers_with_config`]),
    /// requesting any child descent with `sides.source == true` is refused: no donor descent
    /// is enqueued and the next [`Walker::next_step`] returns [`WalkerError::Policy`].
    /// Call [`Self::try_commit`] to receive that validation error immediately.
    pub fn commit(mut self, plan: CommitPlan<P::Context, S, A>) {
        self.committed = true;
        if let Err(err) = self.walker.validate_peer_commit(&plan) {
            if self.walker.live_group.take().is_some() {
                self.walker.metrics.active_live_batches =
                    self.walker.metrics.active_live_batches.saturating_sub(1);
            }
            self.walker.pending_commit_error = Some(err);
            return;
        }
        self.walker.commit_current_group(plan);
    }

    /// Fallible variant of [`Self::commit`] that immediately returns [`WalkerError::Policy`]
    /// if a peer-only walker requests any child descent with `sides.source == true`.
    pub fn try_commit(mut self, plan: CommitPlan<P::Context, S, A>) -> Result<(), WalkerError> {
        self.walker.validate_peer_commit(&plan)?;
        self.committed = true;
        self.walker.commit_current_group(plan);
        Ok(())
    }

    /// Zero-boilerplate commit for read-only consumers accepting every policy-suggested
    /// `default_descent` with default `S` and `A`.
    pub fn commit_default(self)
    where
        S: Default,
        A: Default,
    {
        let plan = self.build_default_commit_plan();
        self.commit(plan);
    }

    /// Fallible variant of [`Self::commit_default`] returning [`WalkerError::Policy`]
    /// immediately if a peer-only walker's policy requests `sides.source == true`.
    pub fn try_commit_default(self) -> Result<(), WalkerError>
    where
        S: Default,
        A: Default,
    {
        let plan = self.build_default_commit_plan();
        self.try_commit(plan)
    }

    fn build_default_commit_plan(&self) -> CommitPlan<P::Context, S, A>
    where
        S: Default,
        A: Default,
    {
        let mut plan = CommitPlan::default();
        for lane_id in self.participating_lanes() {
            let obs = self.lane(lane_id).expect("participating lane");
            let mut child_descents = Vec::new();
            for i in 0..obs.len() {
                if let Some(descent) = obs.default_descent(i) {
                    let entry = obs.entry(i);
                    child_descents.push(ChildChoice {
                        name: entry.name.to_os_string(),
                        sides: descent.sides,
                        context: descent.context.clone(),
                        state: S::default(),
                        acc: A::default(),
                    });
                }
            }
            plan.lanes.push(LaneCommit {
                lane: lane_id,
                child_descents,
                extra_pruned_children: 0,
            });
        }
        plan
    }
}

impl<P: ObservationPolicy, S, A> Drop for GroupVisit<'_, P, S, A> {
    fn drop(&mut self) {
        if !self.committed {
            if self.walker.live_group.take().is_some() {
                self.walker.metrics.active_live_batches =
                    self.walker.metrics.active_live_batches.saturating_sub(1);
            }
            self.walker.metrics.uncommitted_drops += 1;
        }
    }
}

/// Postorder completion for one `(lane, coordinate)`.
pub struct DirFinish<'w, C, S = (), A = ()> {
    pub lane: usize,
    pub relative: PathBuf,
    pub context: C,
    pub state: S,
    pub acc: A,
    pub coverage: Coverage,
    pub source_route: Option<Arc<AdmittedRoute>>,
    pub target_route: Option<Arc<AdmittedRoute>>,
    pub parent_acc: Option<&'w mut A>,
    pub parent_state: Option<&'w mut S>,
    caller_pruned_children: usize,
    stopped_paired_children: usize,
    focused_scope: bool,
    has_open_ancestors: bool,
    outcome: &'w mut LaneOutcome,
    unwinding_lanes: &'w mut BTreeSet<usize>,
}

impl<C, S, A> DirFinish<'_, C, S, A> {
    /// Count of child descents explicitly suppressed by the caller (via
    /// [`Walker::prune_top_children`] or [`LaneCommit::extra_pruned_children`]) within this
    /// subtree, distinct from policy-level `names()` exclusions or focused manifests.
    pub fn caller_pruned_children(&self) -> usize {
        self.caller_pruned_children
    }

    /// Count of admitted paired directories within this subtree that lacked a paired
    /// (`Sides::BOTH`) continuation (distinct from caller-abandoned pruning and
    /// `names()` exclusions).
    pub fn stopped_paired_children(&self) -> usize {
        self.stopped_paired_children
    }

    /// Returns `true` when this directory or any finished descendant was observed under a
    /// narrowed focused/exact manifest scope rather than complete physical enumeration.
    pub fn is_focused_scope(&self) -> bool {
        self.focused_scope
    }
    /// If finalization itself (e.g. `chmod` or atomic root publication) fails during
    /// `Finish`, report the failure immediately so `Walker::outcomes()` reflects failure
    /// before the current step returns and any remaining open ancestor frames unwind via
    /// [`Step::Cleanup`] instead of receiving a false [`Step::Finish`].
    pub fn fail_finalization(&mut self, error: LaneError, visible_completed: usize) {
        self.fail_finalization_with_secondary(error, Vec::new(), visible_completed);
    }

    /// Report finalization failure immediately along with any secondary cleanup errors
    /// encountered while cleaning up the failed frame (including on root finish).
    pub fn fail_finalization_with_secondary(
        &mut self,
        error: LaneError,
        secondary_errors: Vec<LaneError>,
        visible_completed: usize,
    ) {
        if !matches!(*self.outcome, LaneOutcome::Failed { .. }) {
            *self.outcome = LaneOutcome::Failed {
                primary: error,
                secondary_cleanup: secondary_errors,
                visible_completed,
            };
            if self.has_open_ancestors {
                self.unwinding_lanes.insert(self.lane);
            }
        } else if let LaneOutcome::Failed {
            secondary_cleanup, ..
        } = self.outcome
        {
            secondary_cleanup.extend(secondary_errors);
        }
    }
}

/// Mandatory postorder cleanup frame for a failed lane.
pub struct CleanupFrame<'w, C, S = (), A = ()> {
    pub lane: usize,
    pub relative: PathBuf,
    pub context: C,
    pub state: S,
    pub acc: A,
    /// `true` if the lane entered this coordinate (`GroupVisit` presented);
    /// `false` if this frame was an unentered pending sibling (or failed before
    /// presentation) whose pre-opened `FrameState` still requires explicit cleanup.
    pub was_visited: bool,
    pub primary_error: LaneError,
    pub source_route: Option<Arc<AdmittedRoute>>,
    pub target_route: Option<Arc<AdmittedRoute>>,
    pub parent_state: Option<&'w mut S>,
    caller_pruned_children: usize,
    stopped_paired_children: usize,
    focused_scope: bool,
    outcome: &'w mut LaneOutcome,
}

impl<C, S, A> CleanupFrame<'_, C, S, A> {
    /// Count of child descents explicitly suppressed by the caller on this unwound frame.
    pub fn caller_pruned_children(&self) -> usize {
        self.caller_pruned_children
    }

    /// Count of admitted paired directories on this unwound frame that lacked a paired
    /// (`Sides::BOTH`) continuation.
    pub fn stopped_paired_children(&self) -> usize {
        self.stopped_paired_children
    }

    /// Returns `true` when this unwound frame or any finished descendant was observed under a
    /// narrowed focused/exact manifest scope rather than complete physical enumeration.
    pub fn is_focused_scope(&self) -> bool {
        self.focused_scope
    }
    /// Preserve a secondary cleanup error alongside the primary failure.
    pub fn record_secondary_error(&mut self, err: LaneError) {
        if let LaneOutcome::Failed {
            secondary_cleanup, ..
        } = self.outcome
        {
            secondary_cleanup.push(err);
        }
    }

    /// Update the lane's honest visible completed count (e.g. `0` for an unpublished
    /// private stage, `> 0` for earlier visible mutations).
    pub fn set_visible_completed(&mut self, count: usize) {
        if let LaneOutcome::Failed {
            visible_completed, ..
        } = self.outcome
        {
            *visible_completed = count;
        }
    }

    /// Ergonomic consuming helper recording an optional secondary cleanup error and
    /// optional visible completed override without borrow conflicts against `self.state`.
    pub fn finish(mut self, secondary_error: Option<LaneError>, visible_completed: Option<usize>) {
        if let Some(err) = secondary_error {
            self.record_secondary_error(err);
        }
        if let Some(count) = visible_completed {
            self.set_visible_completed(count);
        }
    }
}

/// Unified source-to-many lending pull traversal engine.
pub struct Walker<P: ObservationPolicy, S = (), A = ()> {
    policy: P,
    config: WalkerConfig,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
    route_validator: RouteValidator,
    source_root: Option<PathBuf>,
    target_roots: Vec<PathBuf>,
    stack: Vec<ActiveFrame<P::Context, S, A>>,
    live_group: Option<ObservedGroup<P::Context>>,
    outcomes: Vec<LaneOutcome>,
    unwinding_lanes: BTreeSet<usize>,
    pending_commit_error: Option<WalkerError>,
    metrics: WalkerMetrics,
    #[cfg(feature = "parallel")]
    prefetch: Option<crate::walker_prefetch::WalkerPrefetch<P::Context>>,
    #[cfg(feature = "parallel")]
    pending_prefetched_top:
        Option<diff_dirs_tree_inspect::observation::GroupObservation<P::Context>>,
}

impl<P: ObservationPolicy, S, A> std::fmt::Debug for Walker<P, S, A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Walker")
            .field("source_root", &self.source_root)
            .field("target_roots", &self.target_roots)
            .field("depth", &self.stack.len())
            .field("outcomes", &self.outcomes)
            .finish()
    }
}

impl<P: ObservationPolicy, S, A> Drop for Walker<P, S, A> {
    fn drop(&mut self) {
        // Drop active frames in reverse (innermost child before enclosing parent) so
        // best-effort child scope guards clean up before parent permission leases restore.
        while self.stack.pop().is_some() {}
    }
}

impl<P: ObservationPolicy, S, A> Walker<P, S, A> {
    /// Explicit root binding before the first directory listing using default [`WalkerConfig`].
    pub fn bind_roots(
        policy: P,
        source_root: impl Into<PathBuf>,
        lanes: Vec<LaneSpec<S, A>>,
    ) -> Result<Self, WalkerError> {
        Self::bind_roots_with_config(policy, source_root, lanes, WalkerConfig::default())
    }

    /// Explicit root binding before the first directory listing with explicit [`WalkerConfig`].
    pub fn bind_roots_with_config(
        policy: P,
        source_root: impl Into<PathBuf>,
        lanes: Vec<LaneSpec<S, A>>,
        config: WalkerConfig,
    ) -> Result<Self, WalkerError> {
        let source_root = source_root.into();
        let source_meta = probe_root_optional(&source_root)?;
        let source_kind = source_meta.as_ref().map(Kind::from_metadata);

        let resources = config
            .resources
            .clone()
            .unwrap_or_else(|| Arc::new(ObservationResources::default()));
        let counters = Arc::new(ObservationCounters::new(lanes.len()));
        let route_validator = RouteValidator::new();

        let mut target_roots = Vec::with_capacity(lanes.len());
        let mut outcomes = Vec::with_capacity(lanes.len());
        let mut root_lanes = Vec::new();
        let mut source_route: Option<Arc<AdmittedRoute>> = None;

        for (idx, spec) in lanes.into_iter().enumerate() {
            let target_meta = probe_root_optional(&spec.target_root)?;
            let target_kind = target_meta.as_ref().map(Kind::from_metadata);
            let admission = policy.bind_root(RootBinding {
                lane: idx,
                source_root: &source_root,
                target_root: &spec.target_root,
                source_kind,
                target_kind,
                source_metadata: source_meta.as_ref(),
                target_metadata: target_meta.as_ref(),
                source: SourceObservation::Observed(source_kind),
            })?;
            target_roots.push(spec.target_root);
            match admission {
                RootAdmission::Enter { context, sides } => {
                    if sides.source && source_route.is_none() {
                        source_route = Some(
                            route_validator.admit_root(&source_root, config.route_validation)?,
                        );
                    }
                    let target_route = if sides.target {
                        Some(
                            route_validator
                                .admit_root(&target_roots[idx], config.route_validation)?,
                        )
                    } else {
                        None
                    };
                    outcomes.push(LaneOutcome::Active);
                    root_lanes.push(OpenLaneFrame {
                        lane: idx,
                        sides,
                        context,
                        state: spec.root_state,
                        acc: spec.root_acc,
                        target_route,
                        pruned_children: 0,
                        caller_pruned_children: 0,
                        stopped_paired_children: 0,
                        focused_scope: false,
                        visited: false,
                    });
                }
                RootAdmission::Prune => {
                    outcomes.push(LaneOutcome::PrunedAtRoot);
                }
            }
        }

        let mut stack = Vec::new();
        if !root_lanes.is_empty() {
            stack.push(ActiveFrame {
                relative: PathBuf::new(),
                source_route,
                unvisited: true,
                lanes: root_lanes,
                pending_children: Vec::new(),
            });
        }

        #[cfg(feature = "parallel")]
        let prefetch = config.prefetch.map(|limits| {
            crate::walker_prefetch::WalkerPrefetch::new(
                limits,
                config.prefetch_pool.clone(),
                config.seal_target_prefetch,
            )
        });

        let mut walker = Self {
            policy,
            config,
            resources,
            counters,
            route_validator,
            source_root: Some(source_root),
            target_roots,
            stack,
            live_group: None,
            outcomes,
            unwinding_lanes: BTreeSet::new(),
            pending_commit_error: None,
            metrics: WalkerMetrics::default(),
            #[cfg(feature = "parallel")]
            prefetch,
            #[cfg(feature = "parallel")]
            pending_prefetched_top: None,
        };
        walker.recompute_active_routes();
        Ok(walker)
    }

    /// Explicit peer-only root binding with NO donor root (zero donor probes or syscalls),
    /// defaulting to [`DirectoryInput::TargetCensus`].
    ///
    /// Every peer lane MUST enter with `sides.source == false` (typically [`Sides::TARGET_ONLY`]);
    /// requesting `sides.source == true` at either `bind_root` or `commit` returns
    /// [`WalkerError::Policy`].
    pub fn bind_peers(policy: P, peers: Vec<LaneSpec<S, A>>) -> Result<Self, WalkerError> {
        Self::bind_peers_with_config(
            policy,
            peers,
            WalkerConfig {
                input: DirectoryInput::TargetCensus,
                ..WalkerConfig::default()
            },
        )
    }

    /// Explicit peer-only root binding with NO donor root and an explicit [`WalkerConfig`].
    ///
    /// Performs zero donor filesystem probes on disk, passes
    /// `RootBinding { source: SourceObservation::NotRequested, source_kind: None, .. }` to
    /// [`ObservationPolicy::bind_root`], and enforces `!sides.source` at both `bind_root`
    /// and `commit`.
    pub fn bind_peers_with_config(
        policy: P,
        peers: Vec<LaneSpec<S, A>>,
        config: WalkerConfig,
    ) -> Result<Self, WalkerError> {
        let resources = config
            .resources
            .clone()
            .unwrap_or_else(|| Arc::new(ObservationResources::default()));
        let counters = Arc::new(ObservationCounters::new(peers.len()));
        let route_validator = RouteValidator::new();

        let mut target_roots = Vec::with_capacity(peers.len());
        let mut outcomes = Vec::with_capacity(peers.len());
        let mut root_lanes = Vec::new();

        for (idx, spec) in peers.into_iter().enumerate() {
            let target_meta = probe_root_optional(&spec.target_root)?;
            let target_kind = target_meta.as_ref().map(Kind::from_metadata);
            let admission = policy.bind_root(RootBinding {
                lane: idx,
                source_root: Path::new(""),
                target_root: &spec.target_root,
                source_kind: None,
                target_kind,
                source_metadata: None,
                target_metadata: target_meta.as_ref(),
                source: SourceObservation::NotRequested,
            })?;
            target_roots.push(spec.target_root);
            match admission {
                RootAdmission::Enter { context, sides } => {
                    if sides.source {
                        return Err(WalkerError::Policy(PolicyError::new(format!(
                            "peer lane {idx} requested sides.source == true in peer-only Walker::bind_peers"
                        ))));
                    }
                    let target_route = if sides.target {
                        Some(
                            route_validator
                                .admit_root(&target_roots[idx], config.route_validation)?,
                        )
                    } else {
                        None
                    };
                    outcomes.push(LaneOutcome::Active);
                    root_lanes.push(OpenLaneFrame {
                        lane: idx,
                        sides,
                        context,
                        state: spec.root_state,
                        acc: spec.root_acc,
                        target_route,
                        pruned_children: 0,
                        caller_pruned_children: 0,
                        stopped_paired_children: 0,
                        focused_scope: false,
                        visited: false,
                    });
                }
                RootAdmission::Prune => {
                    outcomes.push(LaneOutcome::PrunedAtRoot);
                }
            }
        }

        let mut stack = Vec::new();
        if !root_lanes.is_empty() {
            stack.push(ActiveFrame {
                relative: PathBuf::new(),
                source_route: None,
                unvisited: true,
                lanes: root_lanes,
                pending_children: Vec::new(),
            });
        }

        #[cfg(feature = "parallel")]
        let prefetch = config.prefetch.map(|limits| {
            crate::walker_prefetch::WalkerPrefetch::new(
                limits,
                config.prefetch_pool.clone(),
                config.seal_target_prefetch,
            )
        });

        let mut walker = Self {
            policy,
            config,
            resources,
            counters,
            route_validator,
            source_root: None,
            target_roots,
            stack,
            live_group: None,
            outcomes,
            unwinding_lanes: BTreeSet::new(),
            pending_commit_error: None,
            metrics: WalkerMetrics::default(),
            #[cfg(feature = "parallel")]
            prefetch,
            #[cfg(feature = "parallel")]
            pending_prefetched_top: None,
        };
        walker.recompute_active_routes();
        Ok(walker)
    }

    pub fn policy(&self) -> &P {
        &self.policy
    }

    pub fn config(&self) -> &WalkerConfig {
        &self.config
    }

    pub fn resources(&self) -> &Arc<ObservationResources> {
        &self.resources
    }

    /// Donor root bound via [`Self::bind_roots`] / [`Self::bind_roots_with_config`], or `None`
    /// for peer-only walkers created via [`Self::bind_peers`] / [`Self::bind_peers_with_config`].
    pub fn source_root(&self) -> Option<&Path> {
        self.source_root.as_deref()
    }

    /// Returns `true` when this walker was bound without a donor root via [`Self::bind_peers`].
    pub fn is_peer_only(&self) -> bool {
        self.source_root.is_none()
    }

    pub fn target_root(&self, lane: usize) -> Option<&Path> {
        self.target_roots.get(lane).map(PathBuf::as_path)
    }

    pub fn metrics(&self) -> WalkerMetrics {
        let mut snapshot = self.metrics.clone();
        snapshot.route_checks = self.route_validator.checks();
        snapshot.observation = self.counters.snapshot();
        #[cfg(feature = "parallel")]
        if let Some(prefetch) = &self.prefetch {
            snapshot.prefetch = prefetch.metrics.clone();
        }
        snapshot
    }

    pub fn lane_outcome(&self, lane: usize) -> Option<&LaneOutcome> {
        self.outcomes.get(lane)
    }

    pub fn outcomes(&self) -> &[LaneOutcome] {
        &self.outcomes
    }

    /// Returns the root [`Sides`] admitted for `lane`, or `None` if the lane was pruned at root
    /// or the root frame has already finished.
    pub fn root_lane_sides(&self, lane: usize) -> Option<Sides> {
        self.stack
            .first()?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .map(|l| l.sides)
    }

    /// Returns `true` when no open frames or unwinding lanes remain.
    pub fn is_finished(&self) -> bool {
        self.stack.is_empty() && self.unwinding_lanes.is_empty()
    }

    /// Returns `true` if any lane is currently unwinding through [`Step::Cleanup`].
    pub fn has_unwinding_lanes(&self) -> bool {
        !self.unwinding_lanes.is_empty()
    }

    /// Returns `true` if at least one lane is still [`LaneOutcome::Active`].
    pub fn has_active_lanes(&self) -> bool {
        self.outcomes
            .iter()
            .any(|o| matches!(o, LaneOutcome::Active))
    }

    /// Inspect an open active frame's state at `(frame_idx, lane)` without I/O.
    pub fn open_frame_state(&self, frame_idx: usize, lane: usize) -> Option<&S> {
        self.stack
            .get(frame_idx)?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .map(|l| &l.state)
    }

    /// Inspect a pending unentered child's state at `(frame_idx, child_idx, lane)` without I/O.
    pub fn pending_child_state(
        &self,
        frame_idx: usize,
        child_idx: usize,
        lane: usize,
    ) -> Option<&S> {
        self.stack
            .get(frame_idx)?
            .pending_children
            .get(child_idx)?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .map(|l| &l.state)
    }

    /// Returns `true` if `pred` holds for ANY open frame's `S` state OR any unentered
    /// pending child's `S` state on the walker stack.
    pub fn any_state(&self, mut pred: impl FnMut(&S) -> bool) -> bool {
        for frame in &self.stack {
            if frame.lanes.iter().any(|l| pred(&l.state)) {
                return true;
            }
            for child in &frame.pending_children {
                if child.lanes.iter().any(|l| pred(&l.state)) {
                    return true;
                }
            }
        }
        false
    }

    /// Capture a pure, handle-free snapshot of the current stack frames and pending children
    /// (zero `AdmittedRoute`s, metadata, or live scopes).
    #[cfg(feature = "experimental-continuation")]
    pub fn snapshot_frames(&self) -> Vec<SnapshotFrame<P::Context>> {
        self.stack
            .iter()
            .map(|frame| SnapshotFrame {
                relative: frame.relative.clone(),
                unvisited: frame.unvisited,
                lanes: frame
                    .lanes
                    .iter()
                    .map(|l| SnapshotLane {
                        lane: l.lane,
                        sides: l.sides,
                        context: l.context.clone(),
                        pruned_children: l.pruned_children,
                        caller_pruned_children: l.caller_pruned_children,
                        stopped_paired_children: l.stopped_paired_children,
                        focused_scope: l.focused_scope,
                        visited: l.visited,
                    })
                    .collect(),
                pending_children: frame
                    .pending_children
                    .iter()
                    .map(|c| SnapshotPendingChild {
                        name: c.name.clone(),
                        relative: c.relative.clone(),
                        lanes: c
                            .lanes
                            .iter()
                            .map(|l| SnapshotLane {
                                lane: l.lane,
                                sides: l.sides,
                                context: l.context.clone(),
                                pruned_children: 0,
                                caller_pruned_children: 0,
                                stopped_paired_children: 0,
                                focused_scope: false,
                                visited: false,
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect()
    }

    /// Resume a walker from a pure quiescent frame snapshot, re-admitting all active-ancestry
    /// [`AdmittedRoute`]s afresh from disk without reviving any old handles or metadata.
    #[cfg(feature = "experimental-continuation")]
    #[allow(clippy::too_many_arguments)]
    pub fn resume_from_snapshot(
        policy: P,
        source_root: impl Into<PathBuf>,
        target_roots: Vec<PathBuf>,
        outcomes: Vec<LaneOutcome>,
        frames: Vec<SnapshotFrame<P::Context>>,
        mut make_state: impl FnMut(usize, &Path, Sides, &P::Context) -> S,
        make_acc: impl FnMut(usize, &Path) -> A,
        config: WalkerConfig,
    ) -> Result<Self, WalkerError> {
        Self::resume_from_snapshot_inner(
            policy,
            source_root,
            target_roots,
            outcomes,
            frames,
            None::<fn(usize, usize, usize, &Path, Sides, &P::Context) -> S>,
            &mut make_state,
            make_acc,
            config,
        )
    }

    /// Resume a walker from a pure quiescent frame snapshot with distinct constructors for
    /// open active frames vs. inert unentered pending child edges.
    #[cfg(feature = "experimental-continuation")]
    #[allow(clippy::too_many_arguments)]
    pub fn resume_from_snapshot_with_pending(
        policy: P,
        source_root: impl Into<PathBuf>,
        target_roots: Vec<PathBuf>,
        outcomes: Vec<LaneOutcome>,
        frames: Vec<SnapshotFrame<P::Context>>,
        mut make_open_state: impl FnMut(usize, &Path, Sides, &P::Context) -> S,
        make_pending_state: impl FnMut(usize, usize, usize, &Path, Sides, &P::Context) -> S,
        make_acc: impl FnMut(usize, &Path) -> A,
        config: WalkerConfig,
    ) -> Result<Self, WalkerError> {
        Self::resume_from_snapshot_inner(
            policy,
            source_root,
            target_roots,
            outcomes,
            frames,
            Some(make_pending_state),
            &mut make_open_state,
            make_acc,
            config,
        )
    }

    #[cfg(feature = "experimental-continuation")]
    #[allow(clippy::too_many_arguments)]
    fn resume_from_snapshot_inner(
        policy: P,
        source_root: impl Into<PathBuf>,
        target_roots: Vec<PathBuf>,
        outcomes: Vec<LaneOutcome>,
        frames: Vec<SnapshotFrame<P::Context>>,
        mut make_pending_state: Option<
            impl FnMut(usize, usize, usize, &Path, Sides, &P::Context) -> S,
        >,
        make_open_state: &mut impl FnMut(usize, &Path, Sides, &P::Context) -> S,
        mut make_acc: impl FnMut(usize, &Path) -> A,
        config: WalkerConfig,
    ) -> Result<Self, WalkerError> {
        let source_root = source_root.into();
        let resources = config
            .resources
            .clone()
            .unwrap_or_else(|| Arc::new(ObservationResources::default()));
        let counters = Arc::new(ObservationCounters::new(target_roots.len()));
        let route_validator = RouteValidator::new();

        let mut stack: Vec<ActiveFrame<P::Context, S, A>> = Vec::with_capacity(frames.len());
        for (frame_idx, snap) in frames.into_iter().enumerate() {
            let any_source = snap.lanes.iter().any(|l| {
                l.sides.source && matches!(outcomes.get(l.lane), Some(LaneOutcome::Active))
            });
            let source_route = if any_source {
                let parent_frame = stack.last();
                Some(admit_chained_route(
                    &route_validator,
                    parent_frame.and_then(|f| f.source_route.as_ref()),
                    parent_frame.map(|f| f.relative.as_path()),
                    &source_root,
                    &snap.relative,
                    config.route_validation,
                )?)
            } else {
                None
            };

            let mut lanes = Vec::with_capacity(snap.lanes.len());
            for sl in snap.lanes {
                let target_root = target_roots
                    .get(sl.lane)
                    .ok_or(WalkerError::InvalidLane(sl.lane))?;
                let target_route = if sl.sides.target
                    && matches!(outcomes.get(sl.lane), Some(LaneOutcome::Active))
                {
                    let parent_frame = stack.last();
                    let parent_target = parent_frame.and_then(|f| {
                        f.lanes
                            .iter()
                            .find(|pl| pl.lane == sl.lane)
                            .and_then(|pl| pl.target_route.as_ref())
                    });
                    Some(admit_chained_route(
                        &route_validator,
                        parent_target,
                        parent_frame.map(|f| f.relative.as_path()),
                        target_root,
                        &snap.relative,
                        config.route_validation,
                    )?)
                } else {
                    None
                };
                let state = make_open_state(sl.lane, &snap.relative, sl.sides, &sl.context);
                let acc = make_acc(sl.lane, &snap.relative);
                lanes.push(OpenLaneFrame {
                    lane: sl.lane,
                    sides: sl.sides,
                    context: sl.context,
                    state,
                    acc,
                    target_route,
                    pruned_children: sl.pruned_children,
                    caller_pruned_children: sl.caller_pruned_children,
                    stopped_paired_children: sl.stopped_paired_children,
                    focused_scope: sl.focused_scope
                        || (sl.visited && config.input.is_focused_directory(&snap.relative)),
                    visited: sl.visited,
                });
            }

            let pending_children = snap
                .pending_children
                .into_iter()
                .enumerate()
                .map(|(child_idx, pc)| {
                    let rel = pc.relative;
                    let p_lanes = pc
                        .lanes
                        .into_iter()
                        .map(|pl| {
                            let state = match &mut make_pending_state {
                                Some(f) => {
                                    f(frame_idx, child_idx, pl.lane, &rel, pl.sides, &pl.context)
                                }
                                None => make_open_state(pl.lane, &rel, pl.sides, &pl.context),
                            };
                            let acc = make_acc(pl.lane, &rel);
                            PendingLane {
                                lane: pl.lane,
                                sides: pl.sides,
                                context: pl.context,
                                state,
                                acc,
                            }
                        })
                        .collect();
                    PendingChildFrame {
                        name: pc.name,
                        relative: rel,
                        lanes: p_lanes,
                    }
                })
                .collect();

            stack.push(ActiveFrame {
                relative: snap.relative,
                source_route,
                unvisited: snap.unvisited,
                lanes,
                pending_children,
            });
        }

        #[cfg(feature = "parallel")]
        let prefetch = config.prefetch.map(|limits| {
            crate::walker_prefetch::WalkerPrefetch::new(
                limits,
                config.prefetch_pool.clone(),
                config.seal_target_prefetch,
            )
        });

        let mut walker = Self {
            policy,
            config,
            resources,
            counters,
            route_validator,
            source_root: Some(source_root),
            target_roots,
            stack,
            live_group: None,
            outcomes,
            unwinding_lanes: BTreeSet::new(),
            pending_commit_error: None,
            metrics: WalkerMetrics::default(),
            #[cfg(feature = "parallel")]
            prefetch,
            #[cfg(feature = "parallel")]
            pending_prefetched_top: None,
        };
        walker.recompute_active_routes();
        Ok(walker)
    }

    /// Inspect currently open frames' states for `lane` (bottom to top)
    /// without performing any I/O.
    pub fn open_frame_states(&self, lane: usize) -> impl DoubleEndedIterator<Item = (&Path, &S)> {
        self.stack.iter().filter_map(move |frame| {
            frame
                .lanes
                .iter()
                .find(|l| l.lane == lane)
                .map(|l| (frame.relative.as_path(), &l.state))
        })
    }

    /// Inspect currently open frames' accumulators for `lane` (bottom to top)
    /// without performing any I/O.
    pub fn open_frame_accs(&self, lane: usize) -> impl DoubleEndedIterator<Item = (&Path, &A)> {
        self.stack.iter().filter_map(move |frame| {
            frame
                .lanes
                .iter()
                .find(|l| l.lane == lane)
                .map(|l| (frame.relative.as_path(), &l.acc))
        })
    }

    /// Returns `true` if any currently open frame for `lane` already carries narrowed
    /// focused-scope partiality (either directly or folded from a finished descendant).
    pub fn open_focused_scope(&self, lane: usize) -> bool {
        self.stack.iter().any(|frame| {
            frame
                .lanes
                .iter()
                .any(|l| l.lane == lane && l.focused_scope)
        })
    }

    /// Total pruned children (policy `names()` exclusions + caller pruning) currently
    /// recorded across open frames for `lane`.
    pub fn open_pruned_children(&self, lane: usize) -> usize {
        self.stack
            .iter()
            .filter_map(|frame| frame.lanes.iter().find(|l| l.lane == lane))
            .map(|l| l.pruned_children)
            .sum()
    }

    /// Total caller-pruned pending children currently recorded across open frames for `lane`.
    pub fn open_caller_pruned_children(&self, lane: usize) -> usize {
        self.stack
            .iter()
            .filter_map(|frame| frame.lanes.iter().find(|l| l.lane == lane))
            .map(|l| l.caller_pruned_children)
            .sum()
    }

    /// Total stopped paired directories currently recorded across open frames for `lane`.
    pub fn open_stopped_paired_children(&self, lane: usize) -> usize {
        self.stack
            .iter()
            .filter_map(|frame| frame.lanes.iter().find(|l| l.lane == lane))
            .map(|l| l.stopped_paired_children)
            .sum()
    }

    /// Inspect the top active frame's state for `lane`, if `lane` participates in the
    /// current top stack frame, without performing any I/O.
    pub fn top_frame_state(&self, lane: usize) -> Option<&S> {
        self.stack
            .last()?
            .lanes
            .iter()
            .find(|l| l.lane == lane)
            .map(|l| &l.state)
    }

    /// Inspect the states of the next unentered pending child that [`Self::next_step`]
    /// would enter (when the next step will pop a pending child from the top visited frame
    /// rather than unwinding, visiting an unvisited frame, or emitting `Step::Finish`).
    pub fn any_next_pending_child_state(&self, mut pred: impl FnMut(&S) -> bool) -> bool {
        if !self.unwinding_lanes.is_empty() || self.pending_commit_error.is_some() {
            return false;
        }
        let Some(top) = self
            .stack
            .iter()
            .rev()
            .find(|f| !f.lanes.is_empty() || !f.pending_children.is_empty())
        else {
            return false;
        };
        if top.unvisited {
            return false;
        }
        let Some(next_child) = top.pending_children.last() else {
            return false;
        };
        next_child.lanes.iter().any(|pl| {
            matches!(self.outcomes.get(pl.lane), Some(LaneOutcome::Active)) && pred(&pl.state)
        })
    }

    /// Suppress all pending unentered child descents for `lane` on the top visited
    /// frame. Returns the number of child directories suppressed.
    pub fn prune_top_children(&mut self, lane: usize) -> usize {
        let Some(top) = self.stack.last_mut() else {
            return 0;
        };
        if top.unvisited {
            return 0;
        }
        let mut pruned = 0usize;
        for child in &mut top.pending_children {
            let before = child.lanes.len();
            child.lanes.retain(|l| l.lane != lane);
            if child.lanes.len() < before {
                pruned += 1;
            }
        }
        top.pending_children.retain(|c| !c.lanes.is_empty());
        if let Some(open) = top.lanes.iter_mut().find(|l| l.lane == lane) {
            open.pruned_children += pruned;
            open.caller_pruned_children += pruned;
        }
        #[cfg(feature = "parallel")]
        self.prune_unreachable_prefetch();
        pruned
    }

    /// Explicitly abort one lane outside a [`GroupVisit`]; subsequent [`Self::next_step`]
    /// calls unwind its open frames (including pre-opened pending siblings) via [`Step::Cleanup`].
    pub fn abort_lane(&mut self, lane: usize, error: LaneError, visible_completed: usize) {
        self.mark_lane_failed(lane, error, visible_completed);
    }

    /// Soft, low-obligation abort of all active lanes at pull-loop boundaries.
    /// Subsequent [`Self::next_step`] calls unwind every open frame via [`Step::Cleanup`].
    pub fn abort_all(&mut self, message: impl Into<String>) {
        let msg = message.into();
        let active: Vec<usize> = self
            .outcomes
            .iter()
            .enumerate()
            .filter_map(|(i, o)| matches!(o, LaneOutcome::Active).then_some(i))
            .collect();
        for lane in active {
            self.mark_lane_failed(lane, LaneError::new("abort_all", "", msg.clone()), 0);
        }
        #[cfg(feature = "parallel")]
        {
            self.pending_prefetched_top = None;
            if let Some(prefetch) = &mut self.prefetch {
                prefetch.clear();
            }
        }
    }

    /// Attach a secondary cleanup error to an already-failed lane.
    pub fn record_secondary_error(&mut self, lane: usize, error: LaneError) {
        if let Some(LaneOutcome::Failed {
            secondary_cleanup, ..
        }) = self.outcomes.get_mut(lane)
        {
            secondary_cleanup.push(error);
        }
    }

    fn mark_lane_failed(&mut self, lane: usize, error: LaneError, visible_completed: usize) {
        if lane >= self.outcomes.len() {
            return;
        }
        if !matches!(self.outcomes[lane], LaneOutcome::Failed { .. }) {
            self.outcomes[lane] = LaneOutcome::Failed {
                primary: error,
                secondary_cleanup: Vec::new(),
                visible_completed,
            };
            self.unwinding_lanes.insert(lane);
        }
    }

    fn recompute_active_routes(&mut self) {
        let active: usize = self
            .stack
            .iter()
            .map(|f| {
                usize::from(f.source_route.is_some())
                    + f.lanes.iter().filter(|l| l.target_route.is_some()).count()
            })
            .sum();
        self.metrics.active_route_nodes = active;
        if active > self.metrics.peak_route_nodes {
            self.metrics.peak_route_nodes = active;
        }
    }

    /// Pull the next deterministic step:
    /// 1. Unwind any failed lanes in strict postorder via [`Step::Cleanup`] (including
    ///    any pre-opened unentered pending siblings owned by the lane).
    /// 2. If the top frame is unvisited, observe it once (sharing donor listing across lanes)
    ///    and yield [`Step::Group`].
    /// 3. If the top frame has an unentered pending child, enter that single child (admitting
    ///    ONLY its 1-component route relative to parent) and observe it.
    /// 4. Once all children of the top frame are complete, emit postorder [`Step::Finish`]
    ///    for each remaining healthy lane and pop the frame (releasing its `AdmittedRoute`s).
    pub fn next_step(&mut self) -> Result<Option<Step<'_, P, S, A>>, WalkerError> {
        if let Some(err) = self.pending_commit_error.take() {
            return Err(err);
        }

        loop {
            // Priority 1: unwind failed lanes postorder (innermost open frame or pending sibling first).
            if let Some(&unwind_lane) = self.unwinding_lanes.iter().next() {
                enum UnwindTarget {
                    PendingChild {
                        frame_idx: usize,
                        child_idx: usize,
                        lane_pos: usize,
                    },
                    OpenFrame {
                        frame_idx: usize,
                        lane_pos: usize,
                    },
                }

                let mut target = None;
                for frame_idx in (0..self.stack.len()).rev() {
                    // First unwind any pre-opened pending siblings belonging to `unwind_lane`
                    // under this frame (most-recently-pushed / back first).
                    if let Some((child_idx, lane_pos)) = self.stack[frame_idx]
                        .pending_children
                        .iter()
                        .enumerate()
                        .rev()
                        .find_map(|(ci, c)| {
                            c.lanes
                                .iter()
                                .position(|l| l.lane == unwind_lane)
                                .map(|lp| (ci, lp))
                        })
                    {
                        target = Some(UnwindTarget::PendingChild {
                            frame_idx,
                            child_idx,
                            lane_pos,
                        });
                        break;
                    }
                    if let Some(lane_pos) = self.stack[frame_idx]
                        .lanes
                        .iter()
                        .position(|l| l.lane == unwind_lane)
                    {
                        target = Some(UnwindTarget::OpenFrame {
                            frame_idx,
                            lane_pos,
                        });
                        break;
                    }
                }

                match target {
                    Some(UnwindTarget::PendingChild {
                        frame_idx,
                        child_idx,
                        lane_pos,
                    }) => {
                        let relative = self.stack[frame_idx].pending_children[child_idx]
                            .relative
                            .clone();
                        let pending = self.stack[frame_idx].pending_children[child_idx]
                            .lanes
                            .remove(lane_pos);
                        if self.stack[frame_idx].pending_children[child_idx]
                            .lanes
                            .is_empty()
                        {
                            self.stack[frame_idx].pending_children.remove(child_idx);
                        }
                        let primary_error = match &self.outcomes[unwind_lane] {
                            LaneOutcome::Failed { primary, .. } => primary.clone(),
                            _ => unreachable!("unwinding lane must be Failed"),
                        };
                        let parent_state = self.stack[..=frame_idx]
                            .iter_mut()
                            .rev()
                            .find_map(|f| f.lanes.iter_mut().find(|l| l.lane == unwind_lane))
                            .map(|l| &mut l.state);
                        self.metrics.cleanups_emitted += 1;
                        return Ok(Some(Step::Cleanup(CleanupFrame {
                            lane: unwind_lane,
                            relative,
                            context: pending.context,
                            state: pending.state,
                            acc: pending.acc,
                            was_visited: false,
                            primary_error,
                            source_route: None,
                            target_route: None,
                            parent_state,
                            caller_pruned_children: 0,
                            stopped_paired_children: 0,
                            focused_scope: false,
                            outcome: &mut self.outcomes[unwind_lane],
                        })));
                    }
                    Some(UnwindTarget::OpenFrame {
                        frame_idx,
                        lane_pos,
                    }) => {
                        let relative = self.stack[frame_idx].relative.clone();
                        let open = self.stack[frame_idx].lanes.remove(lane_pos);
                        let source_route = self.stack[frame_idx].source_route.clone();
                        if self.stack[frame_idx].lanes.is_empty()
                            && self.stack[frame_idx].pending_children.is_empty()
                        {
                            self.stack[frame_idx].source_route = None;
                        }
                        self.recompute_active_routes();
                        let primary_error = match &self.outcomes[unwind_lane] {
                            LaneOutcome::Failed { primary, .. } => primary.clone(),
                            _ => unreachable!("unwinding lane must be Failed"),
                        };
                        let parent_state = if frame_idx > 0 {
                            self.stack[..frame_idx]
                                .iter_mut()
                                .rev()
                                .find_map(|f| f.lanes.iter_mut().find(|l| l.lane == unwind_lane))
                                .map(|l| &mut l.state)
                        } else {
                            None
                        };
                        self.metrics.cleanups_emitted += 1;
                        return Ok(Some(Step::Cleanup(CleanupFrame {
                            lane: unwind_lane,
                            relative,
                            context: open.context,
                            state: open.state,
                            acc: open.acc,
                            was_visited: open.visited,
                            primary_error,
                            source_route,
                            target_route: open.target_route,
                            parent_state,
                            caller_pruned_children: open.caller_pruned_children,
                            stopped_paired_children: open.stopped_paired_children,
                            focused_scope: open.focused_scope,
                            outcome: &mut self.outcomes[unwind_lane],
                        })));
                    }
                    None => {
                        self.unwinding_lanes.remove(&unwind_lane);
                        continue;
                    }
                }
            }

            // Pop any top frames whose lanes and pending children are all drained.
            while let Some(top) = self.stack.last() {
                if top.lanes.is_empty() && top.pending_children.is_empty() {
                    self.stack.pop();
                    self.recompute_active_routes();
                } else {
                    break;
                }
            }

            let Some(top) = self.stack.last() else {
                return Ok(None);
            };

            if top.unvisited {
                let observation = self.observe_top_frame();
                let group_is_focused = observation.group.is_focused();
                if group_is_focused && let Some(top_mut) = self.stack.last_mut() {
                    for open in &mut top_mut.lanes {
                        open.focused_scope = true;
                    }
                }
                for fail in observation.failed_lanes {
                    self.mark_lane_failed(fail.lane, LaneError::from_group_failure(fail), 0);
                }
                if observation.group.is_empty() {
                    // All lanes in this frame failed during observation; loop to emit Cleanup.
                    continue;
                }
                // Mark presented lanes as visited.
                let presented: Vec<usize> = observation.group.participating_lanes();
                if let Some(top_mut) = self.stack.last_mut() {
                    for lane_id in presented {
                        if let Some(open) = top_mut.lanes.iter_mut().find(|l| l.lane == lane_id) {
                            open.visited = true;
                        }
                    }
                }
                self.live_group = Some(observation.group);
                self.metrics.active_live_batches += 1;
                if self.metrics.active_live_batches > self.metrics.peak_live_batches {
                    self.metrics.peak_live_batches = self.metrics.active_live_batches;
                }
                self.metrics.groups_presented += 1;
                return Ok(Some(Step::Group(GroupVisit {
                    walker: self,
                    committed: false,
                })));
            }

            // If the visited top frame has an unentered pending child, enter ONE child now
            // (admitting its 1-component route lazily on entry so live routes stay O(depth)!).
            if !self.stack.last().expect("top").pending_children.is_empty() {
                self.enter_next_pending_child();
                continue;
            }

            // All children completed: emit postorder `Step::Finish` for the next healthy lane.
            let frame_idx = self.stack.len() - 1;
            let relative = self.stack[frame_idx].relative.clone();
            let source_route = self.stack[frame_idx].source_route.clone();
            let open = self.stack[frame_idx].lanes.remove(0);
            let lane = open.lane;
            if self.stack[frame_idx].lanes.is_empty() {
                self.stack[frame_idx].source_route = None;
            }
            self.recompute_active_routes();

            if frame_idx == 0 && matches!(self.outcomes[lane], LaneOutcome::Active) {
                self.outcomes[lane] = LaneOutcome::Completed;
            }

            let coverage = if open.pruned_children == 0
                && open.stopped_paired_children == 0
                && !open.focused_scope
            {
                Coverage::Complete
            } else {
                Coverage::Partial {
                    pruned_children: open.pruned_children,
                }
            };

            let (parent_acc, parent_state) = if frame_idx > 0 {
                match self.stack[..frame_idx]
                    .iter_mut()
                    .rev()
                    .find_map(|f| f.lanes.iter_mut().find(|l| l.lane == lane))
                {
                    Some(parent) => {
                        // Fold subtree pruning, stopped paired descents, and focused-scope
                        // partiality upward so ancestor `Coverage` accurately reflects any
                        // pruned, stopped, or unenumerated descendants rather than reporting
                        // a false `Complete`.
                        parent.pruned_children =
                            parent.pruned_children.saturating_add(open.pruned_children);
                        parent.caller_pruned_children = parent
                            .caller_pruned_children
                            .saturating_add(open.caller_pruned_children);
                        parent.stopped_paired_children = parent
                            .stopped_paired_children
                            .saturating_add(open.stopped_paired_children);
                        parent.focused_scope |= open.focused_scope;
                        (Some(&mut parent.acc), Some(&mut parent.state))
                    }
                    None => (None, None),
                }
            } else {
                (None, None)
            };

            let has_open_ancestors = parent_state.is_some();
            self.metrics.finishes_emitted += 1;
            return Ok(Some(Step::Finish(DirFinish {
                lane,
                relative,
                context: open.context,
                state: open.state,
                acc: open.acc,
                coverage,
                source_route,
                target_route: open.target_route,
                parent_acc,
                parent_state,
                caller_pruned_children: open.caller_pruned_children,
                stopped_paired_children: open.stopped_paired_children,
                focused_scope: open.focused_scope,
                has_open_ancestors,
                outcome: &mut self.outcomes[lane],
                unwinding_lanes: &mut self.unwinding_lanes,
            })));
        }
    }

    fn enter_next_pending_child(&mut self) {
        let parent_idx = self.stack.len() - 1;
        let child = self.stack[parent_idx]
            .pending_children
            .pop()
            .expect("non-empty pending_children");

        // Fast path: reuse already-admitted routes & observation from bounded Frontier prefetch!
        #[cfg(feature = "parallel")]
        if self.prefetch.is_some() {
            let mut active_keys: Vec<crate::walker_prefetch::PrefetchLaneKey<P::Context>> = child
                .lanes
                .iter()
                .filter(|l| matches!(self.outcomes[l.lane], LaneOutcome::Active))
                .map(|l| crate::walker_prefetch::PrefetchLaneKey {
                    lane: l.lane,
                    sides: l.sides,
                    context: l.context.clone(),
                })
                .collect();
            active_keys.sort_by_key(|k| k.lane);
            let key = crate::walker_prefetch::PrefetchKey {
                relative: child.relative.clone(),
                lanes: active_keys,
            };
            if let Some(entry) = self.prefetch.as_mut().expect("prefetch").take_ready(&key) {
                let mut child_lanes = Vec::with_capacity(child.lanes.len());
                for pending in child.lanes {
                    let target_route = entry
                        .target_routes
                        .iter()
                        .find(|(id, _)| *id == pending.lane)
                        .and_then(|(_, r)| r.clone());
                    child_lanes.push(OpenLaneFrame {
                        lane: pending.lane,
                        sides: pending.sides,
                        context: pending.context,
                        state: pending.state,
                        acc: pending.acc,
                        target_route,
                        pruned_children: 0,
                        caller_pruned_children: 0,
                        stopped_paired_children: 0,
                        focused_scope: false,
                        visited: false,
                    });
                }
                self.stack.push(ActiveFrame {
                    relative: child.relative,
                    source_route: entry.source_route,
                    unvisited: true,
                    lanes: child_lanes,
                    pending_children: Vec::new(),
                });
                for (lane, err) in entry.route_errors {
                    self.mark_lane_failed(lane, err, 0);
                }
                self.pending_prefetched_top = entry.observation;
                self.recompute_active_routes();
                return;
            }
        }

        let parent_source_route = self.stack[parent_idx].source_route.clone();
        let any_source = child
            .lanes
            .iter()
            .any(|l| l.sides.source && matches!(self.outcomes[l.lane], LaneOutcome::Active));

        let child_source_result: Option<Result<Arc<AdmittedRoute>, Arc<Error>>> = if any_source {
            let admitted = match &parent_source_route {
                Some(parent_route) => self.route_validator.admit_child(parent_route, &child.name),
                None => self.route_validator.admit_root(
                    &join_rel(
                        self.source_root
                            .as_deref()
                            .expect("source_root must exist when sides.source is true"),
                        &child.relative,
                    ),
                    self.config.route_validation,
                ),
            };
            Some(admitted.map_err(Arc::new))
        } else {
            None
        };

        let child_source_route = child_source_result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .cloned();
        let mut child_lanes = Vec::with_capacity(child.lanes.len());
        let mut newly_failed: Vec<(usize, LaneError)> = Vec::new();

        for pending in child.lanes {
            let mut target_route = None;
            if matches!(self.outcomes[pending.lane], LaneOutcome::Active) {
                if pending.sides.source
                    && let Some(Err(err)) = &child_source_result
                {
                    newly_failed.push((
                        pending.lane,
                        LaneError::from_inspect("admit_route(donor)", &child.relative, err.clone()),
                    ));
                } else if pending.sides.target {
                    let parent_target_route = self.stack[parent_idx]
                        .lanes
                        .iter()
                        .find(|l| l.lane == pending.lane)
                        .and_then(|l| l.target_route.clone());
                    let admitted = match &parent_target_route {
                        Some(parent_route) => {
                            self.route_validator.admit_child(parent_route, &child.name)
                        }
                        None => self.route_validator.admit_root(
                            &join_rel(&self.target_roots[pending.lane], &child.relative),
                            self.config.route_validation,
                        ),
                    };
                    match admitted {
                        Ok(route) => target_route = Some(route),
                        Err(err) => {
                            newly_failed.push((
                                pending.lane,
                                LaneError::from_inspect(
                                    "admit_route(target)",
                                    &child.relative,
                                    Arc::new(err),
                                ),
                            ));
                        }
                    }
                }
            }

            child_lanes.push(OpenLaneFrame {
                lane: pending.lane,
                sides: pending.sides,
                context: pending.context,
                state: pending.state,
                acc: pending.acc,
                target_route,
                pruned_children: 0,
                caller_pruned_children: 0,
                stopped_paired_children: 0,
                focused_scope: false,
                visited: false,
            });
        }

        self.stack.push(ActiveFrame {
            relative: child.relative,
            source_route: child_source_route,
            unvisited: true,
            lanes: child_lanes,
            pending_children: Vec::new(),
        });

        for (lane, err) in newly_failed {
            self.mark_lane_failed(lane, err, 0);
        }
        self.recompute_active_routes();
    }

    fn observe_top_frame(
        &mut self,
    ) -> diff_dirs_tree_inspect::observation::GroupObservation<P::Context> {
        #[cfg(feature = "parallel")]
        if let Some(obs) = self.pending_prefetched_top.take() {
            return obs;
        }

        #[cfg(feature = "parallel")]
        if let Some((max_candidates, seal_target)) = self
            .prefetch
            .as_ref()
            .map(|p| (p.remaining_speculative_capacity(), p.seal_target_prefetch()))
        {
            let demand_job = {
                let frame = self.stack.last().expect("non-empty stack");
                let mut lanes: Vec<crate::walker_prefetch::PrefetchJobLane<P::Context>> = frame
                    .lanes
                    .iter()
                    .filter(|l| matches!(self.outcomes[l.lane], LaneOutcome::Active))
                    .map(|l| crate::walker_prefetch::PrefetchJobLane {
                        lane: l.lane,
                        sides: l.sides,
                        context: l.context.clone(),
                        parent_target_route: None,
                        target_route: l.target_route.clone(),
                    })
                    .collect();
                lanes.sort_by_key(|l| l.lane);
                crate::walker_prefetch::PrefetchJob {
                    relative: frame.relative.clone(),
                    name: None,
                    parent_source_route: None,
                    source_route: frame.source_route.clone(),
                    lanes,
                }
            };

            let stack_candidates =
                self.collect_prefetch_stack_candidates(max_candidates, seal_target);

            if let Some(prefetch) = &mut self.prefetch {
                return prefetch.run_epoch(
                    &self.policy,
                    self.source_root.as_deref(),
                    &self.target_roots,
                    &self.config.input,
                    self.config.route_validation,
                    &self.route_validator,
                    &self.resources,
                    &self.counters,
                    #[cfg(feature = "phase-diagnostics")]
                    self.config.phases.as_ref(),
                    demand_job,
                    stack_candidates,
                );
            }
        }

        let frame = self.stack.last().expect("non-empty stack");
        let relative = frame.relative.clone();
        let source_route = frame.source_route.clone();

        let requests: Vec<GroupLaneRequest<'_, P::Context>> = frame
            .lanes
            .iter()
            .filter(|l| matches!(self.outcomes[l.lane], LaneOutcome::Active))
            .map(|l| GroupLaneRequest {
                lane: l.lane,
                sides: l.sides,
                context: l.context.clone(),
                target_root: &self.target_roots[l.lane],
                target_route: l.target_route.clone(),
            })
            .collect();

        #[cfg(feature = "phase-diagnostics")]
        {
            match self.source_root.as_deref() {
                Some(source_root_path) => observe_group_with_phases(
                    &self.policy,
                    source_root_path,
                    &relative,
                    source_route,
                    requests,
                    &self.config.input,
                    self.config.execution,
                    Arc::clone(&self.resources),
                    Arc::clone(&self.counters),
                    self.config.phases.as_ref(),
                ),
                None => observe_peer_group_with_phases(
                    &self.policy,
                    &relative,
                    requests,
                    &self.config.input,
                    self.config.execution,
                    Arc::clone(&self.resources),
                    Arc::clone(&self.counters),
                    self.config.phases.as_ref(),
                ),
            }
        }
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            match self.source_root.as_deref() {
                Some(source_root_path) => observe_group(
                    &self.policy,
                    source_root_path,
                    &relative,
                    source_route,
                    requests,
                    &self.config.input,
                    self.config.execution,
                    Arc::clone(&self.resources),
                    Arc::clone(&self.counters),
                ),
                None => observe_peer_group(
                    &self.policy,
                    &relative,
                    requests,
                    &self.config.input,
                    self.config.execution,
                    Arc::clone(&self.resources),
                    Arc::clone(&self.counters),
                ),
            }
        }
    }

    fn validate_peer_commit(&self, plan: &CommitPlan<P::Context, S, A>) -> Result<(), WalkerError> {
        if self.source_root.is_some() {
            return Ok(());
        }
        for lane_commit in &plan.lanes {
            if !matches!(
                self.outcomes.get(lane_commit.lane),
                Some(LaneOutcome::Active)
            ) {
                continue;
            }
            for child in &lane_commit.child_descents {
                if child.sides.source {
                    return Err(WalkerError::Policy(PolicyError::new(format!(
                        "peer lane {} requested child descent {:?} with sides.source == true in peer-only Walker",
                        lane_commit.lane, child.name
                    ))));
                }
            }
        }
        Ok(())
    }

    fn commit_current_group(&mut self, plan: CommitPlan<P::Context, S, A>) {
        // Drop the live fact slab FIRST (`active_live_batches` returns to 0 immediately!).
        let group = self.live_group.take().expect("live group on commit");
        self.metrics.active_live_batches = self.metrics.active_live_batches.saturating_sub(1);
        self.metrics.groups_committed += 1;

        let top = self.stack.last_mut().expect("active top frame");
        top.unvisited = false;
        let parent_rel = top.relative.clone();

        let group_is_focused = group.is_focused();
        for (lane_id, pruned) in group.pruned_names_by_lane() {
            if let Some(open) = top.lanes.iter_mut().find(|l| l.lane == lane_id) {
                open.pruned_children += pruned;
                open.focused_scope |= group_is_focused;
                if matches!(self.outcomes.get(lane_id), Some(LaneOutcome::Active))
                    && let Some(obs) = group.lane(lane_id)
                {
                    let stopped = count_stopped_paired_dirs_for_lane(&obs, &plan.lanes, lane_id);
                    open.stopped_paired_children += stopped;
                }
            }
        }
        drop(group);

        // Group chosen child descents by child name in deterministic native-byte order,
        // ignoring any lane that failed during this `GroupVisit`.
        type ChildGroup<C, S, A> = (OsString, Vec<PendingLane<C, S, A>>);
        let mut grouped_children: BTreeMap<Vec<u8>, ChildGroup<P::Context, S, A>> = BTreeMap::new();
        for lane_commit in plan.lanes {
            if !matches!(
                self.outcomes.get(lane_commit.lane),
                Some(LaneOutcome::Active)
            ) {
                continue;
            }
            if let Some(open) = top.lanes.iter_mut().find(|l| l.lane == lane_commit.lane) {
                open.pruned_children += lane_commit.extra_pruned_children;
                open.caller_pruned_children += lane_commit.extra_pruned_children;
            }
            for child in lane_commit.child_descents {
                if !child.sides.any() {
                    continue;
                }
                let key = child.name.as_encoded_bytes().to_vec();
                let entry = grouped_children
                    .entry(key)
                    .or_insert_with(|| (child.name.clone(), Vec::new()));
                entry.1.push(PendingLane {
                    lane: lane_commit.lane,
                    sides: child.sides,
                    context: child.context,
                    state: child.state,
                    acc: child.acc,
                });
            }
        }

        // Store pending child edges in REVERSE native-byte order so `.pop()` enters
        // native-name-first — WITHOUT admitting any child `AdmittedRoute`s yet!
        #[cfg(feature = "parallel")]
        let committed_child_names: Option<BTreeSet<Vec<u8>>> = if self.prefetch.is_some() {
            Some(grouped_children.keys().cloned().collect())
        } else {
            None
        };

        for (_, (name, mut pending)) in grouped_children.into_iter().rev() {
            pending.sort_by_key(|p| p.lane);
            let child_rel = if parent_rel.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                parent_rel.join(&name)
            };
            top.pending_children.push(PendingChildFrame {
                name,
                relative: child_rel,
                lanes: pending,
            });
        }

        #[cfg(feature = "parallel")]
        if let Some(allowed) = committed_child_names {
            self.prune_prefetch_below_commit(&parent_rel, &allowed);
        }
    }

    #[cfg(feature = "parallel")]
    fn collect_prefetch_stack_candidates(
        &self,
        max_count: usize,
        seal_target: bool,
    ) -> Vec<crate::walker_prefetch::PrefetchJob<P::Context>> {
        if max_count == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(max_count);
        for frame in self.stack.iter().rev() {
            for child in frame.pending_children.iter().rev() {
                if out.len() >= max_count {
                    return out;
                }
                let mut lanes: Vec<crate::walker_prefetch::PrefetchJobLane<P::Context>> = child
                    .lanes
                    .iter()
                    .filter(|l| matches!(self.outcomes[l.lane], LaneOutcome::Active))
                    .map(|l| {
                        let parent_target_route = frame
                            .lanes
                            .iter()
                            .find(|pl| pl.lane == l.lane)
                            .and_then(|pl| pl.target_route.clone());
                        crate::walker_prefetch::PrefetchJobLane {
                            lane: l.lane,
                            sides: l.sides,
                            context: l.context.clone(),
                            parent_target_route,
                            target_route: None,
                        }
                    })
                    .collect();
                if lanes.is_empty() {
                    continue;
                }
                if seal_target && lanes.iter().any(|l| l.sides.target) {
                    continue;
                }
                lanes.sort_by_key(|l| l.lane);
                out.push(crate::walker_prefetch::PrefetchJob {
                    relative: child.relative.clone(),
                    name: Some(child.name.clone()),
                    parent_source_route: frame.source_route.clone(),
                    source_route: None,
                    lanes,
                });
            }
        }
        out
    }

    #[cfg(feature = "parallel")]
    fn prune_unreachable_prefetch(&mut self) {
        let Some(prefetch) = &mut self.prefetch else {
            return;
        };
        let mut roots = Vec::new();
        for frame in &self.stack {
            for child in &frame.pending_children {
                roots.push(child.relative.clone());
            }
        }
        prefetch.retain_reachable(&roots);
    }

    #[cfg(feature = "parallel")]
    fn prune_prefetch_below_commit(
        &mut self,
        parent_rel: &Path,
        committed_child_names: &BTreeSet<Vec<u8>>,
    ) {
        let Some(prefetch) = &mut self.prefetch else {
            return;
        };
        prefetch.retain_matching_commit(parent_rel, committed_child_names);
    }
}

fn count_stopped_paired_dirs_for_lane<C, S, A>(
    obs: &ObservedLane<'_, C>,
    lane_commits: &[LaneCommit<C, S, A>],
    lane_id: usize,
) -> usize {
    if obs.sides() != Sides::BOTH || obs.is_empty() {
        return 0;
    }
    let mut first_match: Option<&[ChildChoice<C, S, A>]> = None;
    let mut multiple_matches = false;
    for lc in lane_commits {
        if lc.lane == lane_id {
            if first_match.is_none() {
                first_match = Some(&lc.child_descents);
            } else {
                multiple_matches = true;
                break;
            }
        }
    }
    if multiple_matches {
        return (0..obs.len())
            .filter(|&i| {
                if !obs.entry_summary(i).is_paired_directory() {
                    return false;
                }
                let name_bytes = obs.entry_name(i).as_encoded_bytes();
                !lane_commits.iter().any(|lc| {
                    lc.lane == lane_id
                        && lc.child_descents.iter().any(|c| {
                            c.sides == Sides::BOTH && c.name.as_encoded_bytes() == name_bytes
                        })
                })
            })
            .count();
    }
    count_stopped_paired_dirs(obs, first_match.unwrap_or(&[]))
}

fn count_stopped_paired_dirs<C, S, A>(
    obs: &ObservedLane<'_, C>,
    child_descents: &[ChildChoice<C, S, A>],
) -> usize {
    if child_descents.is_empty() {
        return (0..obs.len())
            .filter(|&i| obs.entry_summary(i).is_paired_directory())
            .count();
    }
    let descents_sorted = child_descents
        .windows(2)
        .all(|w| w[0].name.as_encoded_bytes() <= w[1].name.as_encoded_bytes());
    let mut stopped = 0usize;
    let mut cursor = 0usize;
    for i in 0..obs.len() {
        if !obs.entry_summary(i).is_paired_directory() {
            continue;
        }
        let name_bytes = obs.entry_name(i).as_encoded_bytes();
        let has_paired_descent = if descents_sorted {
            if cursor < child_descents.len()
                && child_descents[cursor].name.as_encoded_bytes() > name_bytes
            {
                cursor = child_descents.partition_point(|c| c.name.as_encoded_bytes() < name_bytes);
            }
            while cursor < child_descents.len()
                && child_descents[cursor].name.as_encoded_bytes() < name_bytes
            {
                cursor += 1;
            }
            let mut scan = cursor;
            let mut found = false;
            while scan < child_descents.len()
                && child_descents[scan].name.as_encoded_bytes() == name_bytes
            {
                if child_descents[scan].sides == Sides::BOTH {
                    found = true;
                    break;
                }
                scan += 1;
            }
            found
        } else {
            child_descents
                .iter()
                .any(|c| c.sides == Sides::BOTH && c.name.as_encoded_bytes() == name_bytes)
        };
        if !has_paired_descent {
            stopped += 1;
        }
    }
    stopped
}

#[cfg(feature = "experimental-continuation")]
fn admit_chained_route(
    route_validator: &RouteValidator,
    parent_route: Option<&Arc<AdmittedRoute>>,
    parent_rel: Option<&Path>,
    root: &Path,
    relative: &Path,
    validation: RouteValidation,
) -> Result<Arc<AdmittedRoute>, Error> {
    if let (Some(parent), Some(p_rel)) = (parent_route, parent_rel)
        && let Ok(rest) = relative.strip_prefix(p_rel)
    {
        let mut cur = Arc::clone(parent);
        let mut stepped = false;
        let mut all_normal = true;
        for comp in rest.components() {
            match comp {
                std::path::Component::Normal(name) => {
                    cur = route_validator.admit_child(&cur, name)?;
                    stepped = true;
                }
                _ => {
                    all_normal = false;
                    break;
                }
            }
        }
        if stepped && all_normal {
            return Ok(cur);
        }
    }
    route_validator.admit_root(&join_rel(root, relative), validation)
}

fn probe_root_optional(path: &Path) -> Result<Option<Metadata>, Error> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io {
            path: path.to_owned(),
            operation: "inspect root",
            source,
        }),
    }
}

fn join_rel(root: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}
