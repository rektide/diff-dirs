use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::cell::{
    AcquisitionCell, Available, Comparison, ComparisonRecipe, EntryView, SideDemands, SidePresence,
    SourceObservation,
};
use crate::fs::{EarlyHints, ExtentSharing, FsBackend, FsError, Kind, Side};
use crate::policy::{
    Assessment, ChildDescent, DirectoryInput, NameAdmission, ObservationPolicy, PolicyError, RootAdmission,
    RootBinding, ShapeInput, Sides,
};

/// Active-ancestry route node (Design Fork 5 preview for Slice 2).
/// Dropped automatically on postorder Finish/Cleanup so peak routes stay O(depth).
#[derive(Clone, Debug)]
pub struct RouteNode {
    pub parent: Option<Arc<RouteNode>>,
    pub name: OsString,
    pub relative: PathBuf,
}

impl RouteNode {
    pub fn root() -> Arc<Self> {
        Arc::new(Self {
            parent: None,
            name: OsString::new(),
            relative: PathBuf::new(),
        })
    }

    pub fn child(self: &Arc<Self>, name: OsString) -> Arc<Self> {
        let relative = if self.relative.as_os_str().is_empty() {
            PathBuf::from(&name)
        } else {
            self.relative.join(&name)
        };
        Arc::new(Self {
            parent: Some(Arc::clone(self)),
            name,
            relative,
        })
    }

    pub fn depth(&self) -> usize {
        let mut d = 1;
        let mut cur = self.parent.as_deref();
        while let Some(p) = cur {
            d += 1;
            cur = p.parent.as_deref();
        }
        d
    }
}

/// Live instrumentation proving Slice 1 retention invariants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WalkerMetrics {
    pub active_live_batches: usize,
    pub peak_live_batches: usize,
    pub queued_prepared_batches: usize,
    pub peak_queued_prepared_batches: usize,
    pub active_route_nodes: usize,
    pub peak_route_nodes: usize,
    pub groups_presented: usize,
    pub groups_committed: usize,
    pub uncommitted_drops: usize,
    pub finishes_emitted: usize,
    pub cleanups_emitted: usize,
}

/// Coverage status reported at postorder `Step::Finish`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Complete,
    Partial { pruned_children: usize },
}

/// Error belonging to one specific lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneError {
    pub stage: &'static str,
    pub relative: PathBuf,
    pub message: String,
}

impl LaneError {
    pub fn new(stage: &'static str, relative: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: message.into(),
        }
    }
}

/// Final per-lane outcome after the walk terminates.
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

/// Top-level walker error (fatal setup/usage error outside individual lane failures).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalkerError {
    Policy(PolicyError),
    Fs(FsError),
    InvalidLane(usize),
}

impl From<PolicyError> for WalkerError {
    fn from(e: PolicyError) -> Self {
        Self::Policy(e)
    }
}

impl From<FsError> for WalkerError {
    fn from(e: FsError) -> Self {
        Self::Fs(e)
    }
}

/// Per-lane configuration passed to `Walker::bind_roots`.
pub struct LaneSpec<S, A> {
    pub target_root: PathBuf,
    pub root_state: S,
    pub root_acc: A,
}

/// One lane's participation in a pending directory coordinate.
struct PendingLane<C, S, A> {
    lane: usize,
    sides: Sides,
    context: C,
    state: S,
    acc: A,
}

/// One active directory frame on the walker's DFS stack.
struct ActiveFrame<C, S, A> {
    route: Arc<RouteNode>,
    /// True before this group has been committed (or while re-presented after uncommitted drop).
    unvisited: bool,
    /// Lanes currently open at this coordinate (in deterministic lane index order).
    lanes: Vec<OpenLaneFrame<C, S, A>>,
}

struct OpenLaneFrame<C, S, A> {
    lane: usize,
    sides: Sides,
    context: C,
    state: S,
    acc: A,
    pruned_children: usize,
}

/// Internal per-entry live cell storage within the single active group slab.
struct LiveEntrySlot {
    name: OsString,
    rel: PathBuf,
    donor: SourceObservation<Option<AcquisitionCell>>,
    targets: BTreeMap<usize, AcquisitionCell>,
    extents: BTreeMap<usize, Available<ExtentSharing>>,
}

/// Per-lane materialized observation summary within the single live group slab.
struct LiveLaneData<C> {
    lane: usize,
    sides: Sides,
    context: C,
    entries: Vec<LiveLaneEntry<C>>,
    pruned_names: usize,
}

struct LiveLaneEntry<C> {
    slot_idx: usize,
    demand: SideDemands,
    comparison: Comparison,
    omitted: bool,
    default_descent: Option<ChildDescent<C>>,
}

/// The single live fact slab. Strictly at most 1 exists at any point (`active_live_batches <= 1`),
/// and it is dropped immediately on `GroupVisit::commit()` or uncommitted `GroupVisit::drop()`.
struct LiveSlab<C> {
    route: Arc<RouteNode>,
    slots: Vec<LiveEntrySlot>,
    lanes: Vec<LiveLaneData<C>>,
}

/// What a consumer returns for one lane when committing a `GroupVisit`.
pub struct LaneCommit<C, S, A> {
    pub lane: usize,
    pub child_descents: Vec<ChildChoice<C, S, A>>,
    pub extra_pruned_children: usize,
}

/// Consumer's explicit descent choice for one child directory in a lane.
pub struct ChildChoice<C, S, A> {
    pub name: OsString,
    pub sides: Sides,
    pub context: C,
    pub state: S,
    pub acc: A,
}

/// Commit plan passed to `GroupVisit::commit()`.
pub struct CommitPlan<C, S, A> {
    pub lanes: Vec<LaneCommit<C, S, A>>,
}

impl<C, S, A> Default for CommitPlan<C, S, A> {
    fn default() -> Self {
        Self { lanes: Vec::new() }
    }
}

/// Borrowed view of one participating lane inside `GroupVisit`.
pub struct ObservedLane<'a, C> {
    slab: &'a LiveSlab<C>,
    lane_pos: usize,
}

impl<'a, C> ObservedLane<'a, C> {
    pub fn lane(&self) -> usize {
        self.slab.lanes[self.lane_pos].lane
    }

    pub fn relative(&self) -> &'a Path {
        &self.slab.route.relative
    }

    pub fn sides(&self) -> Sides {
        self.slab.lanes[self.lane_pos].sides
    }

    pub fn context(&self) -> &'a C {
        &self.slab.lanes[self.lane_pos].context
    }

    pub fn pruned_names(&self) -> usize {
        self.slab.lanes[self.lane_pos].pruned_names
    }

    pub fn len(&self) -> usize {
        self.slab.lanes[self.lane_pos].entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn entry(&self, idx: usize) -> EntryView<'a> {
        let lane_data = &self.slab.lanes[self.lane_pos];
        let le = &lane_data.entries[idx];
        let slot = &self.slab.slots[le.slot_idx];

        let source = match &slot.donor {
            SourceObservation::NotRequested => SourceObservation::NotRequested,
            SourceObservation::Observed(None) => SourceObservation::Observed(None),
            SourceObservation::Observed(Some(cell)) => {
                SourceObservation::Observed(Some(cell.masked_view(le.demand.source)))
            }
        };

        let target = slot
            .targets
            .get(&lane_data.lane)
            .map(|cell| cell.masked_view(le.demand.target));

        let extents = if le.demand.extents {
            slot.extents
                .get(&lane_data.lane)
                .copied()
                .unwrap_or(Available::NotRequested)
        } else {
            Available::NotRequested
        };

        EntryView {
            index: idx,
            name: &slot.name,
            rel: &slot.rel,
            source,
            target,
            comparison: le.comparison,
            extents,
            omitted: le.omitted,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = EntryView<'a>> {
        (0..self.len()).map(move |i| self.entry(i))
    }

    pub fn default_descent(&self, idx: usize) -> Option<&'a ChildDescent<C>> {
        self.slab.lanes[self.lane_pos].entries[idx]
            .default_descent
            .as_ref()
    }
}

/// Mutable, demand-enrichable view of one participating lane inside `GroupVisit`.
///
/// Allows an optional `EffectPolicy` (in a downstream sync crate) to enrich execution-only
/// demands like `literal_link` or `attributes` on the SAME live `AcquisitionCell`s without
/// leaking those facts or errors into any other lane's masked view.
pub struct EnrichableLane<'a, C, B: FsBackend> {
    slab: &'a mut LiveSlab<C>,
    fs: &'a B,
    lane_pos: usize,
}

impl<'a, C, B: FsBackend> EnrichableLane<'a, C, B> {
    pub fn lane(&self) -> usize {
        self.slab.lanes[self.lane_pos].lane
    }

    pub fn relative(&self) -> &Path {
        &self.slab.route.relative
    }

    pub fn sides(&self) -> Sides {
        self.slab.lanes[self.lane_pos].sides
    }

    pub fn context(&self) -> &C {
        &self.slab.lanes[self.lane_pos].context
    }

    pub fn len(&self) -> usize {
        self.slab.lanes[self.lane_pos].entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn as_observed(&self) -> ObservedLane<'_, C> {
        ObservedLane {
            slab: self.slab,
            lane_pos: self.lane_pos,
        }
    }

    pub fn entry(&self, idx: usize) -> EntryView<'_> {
        self.as_observed().entry(idx)
    }

    pub fn default_descent(&self, idx: usize) -> Option<&ChildDescent<C>> {
        self.slab.lanes[self.lane_pos].entries[idx]
            .default_descent
            .as_ref()
    }

    /// Enrich `literal_link` on the shared donor `AcquisitionCell` strictly for this lane.
    pub fn enrich_donor_link(&mut self, entry_idx: usize) -> Result<PathBuf, FsError> {
        let lane_data = &mut self.slab.lanes[self.lane_pos];
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.source.literal_link = true;
        let slot = &mut self.slab.slots[entry.slot_idx];
        match &mut slot.donor {
            SourceObservation::Observed(Some(cell)) => {
                cell.ensure_link(self.fs).map(|p| p.to_path_buf())
            }
            SourceObservation::Observed(None) => Err(FsError::injected(
                "read_link",
                &slot.rel,
                "donor entry absent",
            )),
            SourceObservation::NotRequested => Err(FsError::injected(
                "read_link",
                &slot.rel,
                "donor observation was NotRequested",
            )),
        }
    }

    /// Enrich `attributes` on the shared donor `AcquisitionCell` strictly for this lane.
    pub fn enrich_donor_attributes(&mut self, entry_idx: usize) -> Result<Option<crate::fs::FileMeta>, FsError> {
        let lane_data = &mut self.slab.lanes[self.lane_pos];
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.source.attributes = true;
        let slot = &mut self.slab.slots[entry.slot_idx];
        match &mut slot.donor {
            SourceObservation::Observed(Some(cell)) => {
                cell.ensure_metadata(self.fs).map(|opt| opt.cloned())
            }
            _ => Ok(None),
        }
    }
}

/// Lending pull step returned by `Walker::next_step()`.
///
/// 3-variant design (Design Fork 3):
/// - `Group(GroupVisit)`: live pre-order observation of one directory across participating lanes.
/// - `Finish(DirFinish)`: postorder completion for one `(lane, coordinate)` after all children succeed.
/// - `Cleanup(CleanupFrame)`: mandatory postorder unwinding of open `FrameState` on lane failure;
///   guarantees a failed lane NEVER receives `Finish` for unfinished ancestors and preserves
///   both primary and secondary cleanup errors.
pub enum Step<'w, P: ObservationPolicy, S, A, B: FsBackend> {
    Group(GroupVisit<'w, P, S, A, B>),
    Finish(DirFinish<'w, P::Context, S, A>),
    Cleanup(CleanupFrame<'w, P::Context, S, A>),
}

/// Live borrowed group visit.
///
/// Uncommitted drop semantics: dropping `GroupVisit` without calling `commit()` drops the
/// live fact slab (`active_live_batches` returns to 0) and leaves the directory coordinate
/// un-advanced on top of the stack so the next `next_step()` re-presents it (or the caller
/// may explicitly call `walker.abort_lane` / `walker.abort_all`). Drop NEVER silently
/// advances, mutates, or emits `Step::Finish`.
pub struct GroupVisit<'w, P: ObservationPolicy, S, A, B: FsBackend> {
    walker: &'w mut Walker<P, S, A, B>,
    committed: bool,
}

impl<'w, P: ObservationPolicy, S, A, B: FsBackend> GroupVisit<'w, P, S, A, B> {
    pub fn relative(&self) -> &Path {
        &self.walker.live_slab.as_ref().expect("live slab").route.relative
    }

    pub fn route(&self) -> &Arc<RouteNode> {
        &self.walker.live_slab.as_ref().expect("live slab").route
    }

    pub fn participating_lanes(&self) -> Vec<usize> {
        self.walker
            .live_slab
            .as_ref()
            .expect("live slab")
            .lanes
            .iter()
            .map(|l| l.lane)
            .collect()
    }

    pub fn lane(&self, lane: usize) -> Option<ObservedLane<'_, P::Context>> {
        let slab = self.walker.live_slab.as_ref().expect("live slab");
        let pos = slab.lanes.iter().position(|l| l.lane == lane)?;
        Some(ObservedLane { slab, lane_pos: pos })
    }

    pub fn lane_mut(&mut self, lane: usize) -> Option<EnrichableLane<'_, P::Context, B>> {
        let slab = self.walker.live_slab.as_mut().expect("live slab");
        let pos = slab.lanes.iter().position(|l| l.lane == lane)?;
        Some(EnrichableLane {
            slab,
            fs: &self.walker.fs,
            lane_pos: pos,
        })
    }

    pub fn lane_state_mut(&mut self, lane: usize) -> Option<&mut S> {
        let frame = self.walker.stack.last_mut()?;
        frame.lanes.iter_mut().find(|l| l.lane == lane).map(|l| &mut l.state)
    }

    pub fn lane_acc_mut(&mut self, lane: usize) -> Option<&mut A> {
        let frame = self.walker.stack.last_mut()?;
        frame.lanes.iter_mut().find(|l| l.lane == lane).map(|l| &mut l.acc)
    }

    pub fn metrics(&self) -> WalkerMetrics {
        self.walker.metrics
    }

    /// Late execution demand enrichment on the SAME live donor `AcquisitionCell` for one lane.
    ///
    /// Cross-lane isolation contract:
    /// - Updates ONLY `lane`'s demand mask (`literal_link = true`).
    /// - If `read_link` fails, the error is stored ONLY in `cell.link`; other lanes'
    ///   `kind`/`attributes`/`StatKey` views remain completely unpoisoned.
    /// - If `read_link` succeeds, other lanes that did not demand `literal_link` STILL see
    ///   `Available::NotRequested`.
    pub fn enrich_donor_link(&mut self, lane: usize, entry_idx: usize) -> Result<PathBuf, FsError> {
        let slab = self.walker.live_slab.as_mut().expect("live slab");
        let lane_data = slab
            .lanes
            .iter_mut()
            .find(|l| l.lane == lane)
            .expect("valid lane");
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.source.literal_link = true;
        let slot = &mut slab.slots[entry.slot_idx];
        match &mut slot.donor {
            SourceObservation::Observed(Some(cell)) => {
                cell.ensure_link(&self.walker.fs).map(|p| p.to_path_buf())
            }
            SourceObservation::Observed(None) => Err(FsError::injected(
                "read_link",
                &slot.rel,
                "donor entry absent",
            )),
            SourceObservation::NotRequested => Err(FsError::injected(
                "read_link",
                &slot.rel,
                "donor observation was NotRequested",
            )),
        }
    }

    /// Late execution demand enrichment for donor metadata on the same live cell.
    pub fn enrich_donor_attributes(&mut self, lane: usize, entry_idx: usize) -> Result<Option<crate::fs::FileMeta>, FsError> {
        let slab = self.walker.live_slab.as_mut().expect("live slab");
        let lane_data = slab
            .lanes
            .iter_mut()
            .find(|l| l.lane == lane)
            .expect("valid lane");
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.source.attributes = true;
        let slot = &mut slab.slots[entry.slot_idx];
        match &mut slot.donor {
            SourceObservation::Observed(Some(cell)) => {
                cell.ensure_metadata(&self.walker.fs).map(|opt| opt.cloned())
            }
            _ => Ok(None),
        }
    }

    /// Mark one lane as failed during this group visit. Its open frames (including this one)
    /// will unwind in strict postorder via `Step::Cleanup` and NEVER receive `Step::Finish`.
    /// Other lanes in the same group remain completely unaffected.
    pub fn fail_lane(&mut self, lane: usize, error: LaneError, visible_completed: usize) {
        self.walker.mark_lane_failed(lane, error, visible_completed);
    }

    /// Commit descent choices, drop the live fact slab (`active_live_batches -> 0`),
    /// and push compact child edges onto the DFS stack.
    pub fn commit(mut self, plan: CommitPlan<P::Context, S, A>) {
        self.committed = true;
        self.walker.commit_current_group(plan);
    }
}

impl<P: ObservationPolicy, S, A, B: FsBackend> Drop for GroupVisit<'_, P, S, A, B> {
    fn drop(&mut self) {
        if !self.committed {
            // Uncommitted drop: drop live fact slab so active_live_batches returns to 0,
            // leave the current frame unvisited/pending, never advance or emit Finish.
            if self.walker.live_slab.take().is_some() {
                self.walker.metrics.active_live_batches =
                    self.walker.metrics.active_live_batches.saturating_sub(1);
            }
            self.walker.metrics.uncommitted_drops += 1;
        }
    }
}

/// Postorder completion for one `(lane, coordinate)`.
pub struct DirFinish<'w, C, S, A> {
    pub lane: usize,
    pub relative: PathBuf,
    pub context: C,
    pub state: S,
    pub acc: A,
    pub coverage: Coverage,
    pub parent_acc: Option<&'w mut A>,
    pub parent_state: Option<&'w mut S>,
    lane_failed_hook: &'w mut Option<(usize, LaneError, usize)>,
}

impl<C, S, A> DirFinish<'_, C, S, A> {
    /// If finalization itself (e.g., `chmod` or atomic root publish) fails during `Finish`,
    /// report the failure so all remaining open ancestor frames unwind via `Step::Cleanup`
    /// instead of receiving a false `Step::Finish`.
    pub fn fail_finalization(&mut self, error: LaneError, visible_completed: usize) {
        *self.lane_failed_hook = Some((self.lane, error, visible_completed));
    }
}

/// Mandatory postorder cleanup frame for a failed lane.
pub struct CleanupFrame<'w, C, S, A> {
    pub lane: usize,
    pub relative: PathBuf,
    pub context: C,
    pub state: S,
    pub acc: A,
    /// `true` if the lane had entered this coordinate (`GroupVisit` presented);
    /// `false` if this frame was a pre-opened pending sibling on the stack whose
    /// `FrameState` was created at parent commit time and still requires explicit cleanup.
    pub was_visited: bool,
    pub primary_error: LaneError,
    pub parent_state: Option<&'w mut S>,
    outcome: &'w mut LaneOutcome,
}

impl<C, S, A> CleanupFrame<'_, C, S, A> {
    /// Preserve a secondary cleanup error alongside the primary failure (a destructor alone
    /// cannot deliver this report).
    pub fn record_secondary_error(&mut self, err: LaneError) {
        if let LaneOutcome::Failed {
            secondary_cleanup, ..
        } = self.outcome
        {
            secondary_cleanup.push(err);
        }
    }

    /// Update the lane's honest visible completed count (e.g., 0 for unpublished private stage,
    /// non-zero for earlier visible mutations).
    pub fn set_visible_completed(&mut self, count: usize) {
        if let LaneOutcome::Failed {
            visible_completed, ..
        } = self.outcome
        {
            *visible_completed = count;
        }
    }
}

/// Neutral source-to-many pull-step traversal engine.
pub struct Walker<P: ObservationPolicy, S, A, B: FsBackend> {
    policy: P,
    fs: B,
    source_root: PathBuf,
    target_roots: Vec<PathBuf>,
    input: DirectoryInput,
    stack: Vec<ActiveFrame<P::Context, S, A>>,
    live_slab: Option<LiveSlab<P::Context>>,
    outcomes: Vec<LaneOutcome>,
    /// Lanes currently unwinding open frames via `Step::Cleanup`.
    unwinding_lanes: BTreeSet<usize>,
    /// Deferred failure reported during a `Step::Finish` arm.
    pending_finish_failure: Option<(usize, LaneError, usize)>,
    metrics: WalkerMetrics,
}

impl<P: ObservationPolicy, S, A, B: FsBackend> Walker<P, S, A, B> {
    /// Explicit root binding before the first directory listing (no fake 1-slot `RootGated`).
    pub fn bind_roots(
        policy: P,
        fs: B,
        source_root: PathBuf,
        lanes: Vec<LaneSpec<S, A>>,
        input: DirectoryInput,
    ) -> Result<Self, WalkerError> {
        let source_kind = fs
            .lstat(Side::Donor, Path::new(""), &source_root)?
            .map(|m| m.kind);

        let mut target_roots = Vec::with_capacity(lanes.len());
        let mut outcomes = Vec::with_capacity(lanes.len());
        let mut root_lanes = Vec::new();

        for (idx, spec) in lanes.into_iter().enumerate() {
            let target_kind = fs
                .lstat(Side::Target(idx), Path::new(""), &spec.target_root)?
                .map(|m| m.kind);
            let admission = policy.bind_root(RootBinding {
                lane: idx,
                source_root: &source_root,
                target_root: &spec.target_root,
                source_kind,
                target_kind,
            })?;
            target_roots.push(spec.target_root);
            match admission {
                RootAdmission::Enter { context, sides } => {
                    outcomes.push(LaneOutcome::Active);
                    root_lanes.push(OpenLaneFrame {
                        lane: idx,
                        sides,
                        context,
                        state: spec.root_state,
                        acc: spec.root_acc,
                        pruned_children: 0,
                    });
                }
                RootAdmission::Prune => {
                    outcomes.push(LaneOutcome::PrunedAtRoot);
                }
            }
        }

        let mut stack = Vec::new();
        let mut metrics = WalkerMetrics::default();
        if !root_lanes.is_empty() {
            stack.push(ActiveFrame {
                route: RouteNode::root(),
                unvisited: true,
                lanes: root_lanes,
            });
            metrics.active_route_nodes = 1;
            metrics.peak_route_nodes = 1;
        }

        Ok(Self {
            policy,
            fs,
            source_root,
            target_roots,
            input,
            stack,
            live_slab: None,
            outcomes,
            unwinding_lanes: BTreeSet::new(),
            pending_finish_failure: None,
            metrics,
        })
    }

    pub fn fs(&self) -> &B {
        &self.fs
    }

    pub fn metrics(&self) -> WalkerMetrics {
        self.metrics
    }

    pub fn lane_outcome(&self, lane: usize) -> Option<&LaneOutcome> {
        self.outcomes.get(lane)
    }

    pub fn outcomes(&self) -> &[LaneOutcome] {
        &self.outcomes
    }

    /// Explicitly abort one lane outside a `GroupVisit`; subsequent `next_step()` calls
    /// unwind its open frames via `Step::Cleanup`.
    pub fn abort_lane(&mut self, lane: usize, error: LaneError, visible_completed: usize) {
        self.mark_lane_failed(lane, error, visible_completed);
    }

    /// Explicitly abort all active lanes.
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

    /// Pull the next deterministic step:
    /// 1. First unwind any failed lanes in strict postorder via `Step::Cleanup`.
    /// 2. If the top frame is unvisited, observe it once (shared donor listing) and yield `Step::Group`.
    /// 3. If the top frame is already visited (all children completed), yield postorder `Step::Finish`
    ///    for each remaining healthy lane in lane order, then pop the frame and release its `RouteNode`.
    pub fn next_step(&mut self) -> Result<Option<Step<'_, P, S, A, B>>, WalkerError> {
        // Apply any failure recorded during the previous `Step::Finish`.
        if let Some((lane, err, visible)) = self.pending_finish_failure.take() {
            self.mark_lane_failed(lane, err, visible);
        }

        loop {
            // Priority 1: unwind failed lanes postorder (innermost open frame first).
            if let Some(&unwind_lane) = self.unwinding_lanes.iter().next() {
                if let Some(frame_idx) = self
                    .stack
                    .iter()
                    .rposition(|f| f.lanes.iter().any(|l| l.lane == unwind_lane))
                {
                    let route = Arc::clone(&self.stack[frame_idx].route);
                    let was_visited = !self.stack[frame_idx].unvisited;
                    let pos = self.stack[frame_idx]
                        .lanes
                        .iter()
                        .position(|l| l.lane == unwind_lane)
                        .expect("found");
                    let open = self.stack[frame_idx].lanes.remove(pos);

                    // Prune empty frames if unwinding cleared the last lane in a frame.
                    // Keep index alignment by popping only from the top after borrowing parent_state.
                    // Wait: we must borrow parent_state safely! Let's pop empty top frames first ONLY
                    // if frame_idx is not needed; actually we only remove from frame_idx, and if
                    // frame_idx is now empty we clean it up on the next loop iteration (before checking
                    // unvisited).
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
                        relative: route.relative.clone(),
                        context: open.context,
                        state: open.state,
                        acc: open.acc,
                        was_visited,
                        primary_error,
                        parent_state,
                        outcome: &mut self.outcomes[unwind_lane],
                    })));
                } else {
                    // All open frames for this failed lane have been cleaned up.
                    self.unwinding_lanes.remove(&unwind_lane);
                    continue;
                }
            }

            // Pop any frames that now have zero remaining lanes (e.g., after unwinding or finishing).
            while let Some(top) = self.stack.last() {
                if top.lanes.is_empty() {
                    self.stack.pop();
                    self.metrics.active_route_nodes = self.stack.len();
                } else {
                    break;
                }
            }

            let Some(top) = self.stack.last() else {
                return Ok(None);
            };

            if top.unvisited {
                // Build the single live observation slab for the top frame's active lanes.
                let slab = self.observe_top_frame()?;
                // If all lanes in this frame failed during observation (e.g. readdir error),
                // loop back to emit their `Step::Cleanup` without yielding an empty `GroupVisit`.
                if slab.lanes.is_empty() {
                    continue;
                }
                self.live_slab = Some(slab);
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

            // Top frame has been visited and all its child frames have completed:
            // emit postorder `Step::Finish` for the next lane in deterministic lane order.
            let frame_idx = self.stack.len() - 1;
            let route = Arc::clone(&self.stack[frame_idx].route);
            let open = self.stack[frame_idx].lanes.remove(0);
            let lane = open.lane;

            if frame_idx == 0 && matches!(self.outcomes[lane], LaneOutcome::Active) {
                self.outcomes[lane] = LaneOutcome::Completed;
            }

            let coverage = if open.pruned_children == 0 {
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
                    Some(parent) => (Some(&mut parent.acc), Some(&mut parent.state)),
                    None => (None, None),
                }
            } else {
                (None, None)
            };

            self.metrics.finishes_emitted += 1;
            return Ok(Some(Step::Finish(DirFinish {
                lane,
                relative: route.relative.clone(),
                context: open.context,
                state: open.state,
                acc: open.acc,
                coverage,
                parent_acc,
                parent_state,
                lane_failed_hook: &mut self.pending_finish_failure,
            })));
        }
    }

    fn observe_top_frame(&mut self) -> Result<LiveSlab<P::Context>, WalkerError> {
        let frame = self.stack.last().expect("non-empty stack");
        let route = Arc::clone(&frame.route);
        let rel = route.relative.clone();

        // Snapshot active lanes in this frame.
        let lane_snapshots: Vec<(usize, Sides, P::Context)> = frame
            .lanes
            .iter()
            .filter(|l| matches!(self.outcomes[l.lane], LaneOutcome::Active))
            .map(|l| (l.lane, l.sides, l.context.clone()))
            .collect();

        // Discover child names once across participating lanes (either physical or declared).
        enum SlotBuild {
            Physical {
                donor_early: Option<EarlyHints>,
                target_early: BTreeMap<usize, EarlyHints>,
            },
            Declared {
                source_requested: bool,
                target_requested: bool,
            },
        }

        let mut union_map: BTreeMap<OsString, SlotBuild> = BTreeMap::new();
        let mut healthy_lanes: Vec<(usize, Sides, P::Context)> = Vec::new();

        match &self.input {
            DirectoryInput::Physical => {
                // List donor AT MOST ONCE for all lanes needing source!
                let any_source = lane_snapshots.iter().any(|(_, s, _)| s.source);
                let mut donor_err: Option<FsError> = None;
                if any_source {
                    let donor_dir = join_rel(&self.source_root, &rel);
                    match self.fs.read_dir(Side::Donor, &rel, &donor_dir) {
                        Ok(items) => {
                            for item in items {
                                union_map.insert(
                                    item.name,
                                    SlotBuild::Physical {
                                        donor_early: Some(item.early),
                                        target_early: BTreeMap::new(),
                                    },
                                );
                            }
                        }
                        Err(e) => {
                            donor_err = Some(e);
                        }
                    }
                }

                for (lane, sides, ctx) in lane_snapshots {
                    if sides.source
                        && let Some(err) = &donor_err
                    {
                        self.mark_lane_failed(
                            lane,
                            LaneError::new("read_dir(donor)", &rel, err.to_string()),
                            0,
                        );
                        continue;
                    }
                    if sides.target {
                        let target_dir = join_rel(&self.target_roots[lane], &rel);
                        match self.fs.read_dir(Side::Target(lane), &rel, &target_dir) {
                            Ok(items) => {
                                for item in items {
                                    match union_map.entry(item.name) {
                                        std::collections::btree_map::Entry::Vacant(v) => {
                                            let mut te = BTreeMap::new();
                                            te.insert(lane, item.early);
                                            v.insert(SlotBuild::Physical {
                                                donor_early: None,
                                                target_early: te,
                                            });
                                        }
                                        std::collections::btree_map::Entry::Occupied(mut o) => {
                                            if let SlotBuild::Physical { target_early, .. } = o.get_mut() {
                                                target_early.insert(lane, item.early);
                                            }
                                        }
                                    }
                                }
                                healthy_lanes.push((lane, sides, ctx));
                            }
                            Err(e) => {
                                self.mark_lane_failed(
                                    lane,
                                    LaneError::new("read_dir(target)", &rel, e.to_string()),
                                    0,
                                );
                            }
                        }
                    } else {
                        healthy_lanes.push((lane, sides, ctx));
                    }
                }
            }
            DirectoryInput::DeclaredExact(map) => {
                if let Some(entries) = map.get(&rel) {
                    for decl in entries {
                        union_map.insert(
                            decl.name.clone(),
                            SlotBuild::Declared {
                                source_requested: decl.source_requested,
                                target_requested: decl.target_requested,
                            },
                        );
                    }
                }
                healthy_lanes = lane_snapshots;
            }
        }

        // Build shared slot table (lazy cells — ZERO stats until admitted!).
        let mut slots: Vec<LiveEntrySlot> = Vec::with_capacity(union_map.len());
        let mut slot_source_present: Vec<bool> = Vec::with_capacity(union_map.len());
        let mut slot_source_requested: Vec<bool> = Vec::with_capacity(union_map.len());
        let mut slot_target_present: Vec<BTreeSet<usize>> = Vec::with_capacity(union_map.len());

        for (name, build) in union_map {
            let entry_rel = if rel.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                rel.join(&name)
            };
            match build {
                SlotBuild::Physical {
                    donor_early,
                    target_early,
                } => {
                    let donor_present = donor_early.is_some();
                    let donor_cell = donor_early.map(|early| {
                        AcquisitionCell::new(
                            Side::Donor,
                            entry_rel.clone(),
                            join_rel(&self.source_root, &entry_rel),
                            early,
                        )
                    });
                    let mut targets = BTreeMap::new();
                    let mut tset = BTreeSet::new();
                    for (lane, early) in target_early {
                        tset.insert(lane);
                        targets.insert(
                            lane,
                            AcquisitionCell::new(
                                Side::Target(lane),
                                entry_rel.clone(),
                                join_rel(&self.target_roots[lane], &entry_rel),
                                early,
                            ),
                        );
                    }
                    slot_source_present.push(donor_present);
                    slot_source_requested.push(true);
                    slot_target_present.push(tset);
                    slots.push(LiveEntrySlot {
                        name,
                        rel: entry_rel,
                        donor: SourceObservation::Observed(donor_cell),
                        targets,
                        extents: BTreeMap::new(),
                    });
                }
                SlotBuild::Declared {
                    source_requested,
                    target_requested,
                } => {
                    let donor = if source_requested {
                        SourceObservation::Observed(Some(AcquisitionCell::new(
                            Side::Donor,
                            entry_rel.clone(),
                            join_rel(&self.source_root, &entry_rel),
                            EarlyHints::default(),
                        )))
                    } else {
                        // CRITICAL: `NotRequested` creates NO AcquisitionCell and will perform
                        // 0 donor syscalls!
                        SourceObservation::NotRequested
                    };

                    let mut targets = BTreeMap::new();
                    let mut tset = BTreeSet::new();
                    if target_requested {
                        for &(lane, _, _) in &healthy_lanes {
                            tset.insert(lane);
                            targets.insert(
                                lane,
                                AcquisitionCell::new(
                                    Side::Target(lane),
                                    entry_rel.clone(),
                                    join_rel(&self.target_roots[lane], &entry_rel),
                                    EarlyHints::default(),
                                ),
                            );
                        }
                    }
                    slot_source_present.push(source_requested);
                    slot_source_requested.push(source_requested);
                    slot_target_present.push(tset);
                    slots.push(LiveEntrySlot {
                        name,
                        rel: entry_rel,
                        donor,
                        targets,
                        extents: BTreeMap::new(),
                    });
                }
            }
        }

        // Run Stage 1 (`names()`), Stage 2 (`shape()`), and Stage 3 (demanded metadata/comparison)
        // per lane while sharing the donor `AcquisitionCell`s across lanes.
        let mut live_lanes: Vec<LiveLaneData<P::Context>> = Vec::with_capacity(healthy_lanes.len());

        for (lane, sides, ctx) in healthy_lanes {
            let mut lane_entries = Vec::new();
            let mut pruned_names = 0usize;
            let mut lane_failed = false;

            for (slot_idx, slot) in slots.iter_mut().enumerate() {
                let src_present = sides.source && slot_source_present[slot_idx];
                let tgt_present = sides.target && slot_target_present[slot_idx].contains(&lane);
                let src_req = sides.source && slot_source_requested[slot_idx];

                if !src_present && !tgt_present && !(!src_req && slot_target_present[slot_idx].contains(&lane)) {
                    continue;
                }

                let presence = SidePresence {
                    source: src_present,
                    target: tgt_present,
                    source_requested: src_req,
                };
                let src_early = match &slot.donor {
                    SourceObservation::Observed(Some(c)) if sides.source => Some(c.early),
                    _ => None,
                };
                let tgt_early = if sides.target {
                    slot.targets.get(&lane).map(|c| c.early)
                } else {
                    None
                };

                // Stage 1: pre-stat borrowed `&OsStr` admission (ZERO child stats on pruned!).
                if self
                    .policy
                    .names(&ctx, &rel, &slot.name, presence, src_early, tgt_early)
                    == NameAdmission::Prune
                {
                    pruned_names += 1;
                    continue;
                }

                // Resolve kind only for admitted entries (reuses `d_type` early hint when present!).
                let source_kind = if !sides.source {
                    SourceObservation::Observed(Available::Absent)
                } else {
                    match &mut slot.donor {
                        SourceObservation::NotRequested => SourceObservation::NotRequested,
                        SourceObservation::Observed(None) => SourceObservation::Observed(Available::Absent),
                        SourceObservation::Observed(Some(cell)) => match cell.resolve_kind(&self.fs) {
                            Ok(Some(k)) => SourceObservation::Observed(Available::Present(k)),
                            Ok(None) => SourceObservation::Observed(Available::Absent),
                            Err(e) => {
                                self.mark_lane_failed(
                                    lane,
                                    LaneError::new("lstat(donor)", &slot.rel, e.to_string()),
                                    0,
                                );
                                lane_failed = true;
                                break;
                            }
                        },
                    }
                };

                let target_kind = if !sides.target {
                    Available::Absent
                } else if let Some(cell) = slot.targets.get_mut(&lane) {
                    match cell.resolve_kind(&self.fs) {
                        Ok(Some(k)) => Available::Present(k),
                        Ok(None) => Available::Absent,
                        Err(e) => {
                            self.mark_lane_failed(
                                lane,
                                LaneError::new("lstat(target)", &slot.rel, e.to_string()),
                                0,
                            );
                            lane_failed = true;
                            break;
                        }
                    }
                } else {
                    Available::Absent
                };

                // Stage 2: post-kind `shape()` choosing omit vs compare recipe + side demands.
                let shape = match self.policy.shape(
                    &ctx,
                    ShapeInput {
                        lane,
                        parent_rel: &rel,
                        name: &slot.name,
                        source_kind,
                        target_kind,
                        source_early: src_early,
                        target_early: tgt_early,
                    },
                ) {
                    Ok(s) => s,
                    Err(e) => {
                        self.mark_lane_failed(lane, LaneError::new("shape", &slot.rel, e.to_string()), 0);
                        lane_failed = true;
                        break;
                    }
                };

                let mut demand = shape.demands;
                let (omitted, comparison) = match shape.assessment {
                    Assessment::Omit => (true, Comparison::Unassessed),
                    Assessment::Compare(recipe) => {
                        // Ensure metadata/links demanded by policy or recipe.
                        let src_k = match source_kind {
                            SourceObservation::Observed(Available::Present(k)) => Some(k),
                            _ => None,
                        };
                        let tgt_k = target_kind.present();

                        if matches!(recipe, ComparisonRecipe::StatKey | ComparisonRecipe::StatKeyAndExtents)
                            && src_k.is_some()
                            && src_k == tgt_k
                        {
                            demand.source.attributes = true;
                            demand.target.attributes = true;
                            if src_k == Some(Kind::Symlink) {
                                demand.source.literal_link = true;
                                demand.target.literal_link = true;
                            }
                            if recipe == ComparisonRecipe::StatKeyAndExtents && src_k == Some(Kind::File) {
                                demand.extents = true;
                            }
                        }

                        if demand.source.attributes
                            && sides.source
                            && let SourceObservation::Observed(Some(cell)) = &mut slot.donor
                            && let Err(e) = cell.ensure_metadata(&self.fs)
                        {
                            self.mark_lane_failed(
                                lane,
                                LaneError::new("lstat(donor)", &slot.rel, e.to_string()),
                                0,
                            );
                            lane_failed = true;
                            break;
                        }

                        if demand.target.attributes
                            && sides.target
                            && let Some(cell) = slot.targets.get_mut(&lane)
                            && let Err(e) = cell.ensure_metadata(&self.fs)
                        {
                            self.mark_lane_failed(
                                lane,
                                LaneError::new("lstat(target)", &slot.rel, e.to_string()),
                                0,
                            );
                            lane_failed = true;
                            break;
                        }

                        if demand.source.literal_link
                            && sides.source
                            && let SourceObservation::Observed(Some(cell)) = &mut slot.donor
                            && let Err(e) = cell.ensure_link(&self.fs)
                        {
                            self.mark_lane_failed(
                                lane,
                                LaneError::new("read_link(donor)", &slot.rel, e.to_string()),
                                0,
                            );
                            lane_failed = true;
                            break;
                        }

                        if demand.target.literal_link
                            && sides.target
                            && let Some(cell) = slot.targets.get_mut(&lane)
                            && let Err(e) = cell.ensure_link(&self.fs)
                        {
                            self.mark_lane_failed(
                                lane,
                                LaneError::new("read_link(target)", &slot.rel, e.to_string()),
                                0,
                            );
                            lane_failed = true;
                            break;
                        }

                        if demand.extents
                            && let (
                                SourceObservation::Observed(Some(scell)),
                                Some(tcell),
                            ) = (&slot.donor, slot.targets.get(&lane))
                        {
                            match self.fs.probe_extents(&slot.rel, &scell.abs, &tcell.abs) {
                                Ok(sharing) => {
                                    slot.extents.insert(lane, Available::Present(sharing));
                                }
                                Err(_) => {
                                    slot.extents.insert(lane, Available::Failed("probe_extents"));
                                }
                            }
                        }

                        let cmp = match (source_kind, tgt_k) {
                            (SourceObservation::NotRequested, Some(_)) => Comparison::Unassessed,
                            (SourceObservation::NotRequested, None) => Comparison::Unassessed,
                            (SourceObservation::Observed(Available::Present(_)), None) => {
                                Comparison::SourceOnly
                            }
                            (SourceObservation::Observed(Available::Absent), Some(_)) => {
                                Comparison::TargetOnly
                            }
                            (SourceObservation::Observed(Available::Present(sk)), Some(tk))
                                if sk != tk =>
                            {
                                Comparison::TypeCollision {
                                    source: sk,
                                    target: tk,
                                }
                            }
                            (SourceObservation::Observed(Available::Present(Kind::Directory)), Some(Kind::Directory)) => {
                                Comparison::Equal
                            }
                            (SourceObservation::Observed(Available::Present(Kind::File)), Some(Kind::File)) => {
                                let sm = match &slot.donor {
                                    SourceObservation::Observed(Some(c)) => c.cached_meta(),
                                    _ => None,
                                };
                                let tm = slot.targets.get(&lane).and_then(|c| c.cached_meta());
                                match (sm, tm) {
                                    (Some(s), Some(t)) if s.stat_key() == t.stat_key() => {
                                        Comparison::Equal
                                    }
                                    (Some(_), Some(_)) => Comparison::Different,
                                    _ => Comparison::Unassessed,
                                }
                            }
                            (SourceObservation::Observed(Available::Present(Kind::Symlink)), Some(Kind::Symlink)) => {
                                let sl = match &slot.donor {
                                    SourceObservation::Observed(Some(c)) => c.cached_link(),
                                    _ => None,
                                };
                                let tl = slot.targets.get(&lane).and_then(|c| c.cached_link());
                                match (sl, tl) {
                                    (Some(s), Some(t)) if s == t => Comparison::Equal,
                                    (Some(_), Some(_)) => Comparison::Different,
                                    _ => Comparison::Unassessed,
                                }
                            }
                            _ => Comparison::Unassessed,
                        };
                        (false, cmp)
                    }
                };

                lane_entries.push(LiveLaneEntry {
                    slot_idx,
                    demand,
                    comparison,
                    omitted,
                    default_descent: shape.default_descent,
                });
            }

            if !lane_failed {
                live_lanes.push(LiveLaneData {
                    lane,
                    sides,
                    context: ctx,
                    entries: lane_entries,
                    pruned_names,
                });
            }
        }

        Ok(LiveSlab {
            route,
            slots,
            lanes: live_lanes,
        })
    }

    fn commit_current_group(&mut self, plan: CommitPlan<P::Context, S, A>) {
        // Drop the live fact slab FIRST (`active_live_batches` returns to 0 immediately!).
        let slab = self.live_slab.take().expect("live slab on commit");
        self.metrics.active_live_batches = self.metrics.active_live_batches.saturating_sub(1);
        self.metrics.groups_committed += 1;

        let parent_route = Arc::clone(&slab.route);

        // Record pruned counts on the top frame and mark it visited.
        let top = self.stack.last_mut().expect("active top frame");
        top.unvisited = false;

        // Collect pruned counts from the live slab before dropping it.
        for live_lane in &slab.lanes {
            if let Some(open) = top.lanes.iter_mut().find(|l| l.lane == live_lane.lane) {
                open.pruned_children += live_lane.pruned_names;
            }
        }
        drop(slab);

        // Group chosen child descents by child name in deterministic native OsString order,
        // ignoring any lane that was failed during this `GroupVisit`.
        let mut grouped_children: BTreeMap<OsString, Vec<PendingLane<P::Context, S, A>>> = BTreeMap::new();
        for lane_commit in plan.lanes {
            if !matches!(self.outcomes.get(lane_commit.lane), Some(LaneOutcome::Active)) {
                continue;
            }
            if let Some(open) = top.lanes.iter_mut().find(|l| l.lane == lane_commit.lane) {
                open.pruned_children += lane_commit.extra_pruned_children;
            }
            for child in lane_commit.child_descents {
                if !child.sides.any() {
                    continue;
                }
                grouped_children.entry(child.name).or_default().push(PendingLane {
                    lane: lane_commit.lane,
                    sides: child.sides,
                    context: child.context,
                    state: child.state,
                    acc: child.acc,
                });
            }
        }

        // Push child frames in REVERSE native order onto the DFS stack so native-name-first
        // pops first!
        for (name, mut pending) in grouped_children.into_iter().rev() {
            pending.sort_by_key(|p| p.lane);
            let child_route = parent_route.child(name);
            let child_lanes = pending
                .into_iter()
                .map(|p| OpenLaneFrame {
                    lane: p.lane,
                    sides: p.sides,
                    context: p.context,
                    state: p.state,
                    acc: p.acc,
                    pruned_children: 0,
                })
                .collect();
            self.stack.push(ActiveFrame {
                route: child_route,
                unvisited: true,
                lanes: child_lanes,
            });
        }

        self.metrics.active_route_nodes = self.stack.len();
        if self.metrics.active_route_nodes > self.metrics.peak_route_nodes {
            self.metrics.peak_route_nodes = self.metrics.active_route_nodes;
        }
    }
}

fn join_rel(root: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}
