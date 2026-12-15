---
type: CrateGuide
title: Paired and multi-lane tree comparison
description: Unified lending pull Walker traversal, bounded read-only prefetch, prefix summaries, and read-only audit.
resource: /tree/compare/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-22 }
updated: { by: "model:google/gemini-4-carbon#high", at: 2026-12-15 }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: Updated crate guide for 0.13.0 unified Walker, WalkerConfig, Step::{Group, Finish, Cleanup}, and Walker-backed Walk/PoolWalk/audit
  - resource: "opencode://ses_e61a61730ffeutznwHTPSh88xz"
    title: Links the source-grounded guide to inspecting semantic continuation obligations and coverage
  - resource: "opencode://ses_e7a2771c3ffez3sv1oPgD5gPH4"
    title: Reviews and promotes typed frontiers and execution-demand boundaries
  - resource: "opencode://ses_e9d314c29ffeboK450qrHM3qhF"
    title: Updated facade and API-test ownership after the final workspace relocation
  - resource: "opencode://ses_e9d737832ffeiy0f6OibOWOKSp"
    title: Extracted traversal and recursive audit while preserving frontier semantics and facade type identities
  - resource: /tree/compare/src/walker.rs
    title: Unified lending pull Walker, GroupVisit, DirFinish, CleanupFrame, and snapshot/resume primitives
  - resource: /tree/compare/src/walker_prefetch.rs
    title: Bounded J/K and demand-reserve read-only prefetch with divergence and target-mutation sealing
  - resource: /tree/compare/src/walk.rs
    title: Compatibility Walk, walk_checked, and walk_scoped wrappers over Walker
  - resource: /tree/compare/src/audit.rs
    title: Read-only recursive audit and audit_scoped over Walker
  - resource: /README.md#unified-observation--streaming-execution-0130
    title: Governing 0.13.0 observation and streaming execution split
---

# Paired and multi-lane tree comparison

`diff-dirs-tree-compare` owns the single unified pull-based [`Walker`](src/walker.rs)
traversal engine, optional bounded read-only directory prefetch, compatibility
paired `Walk`/`PoolWalk` iterators, prefix `Summary` accounting, and read-only
recursive `audit`/`audit_scoped`. It never performs filesystem mutation.

Neutral observation primitives and `ComparisonRecipe`s come from
[`diff-dirs-tree-inspect`](../inspect/README.md) and are re-exported directly
with identical type identities. The [`diff-dirs-tree-api` facade](../api/README.md)
provides the public read-only entrypoints for downstream callers.

## Unified `Walker` pull traversal

`Walker<P, S, A>` replaces the retired `0.12` separate single-target,
multi-target, audit, and manifest schedulers with one neutral, observation-driven
DFS state machine parameterized by:

- `P: ObservationPolicy` — pure read-only policy (`bind_root`, `names`, `shape`,
  `validate_lane`).
- `S` — walker-owned per-lane open-frame state (e.g., `()` for read-only walks
  or `LaneFrame` for streaming writers).
- `A` — walker-owned per-lane postorder accumulator (e.g., `()` or summary
  counts).

```rust,no_run
use diff_dirs_tree_compare::{LaneSpec, ObserveAll, Step, Walker};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
let mut walker = Walker::<_, (), ()>::bind_roots(
    ObserveAll::paired_only(),
    "/source",
    vec![LaneSpec::new("/receiver-a"), LaneSpec::new("/receiver-b")],
)?;
while let Some(step) = walker.next_step()? {
    match step {
        Step::Group(visit) => {
            for lane_id in visit.participating_lanes() {
                let lane = visit.lane(lane_id).unwrap();
                println!("lane {lane_id} at {:?}: {} entries", lane.relative(), lane.len());
            }
            visit.commit_default();
        }
        Step::Finish(finish) => {
            println!("lane {} finished {:?} ({:?})", finish.lane, finish.relative, finish.coverage);
        }
        Step::Cleanup(cleanup) => {
            eprintln!("lane {} failed at {:?}: {}", cleanup.lane, cleanup.relative, cleanup.primary_error);
        }
    }
}
# Ok(()) }
```

### Three-step lending protocol and memory bounds

`Walker::next_step()` yields a lending `Step<'_, P, S, A>`:

- **`Step::Group(GroupVisit)`:** Presents one live `ObservedGroup` for the
  current directory across all participating lanes. Callers inspect demand-masked
  `ObservedLane`s, optionally enrich live cells via `visit.lane_mut(lane)` or
  `visit.enrich_*`, and either:
  - call `visit.commit_default()` to adopt `ObservationPolicy::shape`'s default
    descents,
  - call `visit.commit(CommitPlan)` to supply explicit per-lane `ChildChoice`s
    (custom descent sides, contexts, child states/accumulators, or pruning), or
  - drop `visit` uncommitted (pruning all children cleanly and releasing the
    live group immediately).
  Live observation batches never queue ahead of the active step on non-prefetch
  walks (`peak_live_batches <= 1`, `peak_queued_prepared == 0`), and the
  active-ancestry `AdmittedRoute` stack stays strictly `O(depth)`.
- **`Step::Finish(DirFinish)`:** Emits in strict postorder for each lane once all
  of its committed children have closed, reporting `Coverage::Complete` or
  `Coverage::Partial { pruned_children }` and returning ownership of `state` and
  `acc`. Callers can call `finish.fail_finalization(...)` if a postorder
  finalization step fails.
- **`Step::Cleanup(CleanupFrame)`:** Emits in mandatory postorder unwind for any
  lane that failed observation, route validation, `visit.fail_lane(...)`,
  `walker.abort_lane(...)`, or `walker.abort_all(...)` — including unentered
  pending siblings (`was_visited == false`) whose pre-opened state requires
  cleanup. Healthy peer lanes continue independently unless aborted.

### Configuration, `DirectoryInput`, and snapshots

`Walker::bind_roots_with_config(policy, source_root, lanes, config)` accepts a
[`WalkerConfig`](src/walker.rs):

- `execution`: `Execution::Sequential` (default) or `Execution::Parallel`
  (within-group slot evaluation on the current Rayon pool when feature
  `parallel` is enabled).
- `route_validation`: `RouteValidation::ScopeStable` (default) or
  `RouteValidation::RevalidateOnChild`.
- `input`: any [`DirectoryInput`](../inspect/src/observation.rs)
  (`Physical`, `DeclaredExact`, `TargetCensus`, or mixed `Manifest`).
- `resources`: optional shared `Arc<ObservationResources>`.
- `phases` (feature `phase-diagnostics`): optional `PhaseContext` attribution.
- `prefetch` / `prefetch_pool` / `seal_target_prefetch` (feature `parallel`):
  bounded `J`/`K` + demand-reserve read-only directory prefetch
  (`WalkerConfig::with_prefetch`, `with_prefetch_in_pool`,
  `with_target_prefetch_sealed`). When target mutation is possible, target
  prefetch is sealed so speculative workers never race live target writes.

`Walker::snapshot_frames()` and `Walker::resume_from_snapshot` (plus
`resume_from_snapshot_with_pending`) expose pure data-only stack frames
(`SnapshotFrame`, `SnapshotLane`, `SnapshotPendingChild`) for quiescent
continuation layers such as [`QuiescentSync`](../../transfer/sync/README.md#quiescent-continuation-quiescentsync-and-partsv6).
Live `AdmittedRoute`s, `AcquisitionCell`s, and metadata never cross a snapshot;
resumption re-admits all active-ancestry routes afresh.

`Walker::metrics()` returns exact [`WalkerMetrics`](src/walker.rs) covering
active/peak live batches, active/peak route nodes, route validation checks,
group/finish/cleanup counts, `ObservationCountersSnapshot`, and
`PrefetchMetrics`.

## Compatibility paired `Walk`, `PoolWalk`, and `audit`

For callers that want streaming `DirDiff` records or read-only side audits
without implementing `ObservationPolicy` directly, this crate provides thin
wrappers built directly on `Walker`:

- `walk`, `walk_checked`, `walk_scoped`, and `walk_with_options*` return a
  [`Walk`](src/walk.rs) iterator yielding `Result<DirDiff, Error>`, with
  `prune_here()` and `into_summary() -> Summary`.
- With feature `parallel`: `walk_in_pool`, `walk_in_pool_checked`, and
  `walk_in_pool_scoped` return a [`PoolWalk`](src/parallel.rs) backed by
  `Walker`'s bounded `J`/`K` prefetch on the caller's `rayon::ThreadPool`
  (`ParallelLimits::for_pool(&pool)`).
- `audit` and `audit_scoped` run read-only recursive side validation over
  `Walker`, returning `Result<Audit, AuditFailure>`.

Features forward down to `diff-dirs-tree-inspect`: `file-comparison`,
`native-dirent`, `parallel`, `profile-zones`, `phase-diagnostics`, and
`phase-histograms`. Sequential execution remains the default.
