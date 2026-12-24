//! Bounded `J`/`K` + demand-reserve + divergence-seal read-only directory prefetch
//! attached to the unified [`Walker`](crate::Walker).
//!
//! Ported from [`crate::frontier::Frontier`] with strict separation between lookahead
//! and commitment:
//! - Speculation ONLY executes read-only physical directory observations (`observe_group`)
//!   and route-child admission (`admit_child`) outside the short-held epoch mutex.
//! - Hard budgets enforced on every admission:
//!   - `outstanding <= J` (`limits.max_directory_jobs`)
//!   - `speculative_inflight + speculative_buffered <= K` (`limits.max_speculative_directories`)
//!   - `total_buffered_and_inflight <= K + 1` (`+1` dedicated demand reserve prevents deadlock
//!     even when `K == 0` or when `K` speculative slots are already occupied!)
//! - **Divergence seal:** Any directory with a non-`Comparison::Equal` entry or a lane failure
//!   immediately seals speculative descent below it.
//! - **Target-mutation seal:** When `seal_target_prefetch == true`, no target-observing
//!   directory is ever speculatively prefetched.
//! - **Joined-epoch discipline:** Every `rayon::scope` drains cleanly before returning to
//!   `Walker::next_step()` — zero background threads between steps, zero cross-thread
//!   cancellation machinery, and zero leaked state if the consumer prunes, overrides, or drops.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diff_dirs_tree_inspect::observation::{
    DirectoryInput, GroupLaneRequest, GroupObservation, ObservationCounters, ObservationPolicy,
    Sides,
};
#[cfg(not(feature = "phase-diagnostics"))]
use diff_dirs_tree_inspect::observation::{observe_group, observe_peer_group};
#[cfg(feature = "phase-diagnostics")]
use diff_dirs_tree_inspect::observation::{
    observe_group_with_phases, observe_peer_group_with_phases,
};
use diff_dirs_tree_inspect::{
    AdmittedRoute, Comparison, Error, Execution, ObservationResources, RouteValidation,
    RouteValidator,
};

use crate::parallel::ParallelLimits;
use crate::walker::{LaneError, PrefetchMetrics};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrefetchLaneKey<C> {
    pub(crate) lane: usize,
    pub(crate) sides: Sides,
    pub(crate) context: C,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrefetchKey<C> {
    pub(crate) relative: PathBuf,
    pub(crate) lanes: Vec<PrefetchLaneKey<C>>,
}

#[derive(Clone, Debug)]
pub(crate) struct PrefetchJobLane<C> {
    pub(crate) lane: usize,
    pub(crate) sides: Sides,
    pub(crate) context: C,
    pub(crate) parent_target_route: Option<Arc<AdmittedRoute>>,
    pub(crate) target_route: Option<Arc<AdmittedRoute>>,
}

#[derive(Clone, Debug)]
pub(crate) struct PrefetchJob<C> {
    pub(crate) relative: PathBuf,
    /// `Some(basename)` for speculative children whose routes should be admitted relative to
    /// parent routes; `None` for the demand frame whose routes `Walker` already admitted.
    pub(crate) name: Option<OsString>,
    pub(crate) parent_source_route: Option<Arc<AdmittedRoute>>,
    pub(crate) source_route: Option<Arc<AdmittedRoute>>,
    pub(crate) lanes: Vec<PrefetchJobLane<C>>,
}

impl<C: Clone> PrefetchJob<C> {
    pub(crate) fn key(&self) -> PrefetchKey<C> {
        PrefetchKey {
            relative: self.relative.clone(),
            lanes: self
                .lanes
                .iter()
                .map(|l| PrefetchLaneKey {
                    lane: l.lane,
                    sides: l.sides,
                    context: l.context.clone(),
                })
                .collect(),
        }
    }

    pub(crate) fn observes_target(&self) -> bool {
        self.lanes.iter().any(|l| l.sides.target)
    }
}

pub(crate) struct PrefetchedEntry<C> {
    pub(crate) key: PrefetchKey<C>,
    pub(crate) source_route: Option<Arc<AdmittedRoute>>,
    pub(crate) target_routes: Vec<(usize, Option<Arc<AdmittedRoute>>)>,
    pub(crate) route_errors: Vec<(usize, LaneError)>,
    pub(crate) observation: Option<GroupObservation<C>>,
    pub(crate) clean_unsealed: bool,
    pub(crate) predicted_children: Vec<PrefetchJob<C>>,
    pub(crate) admitted_children: usize,
}

impl<C> PrefetchedEntry<C> {
    pub(crate) fn routes_are_valid(&self) -> bool {
        if let Some(sr) = &self.source_route
            && !sr.is_route_valid()
        {
            return false;
        }
        for (_, tr) in &self.target_routes {
            if let Some(r) = tr
                && !r.is_route_valid()
            {
                return false;
            }
        }
        true
    }
}

pub(crate) struct WalkerPrefetch<C> {
    limits: ParallelLimits,
    pool: Option<Arc<rayon::ThreadPool>>,
    seal_target_prefetch: bool,
    buffer: VecDeque<PrefetchedEntry<C>>,
    pub(crate) metrics: PrefetchMetrics,
}

impl<C: Clone + Eq + Send + Sync> WalkerPrefetch<C> {
    pub(crate) fn new(
        limits: ParallelLimits,
        pool: Option<Arc<rayon::ThreadPool>>,
        seal_target_prefetch: bool,
    ) -> Self {
        Self {
            limits,
            pool,
            seal_target_prefetch,
            buffer: VecDeque::new(),
            metrics: PrefetchMetrics::default(),
        }
    }

    pub(crate) fn seal_target_prefetch(&self) -> bool {
        self.seal_target_prefetch
    }

    /// Clear all buffered speculative observations (e.g. on `abort_all`).
    pub(crate) fn clear(&mut self) {
        self.buffer.clear();
    }

    /// Retain only speculative entries whose path is still reachable from `reachable_roots`
    /// (preventing leaked or stale speculative entries after pruning / commit overrides).
    pub(crate) fn retain_reachable(&mut self, reachable_roots: &[PathBuf]) {
        if self.buffer.is_empty() {
            return;
        }
        self.buffer.retain(|entry| {
            entry.routes_are_valid()
                && reachable_roots
                    .iter()
                    .any(|root| entry.key.relative == *root || entry.key.relative.starts_with(root))
        });
    }

    /// O(K) commit-boundary pruning: for any buffered speculative entry strictly below `parent_rel`,
    /// keep it ONLY if its immediate child component below `parent_rel` is in `committed_child_names`.
    pub(crate) fn retain_matching_commit(
        &mut self,
        parent_rel: &Path,
        committed_child_names: &BTreeSet<Vec<u8>>,
    ) {
        if self.buffer.is_empty() {
            return;
        }
        self.buffer.retain(|entry| {
            let suffix = if parent_rel.as_os_str().is_empty() {
                if entry.key.relative.as_os_str().is_empty() {
                    return true;
                }
                entry.key.relative.as_path()
            } else if let Ok(rest) = entry.key.relative.strip_prefix(parent_rel) {
                if rest.as_os_str().is_empty() {
                    return true;
                }
                rest
            } else {
                // Entry belongs to a sibling/uncle branch outside `parent_rel`; keep intact!
                return true;
            };
            let Some(first) = suffix.components().next() else {
                return false;
            };
            let first_bytes = first.as_os_str().as_encoded_bytes();
            committed_child_names.contains(first_bytes)
        });
    }

    /// Attempt an O(1)-front (at most O(K)) lookup for a ready prefetched observation matching `key`.
    pub(crate) fn take_ready(&mut self, key: &PrefetchKey<C>) -> Option<PrefetchedEntry<C>> {
        if let Some(entry) = self.buffer.pop_front_if(|front| front.key == *key) {
            if entry.routes_are_valid() {
                self.metrics.cache_hits += 1;
                return Some(entry);
            }
            return None;
        }
        let pos = self.buffer.iter().position(|e| e.key == *key)?;
        let entry = self.buffer.remove(pos)?;
        if entry.routes_are_valid() {
            self.metrics.cache_hits += 1;
            Some(entry)
        } else {
            None
        }
    }

    /// Number of remaining speculative slots available (`K - buffer.len()`).
    pub(crate) fn remaining_speculative_capacity(&self) -> usize {
        self.limits
            .max_speculative_directories
            .saturating_sub(self.buffer.len())
    }

    /// Run one joined `rayon::scope` epoch to fulfill `demand_job` (using the `+1` dedicated
    /// demand reserve whenever needed) while speculatively filling up to `K` clean lookahead
    /// directories in DFS order under `outstanding <= J`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_epoch<P: ObservationPolicy<Context = C>>(
        &mut self,
        policy: &P,
        source_root: Option<&Path>,
        target_roots: &[PathBuf],
        input: &DirectoryInput,
        route_validation: RouteValidation,
        route_validator: &RouteValidator,
        resources: &Arc<ObservationResources>,
        counters: &Arc<ObservationCounters>,
        #[cfg(feature = "phase-diagnostics")] phases: Option<&diff_dirs_tree_inspect::PhaseContext>,
        demand_job: PrefetchJob<C>,
        stack_candidates: Vec<PrefetchJob<C>>,
    ) -> GroupObservation<C> {
        let mut seen_paths: BTreeSet<PathBuf> = BTreeSet::new();
        seen_paths.insert(demand_job.relative.clone());

        let existing_buffered: Vec<PrefetchedEntry<C>> = self.buffer.drain(..).collect();
        for entry in &existing_buffered {
            seen_paths.insert(entry.key.relative.clone());
        }

        let mut filtered_candidates = VecDeque::new();
        for cand in stack_candidates {
            if self.seal_target_prefetch && cand.observes_target() {
                continue;
            }
            if seen_paths.insert(cand.relative.clone()) {
                filtered_candidates.push_back(cand);
            }
        }

        let initial_buffered = existing_buffered.len();
        let mut epoch_metrics = self.metrics.clone();
        epoch_metrics.peak_speculative = epoch_metrics.peak_speculative.max(initial_buffered);
        epoch_metrics.peak_buffered = epoch_metrics.peak_buffered.max(initial_buffered);

        let mut state = EpochState {
            limits: self.limits,
            seal_target_prefetch: self.seal_target_prefetch,
            demand_job: Some(demand_job),
            demand_inflight: false,
            demand_result: None,
            outstanding: 0,
            speculative_inflight: 0,
            stop: false,
            seen_paths,
            stack_candidates: filtered_candidates,
            ready_speculative: existing_buffered,
            metrics: epoch_metrics,
        };

        let ctx = ExecContext {
            policy,
            source_root,
            target_roots,
            input,
            route_validation,
            route_validator,
            resources,
            counters,
            #[cfg(feature = "phase-diagnostics")]
            phases,
            seal_target_prefetch: self.seal_target_prefetch,
        };

        let shared = Mutex::new(&mut state);
        let run_scoped = || {
            rayon::scope(|scope| {
                let initial_jobs = shared.lock().expect("prefetch lock").pump();
                dispatch(scope, &shared, &ctx, initial_jobs);
            });
        };

        if let Some(pool) = &self.pool {
            pool.install(run_scoped);
        } else {
            run_scoped();
        }

        debug_assert_eq!(
            state.outstanding, 0,
            "joined prefetch epoch returned with outstanding jobs"
        );
        debug_assert!(
            !state.demand_inflight,
            "demand job must finish before epoch exit"
        );
        debug_assert_eq!(
            state.speculative_inflight, 0,
            "speculative jobs must drain before epoch exit"
        );
        debug_assert!(
            state.ready_speculative.len() <= self.limits.max_speculative_directories,
            "buffered speculative count {} exceeded K={}",
            state.ready_speculative.len(),
            self.limits.max_speculative_directories
        );

        self.metrics = state.metrics;
        self.buffer.extend(state.ready_speculative);

        let demand_entry = state
            .demand_result
            .expect("demand job must always complete");
        demand_entry
            .observation
            .expect("demand frame already had admitted routes and must produce a GroupObservation")
    }
}

struct ExecContext<'a, P: ObservationPolicy> {
    policy: &'a P,
    source_root: Option<&'a Path>,
    target_roots: &'a [PathBuf],
    input: &'a DirectoryInput,
    route_validation: RouteValidation,
    route_validator: &'a RouteValidator,
    resources: &'a Arc<ObservationResources>,
    counters: &'a Arc<ObservationCounters>,
    #[cfg(feature = "phase-diagnostics")]
    phases: Option<&'a diff_dirs_tree_inspect::PhaseContext>,
    seal_target_prefetch: bool,
}

enum ScheduledJob<C> {
    Demand(PrefetchJob<C>),
    Speculative(PrefetchJob<C>),
}

struct EpochState<C> {
    limits: ParallelLimits,
    seal_target_prefetch: bool,
    demand_job: Option<PrefetchJob<C>>,
    demand_inflight: bool,
    demand_result: Option<PrefetchedEntry<C>>,
    outstanding: usize,
    speculative_inflight: usize,
    stop: bool,
    seen_paths: BTreeSet<PathBuf>,
    stack_candidates: VecDeque<PrefetchJob<C>>,
    ready_speculative: Vec<PrefetchedEntry<C>>,
    metrics: PrefetchMetrics,
}

impl<C: Clone> EpochState<C> {
    #[inline]
    fn speculative_total(&self) -> usize {
        self.speculative_inflight + self.ready_speculative.len()
    }

    #[inline]
    fn buffered_total(&self) -> usize {
        usize::from(self.demand_inflight || self.demand_result.is_some()) + self.speculative_total()
    }

    fn record_peaks(&mut self) {
        self.metrics.peak_outstanding = self.metrics.peak_outstanding.max(self.outstanding);
        self.metrics.peak_speculative = self.metrics.peak_speculative.max(self.speculative_total());
        self.metrics.peak_buffered = self.metrics.peak_buffered.max(self.buffered_total());
    }

    fn next_speculative_candidate(&mut self) -> Option<PrefetchJob<C>> {
        // Priority 1: DFS children of the clean demand result (enter deepest first!).
        if let Some(demand) = &mut self.demand_result
            && demand.clean_unsealed
        {
            while demand.admitted_children < demand.predicted_children.len() {
                let idx = demand.admitted_children;
                demand.admitted_children += 1;
                let cand = demand.predicted_children[idx].clone();
                if self.seal_target_prefetch && cand.observes_target() {
                    continue;
                }
                if self.seen_paths.insert(cand.relative.clone()) {
                    return Some(cand);
                }
            }
        }

        // Priority 2: DFS children of already-ready clean speculative directories (deep narrow trees).
        for entry in &mut self.ready_speculative {
            if !entry.clean_unsealed {
                continue;
            }
            while entry.admitted_children < entry.predicted_children.len() {
                let idx = entry.admitted_children;
                entry.admitted_children += 1;
                let cand = entry.predicted_children[idx].clone();
                if self.seal_target_prefetch && cand.observes_target() {
                    continue;
                }
                if self.seen_paths.insert(cand.relative.clone()) {
                    return Some(cand);
                }
            }
        }

        // Priority 3: Remaining sibling / uncle pending children on `Walker`'s stack in DFS order.
        while let Some(cand) = self.stack_candidates.pop_front() {
            if self.seal_target_prefetch && cand.observes_target() {
                continue;
            }
            return Some(cand);
        }

        None
    }

    fn pump(&mut self) -> Vec<ScheduledJob<C>> {
        if self.stop {
            return Vec::new();
        }

        // Divergence / budget stop check once demand has completed.
        if let Some(demand) = &self.demand_result {
            if !demand.clean_unsealed {
                self.stop = true;
                return Vec::new();
            }
            if self.speculative_total() >= self.limits.max_speculative_directories {
                self.stop = true;
                return Vec::new();
            }
        }

        let mut jobs = Vec::new();
        let max_j = self.limits.max_directory_jobs.get();
        let max_k = self.limits.max_speculative_directories;

        while !self.stop && self.outstanding < max_j {
            // Priority 1: Always admit the demand job using the `+1` dedicated demand reserve!
            if let Some(demand) = self.demand_job.take() {
                if self.speculative_total() == max_k {
                    self.metrics.demand_reserve_uses += 1;
                }
                self.demand_inflight = true;
                self.outstanding += 1;
                self.metrics.jobs_admitted += 1;
                self.record_peaks();
                jobs.push(ScheduledJob::Demand(demand));
                continue;
            }

            // Priority 2: Fill speculative lookahead up to K while demand is in-flight or clean.
            if self.speculative_total() < max_k {
                if let Some(cand) = self.next_speculative_candidate() {
                    self.outstanding += 1;
                    self.speculative_inflight += 1;
                    self.metrics.jobs_admitted += 1;
                    self.record_peaks();
                    jobs.push(ScheduledJob::Speculative(cand));
                    continue;
                }
                if self.demand_result.is_some() && self.speculative_inflight == 0 {
                    self.stop = true;
                }
                break;
            }

            if self.demand_result.is_some() {
                self.stop = true;
            }
            break;
        }

        debug_assert!(self.outstanding <= max_j);
        debug_assert!(self.speculative_total() <= max_k);
        debug_assert!(self.buffered_total() <= max_k.saturating_add(1));
        jobs
    }

    fn complete(&mut self, is_demand: bool, entry: PrefetchedEntry<C>) -> Vec<ScheduledJob<C>> {
        self.outstanding -= 1;
        self.metrics.jobs_completed += 1;
        if !entry.clean_unsealed {
            self.metrics.divergence_seals += 1;
        }
        if is_demand {
            self.demand_inflight = false;
            let clean = entry.clean_unsealed;
            self.demand_result = Some(entry);
            if !clean {
                // Divergence seal on demand directory: stop admitting new speculation immediately!
                self.stop = true;
            }
        } else {
            self.speculative_inflight -= 1;
            self.ready_speculative.push(entry);
        }
        self.record_peaks();
        self.pump()
    }
}

fn dispatch<'scope, P: ObservationPolicy>(
    scope: &rayon::Scope<'scope>,
    shared: &'scope Mutex<&mut EpochState<P::Context>>,
    ctx: &'scope ExecContext<'scope, P>,
    jobs: Vec<ScheduledJob<P::Context>>,
) {
    // Rayon spawns LIFO locally: push in reverse so the highest-priority job (Demand first!)
    // runs immediately on this worker while idle threads steal speculative siblings.
    for job in jobs.into_iter().rev() {
        scope.spawn(move |scope| {
            let (is_demand, payload) = match job {
                ScheduledJob::Demand(j) => (true, j),
                ScheduledJob::Speculative(j) => (false, j),
            };
            let entry = execute_job(ctx, payload);
            let successors = shared
                .lock()
                .expect("prefetch lock")
                .complete(is_demand, entry);
            if !successors.is_empty() {
                dispatch(scope, shared, ctx, successors);
            }
        });
    }
}

fn execute_job<P: ObservationPolicy>(
    ctx: &ExecContext<'_, P>,
    job: PrefetchJob<P::Context>,
) -> PrefetchedEntry<P::Context> {
    let key = job.key();
    let mut route_errors: Vec<(usize, LaneError)> = Vec::new();

    // 1. Admit routes for speculative children (demand job already has admitted routes!).
    type LaneTargetRoutes = Vec<(usize, Option<Arc<AdmittedRoute>>)>;
    let (source_route, lane_routes): (Option<Arc<AdmittedRoute>>, LaneTargetRoutes) =
        if let Some(child_name) = &job.name {
            let any_source = job.lanes.iter().any(|l| l.sides.source);
            let src_res: Option<Result<Arc<AdmittedRoute>, Arc<Error>>> = if any_source {
                let admitted = match &job.parent_source_route {
                    Some(parent_route) => ctx.route_validator.admit_child(parent_route, child_name),
                    None => ctx.route_validator.admit_root(
                        &join_rel(
                            ctx.source_root
                                .expect("source_root must exist when sides.source is true"),
                            &job.relative,
                        ),
                        ctx.route_validation,
                    ),
                };
                Some(admitted.map_err(Arc::new))
            } else {
                None
            };
            let src_route = src_res.as_ref().and_then(|r| r.as_ref().ok()).cloned();

            let mut targets = Vec::with_capacity(job.lanes.len());
            for lane in &job.lanes {
                let mut tgt_route = None;
                if lane.sides.source
                    && let Some(Err(err)) = &src_res
                {
                    route_errors.push((
                        lane.lane,
                        LaneError::from_inspect(
                            "admit_route(donor)",
                            &job.relative,
                            Arc::clone(err),
                        ),
                    ));
                } else if lane.sides.target {
                    let admitted = match &lane.parent_target_route {
                        Some(parent_route) => {
                            ctx.route_validator.admit_child(parent_route, child_name)
                        }
                        None => ctx.route_validator.admit_root(
                            &join_rel(&ctx.target_roots[lane.lane], &job.relative),
                            ctx.route_validation,
                        ),
                    };
                    match admitted {
                        Ok(route) => tgt_route = Some(route),
                        Err(err) => {
                            route_errors.push((
                                lane.lane,
                                LaneError::from_inspect(
                                    "admit_route(target)",
                                    &job.relative,
                                    Arc::new(err),
                                ),
                            ));
                        }
                    }
                }
                targets.push((lane.lane, tgt_route));
            }
            (src_route, targets)
        } else {
            let targets = job
                .lanes
                .iter()
                .map(|l| (l.lane, l.target_route.clone()))
                .collect();
            (job.source_route.clone(), targets)
        };

    // 2. Build GroupLaneRequest list for healthy lanes.
    let failed_set: BTreeSet<usize> = route_errors.iter().map(|(l, _)| *l).collect();
    let requests: Vec<GroupLaneRequest<'_, P::Context>> = job
        .lanes
        .iter()
        .zip(lane_routes.iter())
        .filter(|(l, _)| !failed_set.contains(&l.lane))
        .map(|(l, (_, tgt_route))| GroupLaneRequest {
            lane: l.lane,
            sides: l.sides,
            context: l.context.clone(),
            target_root: &ctx.target_roots[l.lane],
            target_route: tgt_route.clone(),
        })
        .collect();

    if requests.is_empty() {
        return PrefetchedEntry {
            key,
            source_route,
            target_routes: lane_routes,
            route_errors,
            observation: None,
            clean_unsealed: false,
            predicted_children: Vec::new(),
            admitted_children: 0,
        };
    }

    // 3. Observe directory with Execution::Sequential inside the worker (avoiding nested
    //    rayon oversubscription across J directory workers, matching Frontier).
    #[cfg(feature = "phase-diagnostics")]
    let obs = match ctx.source_root {
        Some(source_root_path) => observe_group_with_phases(
            ctx.policy,
            source_root_path,
            &job.relative,
            source_route.clone(),
            requests,
            ctx.input,
            Execution::Sequential,
            Arc::clone(ctx.resources),
            Arc::clone(ctx.counters),
            ctx.phases,
        ),
        None => observe_peer_group_with_phases(
            ctx.policy,
            &job.relative,
            requests,
            ctx.input,
            Execution::Sequential,
            Arc::clone(ctx.resources),
            Arc::clone(ctx.counters),
            ctx.phases,
        ),
    };
    #[cfg(not(feature = "phase-diagnostics"))]
    let obs = match ctx.source_root {
        Some(source_root_path) => observe_group(
            ctx.policy,
            source_root_path,
            &job.relative,
            source_route.clone(),
            requests,
            ctx.input,
            Execution::Sequential,
            Arc::clone(ctx.resources),
            Arc::clone(ctx.counters),
        ),
        None => observe_peer_group(
            ctx.policy,
            &job.relative,
            requests,
            ctx.input,
            Execution::Sequential,
            Arc::clone(ctx.resources),
            Arc::clone(ctx.counters),
        ),
    };

    // 4. Divergence seal: only clean, failure-free directories expose predicted default children!
    let clean_unsealed =
        route_errors.is_empty() && obs.failed_lanes.is_empty() && is_observation_clean(&obs);
    let predicted_children = if clean_unsealed {
        derive_predicted_children(
            &job.relative,
            &source_route,
            &lane_routes,
            &obs,
            ctx.seal_target_prefetch,
        )
    } else {
        Vec::new()
    };

    PrefetchedEntry {
        key,
        source_route,
        target_routes: lane_routes,
        route_errors,
        observation: Some(obs),
        clean_unsealed,
        predicted_children,
        admitted_children: 0,
    }
}

fn is_observation_clean<C>(obs: &GroupObservation<C>) -> bool {
    for lane_id in obs.group.participating_lanes() {
        let Some(lane) = obs.group.lane(lane_id) else {
            continue;
        };
        for idx in 0..lane.len() {
            let summary = lane.entry_summary(idx);
            if summary.omitted {
                continue;
            }
            if summary.comparison != Comparison::Equal {
                return false;
            }
        }
    }
    true
}

fn derive_predicted_children<C: Clone>(
    parent_rel: &Path,
    parent_source_route: &Option<Arc<AdmittedRoute>>,
    parent_target_routes: &[(usize, Option<Arc<AdmittedRoute>>)],
    obs: &GroupObservation<C>,
    seal_target_prefetch: bool,
) -> Vec<PrefetchJob<C>> {
    type ChildLaneList<C> = (OsString, Vec<PrefetchJobLane<C>>);
    let mut grouped: BTreeMap<Vec<u8>, ChildLaneList<C>> = BTreeMap::new();

    for lane_id in obs.group.participating_lanes() {
        let Some(lane) = obs.group.lane(lane_id) else {
            continue;
        };
        let parent_tgt = parent_target_routes
            .iter()
            .find(|(id, _)| *id == lane_id)
            .and_then(|(_, r)| r.clone());

        for idx in 0..lane.len() {
            let Some(descent) = lane.default_descent(idx) else {
                continue;
            };
            if !descent.sides.any() {
                continue;
            }
            let name = lane.entry(idx).name;
            let key = name.as_encoded_bytes().to_vec();
            let entry = grouped
                .entry(key)
                .or_insert_with(|| (name.to_os_string(), Vec::new()));
            entry.1.push(PrefetchJobLane {
                lane: lane_id,
                sides: descent.sides,
                context: descent.context.clone(),
                parent_target_route: parent_tgt.clone(),
                target_route: None,
            });
        }
    }

    let mut out = Vec::with_capacity(grouped.len());
    for (_, (name, mut lanes)) in grouped {
        if seal_target_prefetch && lanes.iter().any(|l| l.sides.target) {
            continue;
        }
        lanes.sort_by_key(|l| l.lane);
        let child_rel = join_rel(parent_rel, Path::new(&name));
        out.push(PrefetchJob {
            relative: child_rel,
            name: Some(name),
            parent_source_route: parent_source_route.clone(),
            source_route: None,
            lanes,
        });
    }
    out
}

fn join_rel(base: &Path, sub: &Path) -> PathBuf {
    if base.as_os_str().is_empty() {
        sub.to_path_buf()
    } else if sub.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(sub)
    }
}
