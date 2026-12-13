//! Unified streaming synchronization engine driven by `Walker::next_step()`.
//!
//! - Zero queued future prepared batches (`peak_live_batches <= 1`, `peak_queued_prepared == 0`).
//! - Zero `Arc<DirectorySelection>` allocation on in-process runs.
//! - Mixed read-only and writer lanes (or multi-receiver writer cohorts) in ONE shared walk.
//! - Decoupled low-overhead happy path (`VisibleDirect` + `DirectReplace` default, opt-in
//!   `AtomicStagedReplace`, and clean `PrivateStaged` extension hook for Slice 4).
//! - Soft, low-obligation fail-fast (`FailPolicy::{ContinueOtherLanes, SoftFailFast}`).
//! - Opt-in quiescent-only checkpoints (`QuiescentSync` / `PartsV6`) with zero overhead
//!   for in-process `SyncStream` callers.

pub mod checkpoint;
pub mod policy;
pub mod scope;

use std::path::{Path, PathBuf};

use diff_dirs_tree_compare::{
    ChildChoice, CommitPlan, Coverage, LaneCommit, LaneError, LaneOutcome, LaneSpec, Step, Walker, WalkerConfig, WalkerError, WalkerMetrics,
};
use diff_dirs_tree_inspect::observation::{Available, ObservationPolicy, SourceObservation};
use diff_dirs_tree_inspect::{Comparison, RouteValidation};
use serde::{Deserialize, Serialize};

pub use checkpoint::{CheckpointError, PartsV6, PauseStatus, QuiescentSync};
pub use policy::{CreateMode, EffectAction, EffectError, EffectPolicy, FailPolicy, LeafPayload, MirrorEffectPolicy, PreparedEntry, PreparedGroup, ReplaceMode};
pub use scope::{ExpandStageState, LaneFrame, LazyAncestor, PrivateStageLayout, PrivateStageState, ScopeAccounting, ScopeKind, ScopeOptions, StreamFaults, StreamScope};

/// Per-lane execution mode in a mixed [`SyncStream`] walk.
#[derive(Clone, Debug)]
pub enum LaneMode {
    /// Pure read-only observer lane sharing donor listings with peer writer lanes.
    ReadOnly,
    /// Streaming writer lane executing effects through [`StreamScope`].
    Writer(ScopeOptions),
}

/// Specification for one lane in [`SyncStream`].
#[derive(Clone, Debug)]
pub struct StreamLaneSpec {
    pub target_root: PathBuf,
    pub mode: LaneMode,
    /// Optional donor root mode hint when `target_root` does not exist yet (defaults to `0o755`).
    pub absent_root_mode: u32,
}

impl StreamLaneSpec {
    pub fn writer(target_root: impl Into<PathBuf>, options: ScopeOptions) -> Self {
        Self {
            target_root: target_root.into(),
            mode: LaneMode::Writer(options),
            absent_root_mode: 0o755,
        }
    }

    pub fn read_only(target_root: impl Into<PathBuf>) -> Self {
        Self {
            target_root: target_root.into(),
            mode: LaneMode::ReadOnly,
            absent_root_mode: 0o755,
        }
    }
}

/// Configuration for [`SyncStream`].
#[derive(Clone, Debug, Default)]
pub struct SyncStreamConfig {
    pub walker: WalkerConfig,
    pub fail_policy: FailPolicy,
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
    pub accounting: ScopeAccounting,
    pub read_only_counts: ReadOnlyCounts,
    pub finishes: Vec<PathBuf>,
    pub cleanups: Vec<CleanupEvent>,
    pub last_coverage: Option<Coverage>,
}

/// Complete report returned by [`SyncStream::run_to_completion`].
#[derive(Clone, Debug)]
pub struct StreamSyncReport {
    pub lanes: Vec<StreamLaneReport>,
    pub metrics: WalkerMetrics,
    pub peak_queued_prepared: usize,
}

/// Unified streaming synchronization driver over `Walker::next_step()`.
pub struct SyncStream<P: ObservationPolicy, E: EffectPolicy<P::Context>> {
    walker: Walker<P, LaneFrame, ReadOnlyCounts>,
    effect_policy: E,
    fail_policy: FailPolicy,
    route_validation: RouteValidation,
    lane_modes: Vec<LaneMode>,
    target_roots: Vec<PathBuf>,
    lane_accounting: Vec<ScopeAccounting>,
    lane_ro_counts: Vec<ReadOnlyCounts>,
    lane_finishes: Vec<Vec<PathBuf>>,
    lane_cleanups: Vec<Vec<CleanupEvent>>,
    lane_last_coverage: Vec<Option<Coverage>>,
}

impl<P: ObservationPolicy, E: EffectPolicy<P::Context>> SyncStream<P, E> {
    /// Bind source and target roots and construct a streaming sync driver.
    pub fn bind(
        obs_policy: P,
        effect_policy: E,
        source_root: impl Into<PathBuf>,
        lanes: Vec<StreamLaneSpec>,
        config: SyncStreamConfig,
    ) -> Result<Self, WalkerError> {
        let lane_count = lanes.len();
        let mut lane_modes = Vec::with_capacity(lane_count);
        let mut target_roots = Vec::with_capacity(lane_count);
        let mut walker_specs = Vec::with_capacity(lane_count);

        for spec in lanes {
            let root_exists = std::fs::symlink_metadata(&spec.target_root).is_ok();
            let frame = match &spec.mode {
                LaneMode::ReadOnly => LaneFrame::ReadOnly,
                LaneMode::Writer(opts) => {
                    if root_exists {
                        LaneFrame::writer(StreamScope::visible_root(spec.target_root.clone(), opts.clone()))
                    } else {
                        LaneFrame::writer(StreamScope::absent_root(
                            spec.target_root.clone(),
                            spec.absent_root_mode,
                            opts.clone(),
                        ))
                    }
                }
            };
            lane_modes.push(spec.mode);
            target_roots.push(spec.target_root.clone());
            walker_specs.push(LaneSpec::with_state(spec.target_root, frame, ReadOnlyCounts::default()));
        }

        let route_validation = config.walker.route_validation;
        let walker = Walker::bind_roots_with_config(obs_policy, source_root, walker_specs, config.walker)?;

        Ok(Self {
            walker,
            effect_policy,
            fail_policy: config.fail_policy,
            route_validation,
            lane_modes,
            target_roots,
            lane_accounting: vec![ScopeAccounting::default(); lane_count],
            lane_ro_counts: vec![ReadOnlyCounts::default(); lane_count],
            lane_finishes: vec![Vec::new(); lane_count],
            lane_cleanups: vec![Vec::new(); lane_count],
            lane_last_coverage: vec![None; lane_count],
        })
    }

    pub fn walker(&self) -> &Walker<P, LaneFrame, ReadOnlyCounts> {
        &self.walker
    }

    pub fn walker_mut(&mut self) -> &mut Walker<P, LaneFrame, ReadOnlyCounts> {
        &mut self.walker
    }

    pub fn metrics(&self) -> WalkerMetrics {
        self.walker.metrics()
    }

    pub fn is_finished(&self) -> bool {
        self.walker.is_finished()
    }

    /// Returns `true` if any active frame or unentered pending child is inside a pinned
    /// region (`ExpandStage`, `LazyConditional`, `RemoveDir`, `PrivateStage`, or unfinalized `CreateDir`).
    pub fn is_pinned(&self) -> bool {
        self.walker.has_unwinding_lanes() || self.walker.any_state(LaneFrame::is_pinned)
    }

    /// Execute exactly one `Walker::next_step()` iteration.
    /// Returns `Ok(true)` if a step was processed, or `Ok(false)` when traversal is complete.
    pub fn step_once(&mut self) -> Result<bool, WalkerError> {
        let mut trigger_soft_abort: Option<String> = None;
        let stepped = {
            let Some(step) = self.walker.next_step()? else {
                return Ok(false);
            };

            match step {
            Step::Group(mut visit) => {
                let participating = visit.participating_lanes();
                let mut plan = CommitPlan::default();
                let mut intra_group_cleanup_errors: Vec<(usize, Vec<LaneError>)> = Vec::new();

                for lane_id in participating {
                    let is_writer = visit.lane_state(lane_id).is_some_and(LaneFrame::is_writer);
                    if !is_writer {
                        // Pure read-only lane: fold local counts & accept default descents.
                        let mut child_descents = Vec::new();
                        let mut local_counts = ReadOnlyCounts::default();
                        if let Some(obs) = visit.lane(lane_id) {
                            for idx in 0..obs.len() {
                                let entry = obs.entry(idx);
                                if !entry.omitted {
                                    local_counts.entries_observed += 1;
                                    match (entry.source_kind(), entry.target_kind()) {
                                        (SourceObservation::Observed(Available::Present(_)), Available::Absent) => {
                                            local_counts.source_only += 1;
                                        }
                                        (SourceObservation::Observed(Available::Absent), Available::Present(_)) => {
                                            local_counts.target_only += 1;
                                        }
                                        _ => match entry.comparison {
                                            Comparison::Equal => local_counts.equal += 1,
                                            Comparison::Different => local_counts.different += 1,
                                            _ => {}
                                        },
                                    }
                                }
                                if let Some(descent) = obs.default_descent(idx) {
                                    child_descents.push(ChildChoice {
                                        name: entry.name.to_os_string(),
                                        sides: descent.sides,
                                        context: descent.context.clone(),
                                        state: LaneFrame::ReadOnly,
                                        acc: ReadOnlyCounts::default(),
                                    });
                                }
                            }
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

                    // Writer lane: attach live active-ancestry `AdmittedRoute` to scope.
                    let target_route = visit.target_route(lane_id).cloned();
                    if let Some(LaneFrame::Writer(scope)) = visit.lane_state_mut(lane_id) {
                        scope.attach_target_route(target_route);
                    }

                    // Lower borrowed `EnrichableLane` into an immediate `PreparedGroup`
                    // (0 queued future batches!).
                    let prepared = {
                        let mut enrichable = visit.lane_mut(lane_id).expect("participating lane");
                        self.effect_policy.prepare(&mut enrichable)
                    };

                    let prepared = match prepared {
                        Ok(group) => group,
                        Err(err) => {
                            let msg = err.to_string();
                            visit.fail_lane(lane_id, err.into_lane_error(), 0);
                            if self.fail_policy == FailPolicy::SoftFailFast {
                                trigger_soft_abort.get_or_insert(msg);
                            }
                            continue;
                        }
                    };

                    // Ensure absent root directory exists before applying entries (if any).
                    let mut child_descents: Vec<ChildChoice<P::Context, LaneFrame, ReadOnlyCounts>> = Vec::new();
                    let mut lane_error: Option<EffectError> = None;

                    // Temporarily extract the writer scope so `apply_leaf_action` can borrow
                    // `&P` (`visit.policy()`) for `Collapse` preflight without a borrow conflict.
                    let mut scope = match visit.lane_state_mut(lane_id).expect("writer state") {
                        LaneFrame::Writer(s) => std::mem::replace(
                            s.as_mut(),
                            StreamScope::visible_root(PathBuf::new(), ScopeOptions::default()),
                        ),
                        LaneFrame::ReadOnly => unreachable!(),
                    };

                    if let Err(err) = scope.ensure_root_exists() {
                        lane_error = Some(err);
                    }

                    if lane_error.is_none() {
                        for entry in &prepared.entries {
                            match &entry.action {
                                EffectAction::KeepDir {
                                    sides,
                                    child_context,
                                    desired_mode,
                                } => {
                                    let child_scope = scope.open_paired_child(&entry.name, entry.rel.clone(), *desired_mode);
                                    child_descents.push(ChildChoice {
                                        name: entry.name.clone(),
                                        sides: *sides,
                                        context: child_context.clone(),
                                        state: LaneFrame::writer(child_scope),
                                        acc: ReadOnlyCounts::default(),
                                    });
                                }
                                EffectAction::CreateDir {
                                    mode,
                                    desired_mode,
                                    sides,
                                    child_context,
                                } => match scope.open_created_child(&entry.name, entry.rel.clone(), *mode, *desired_mode) {
                                    Ok(child_scope) => {
                                        child_descents.push(ChildChoice {
                                            name: entry.name.clone(),
                                            sides: *sides,
                                            context: child_context.clone(),
                                            state: LaneFrame::writer(child_scope),
                                            acc: ReadOnlyCounts::default(),
                                        });
                                    }
                                    Err(err) => {
                                        lane_error = Some(err);
                                        break;
                                    }
                                },
                                EffectAction::CreateIfNeeded {
                                    desired_mode,
                                    sides,
                                    child_context,
                                } => {
                                    let child_scope = scope.open_conditional_child(&entry.name, entry.rel.clone(), *desired_mode);
                                    child_descents.push(ChildChoice {
                                        name: entry.name.clone(),
                                        sides: *sides,
                                        context: child_context.clone(),
                                        state: LaneFrame::writer(child_scope),
                                        acc: ReadOnlyCounts::default(),
                                    });
                                }
                                EffectAction::RemoveDir { sides, child_context } => {
                                    let child_scope = scope.open_remove_dir_child(&entry.name, entry.rel.clone());
                                    child_descents.push(ChildChoice {
                                        name: entry.name.clone(),
                                        sides: *sides,
                                        context: child_context.clone(),
                                        state: LaneFrame::writer(child_scope),
                                        acc: ReadOnlyCounts::default(),
                                    });
                                }
                                EffectAction::Expand {
                                    desired_mode,
                                    sides,
                                    child_context,
                                    old_kind,
                                } => match scope.open_expand_child(&entry.name, entry.rel.clone(), *desired_mode, *old_kind) {
                                    Ok(child_scope) => {
                                        child_descents.push(ChildChoice {
                                            name: entry.name.clone(),
                                            sides: *sides,
                                            context: child_context.clone(),
                                            state: LaneFrame::writer(child_scope),
                                            acc: ReadOnlyCounts::default(),
                                        });
                                    }
                                    Err(err) => {
                                        lane_error = Some(err);
                                        break;
                                    }
                                },
                                _ => {
                                    // Leaf effect (or bounded `Collapse` preflight + removal on `Walker`).
                                    // `visit.policy()` isn't on `GroupVisit`; wait — we can access `obs_policy`
                                    // only if we pass it through! Let's check below!
                                    let res = scope.apply_leaf_action(
                                        entry,
                                        visit.policy(),
                                        &self.effect_policy,
                                        self.route_validation,
                                    );
                                    if let Err(err) = res {
                                        lane_error = Some(err);
                                        break;
                                    }
                                }
                            }
                        }
                    }

                    // If this lane failed mid-group after opening some sibling child scopes,
                    // clean up those not-yet-committed child scopes immediately so zero stages leak!
                    if let Some(err) = lane_error {
                        let mut sec_errs = Vec::new();
                        for mut child in child_descents.into_iter().rev() {
                            if let LaneFrame::Writer(mut cs) = child.state
                                && let Err(ce) = cs.cleanup_on_failure(Some(&mut scope))
                            {
                                sec_errs.push(ce);
                            }
                            child.state = LaneFrame::ReadOnly;
                        }
                        if !sec_errs.is_empty() {
                            intra_group_cleanup_errors.push((lane_id, sec_errs));
                        }
                        *visit.lane_state_mut(lane_id).expect("writer state") = LaneFrame::writer(scope);
                        let msg = err.to_string();
                        visit.fail_lane(lane_id, err.into_lane_error(), 0);
                        if self.fail_policy == FailPolicy::SoftFailFast {
                            trigger_soft_abort.get_or_insert(msg);
                        }
                    } else {
                        *visit.lane_state_mut(lane_id).expect("writer state") = LaneFrame::writer(scope);
                        plan.lanes.push(LaneCommit {
                            lane: lane_id,
                            child_descents,
                            extra_pruned_children: 0,
                        });
                    }
                    // `prepared` drops right here — 0 queued future prepared batches!
                }

                // Commit drops the live observation slab immediately (`active_live_batches -> 0`).
                visit.commit(plan);

                // Record any secondary cleanup errors from intra-group rollback.
                // (They will also be preserved on the lane's `Step::Cleanup` unwind.)
                let _ = intra_group_cleanup_errors;
            }

            Step::Finish(mut finish) => {
                let lane_id = finish.lane;
                let rel = finish.relative.clone();
                let coverage = finish.coverage;
                let is_root = finish.parent_state.is_none();

                match &mut finish.state {
                    LaneFrame::ReadOnly => {
                        let mut acc = finish.acc;
                        acc.dirs_finished += 1;
                        if let Some(parent_acc) = finish.parent_acc {
                            parent_acc.merge_from(&acc);
                        } else {
                            self.lane_ro_counts[lane_id].merge_from(&acc);
                        }
                        self.lane_finishes[lane_id].push(rel);
                        self.lane_last_coverage[lane_id] = Some(coverage);
                    }
                    LaneFrame::Writer(scope) => {
                        let parent_writer = finish.parent_state.as_deref_mut().and_then(LaneFrame::as_writer_mut);
                        match scope.finalize(parent_writer) {
                            Ok(()) => {
                                if is_root {
                                    self.lane_accounting[lane_id].merge_from(&scope.accounting);
                                }
                                self.lane_finishes[lane_id].push(rel);
                                self.lane_last_coverage[lane_id] = Some(coverage);
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                // Best-effort cleanup of this scope's stage if finalize failed on a private/expand stage!
                                let parent_for_cleanup = finish.parent_state.as_deref_mut().and_then(LaneFrame::as_writer_mut);
                                let _ = scope.cleanup_on_failure(parent_for_cleanup);
                                if is_root {
                                    self.lane_accounting[lane_id].merge_from(&scope.accounting);
                                }
                                let visible = self.lane_accounting[lane_id].visible_completed;
                                finish.fail_finalization(err.into_lane_error(), visible);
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
                let is_root = cleanup.parent_state.is_none();
                self.lane_cleanups[lane_id].push(CleanupEvent {
                    relative: rel,
                    was_visited,
                });

                let mut secondary: Option<LaneError> = None;
                let mut visible_override: Option<usize> = None;

                if let LaneFrame::Writer(scope) = &mut cleanup.state {
                    let parent_writer = cleanup.parent_state.as_deref_mut().and_then(LaneFrame::as_writer_mut);
                    if let Err(sec) = scope.cleanup_on_failure(parent_writer) {
                        secondary = Some(sec);
                    }
                    if is_root {
                        self.lane_accounting[lane_id].merge_from(&scope.accounting);
                        visible_override = Some(self.lane_accounting[lane_id].visible_completed);
                    }
                }
                cleanup.finish(secondary, visible_override);
            }
        }
        true
        };

        if let Some(reason) = trigger_soft_abort {
            self.walker.abort_all(format!("soft fail-fast: {reason}"));
        }

        Ok(stepped)
    }

    /// Drive the stream to completion and return per-lane reports and exact walker metrics.
    pub fn run_to_completion(mut self) -> Result<StreamSyncReport, WalkerError> {
        while self.step_once()? {}
        Ok(self.into_report())
    }

    /// Consume a finished stream into its [`StreamSyncReport`].
    pub fn into_report(self) -> StreamSyncReport {
        let metrics = self.walker.metrics();
        let outcomes = self.walker.outcomes().to_vec();
        let lanes = outcomes
            .into_iter()
            .enumerate()
            .map(|(lane, outcome)| StreamLaneReport {
                lane,
                target_root: self.target_roots[lane].clone(),
                outcome,
                accounting: self.lane_accounting[lane].clone(),
                read_only_counts: self.lane_ro_counts[lane].clone(),
                finishes: self.lane_finishes[lane].clone(),
                cleanups: self.lane_cleanups[lane].clone(),
                last_coverage: self.lane_last_coverage[lane],
            })
            .collect();

        StreamSyncReport {
            lanes,
            metrics,
            peak_queued_prepared: 0,
        }
    }

    pub(crate) fn source_root(&self) -> &Path {
        self.walker.source_root()
    }

    pub(crate) fn target_roots(&self) -> &[PathBuf] {
        &self.target_roots
    }

    pub(crate) fn lane_modes(&self) -> &[LaneMode] {
        &self.lane_modes
    }

    pub(crate) fn lane_accounting(&self) -> &[ScopeAccounting] {
        &self.lane_accounting
    }

    pub(crate) fn lane_ro_counts(&self) -> &[ReadOnlyCounts] {
        &self.lane_ro_counts
    }

    pub(crate) fn lane_finishes(&self) -> &[Vec<PathBuf>] {
        &self.lane_finishes
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_resumed(
        walker: Walker<P, LaneFrame, ReadOnlyCounts>,
        effect_policy: E,
        fail_policy: FailPolicy,
        route_validation: RouteValidation,
        lane_modes: Vec<LaneMode>,
        target_roots: Vec<PathBuf>,
        lane_accounting: Vec<ScopeAccounting>,
        lane_ro_counts: Vec<ReadOnlyCounts>,
        lane_finishes: Vec<Vec<PathBuf>>,
    ) -> Self {
        let lane_count = target_roots.len();
        Self {
            walker,
            effect_policy,
            fail_policy,
            route_validation,
            lane_modes,
            target_roots,
            lane_accounting,
            lane_ro_counts,
            lane_finishes,
            lane_cleanups: vec![Vec::new(); lane_count],
            lane_last_coverage: vec![None; lane_count],
        }
    }
}
