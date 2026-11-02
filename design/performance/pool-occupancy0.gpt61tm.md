---
type: Design
title: Frontier occupancy and queueing histograms
description: Observable caller-pool job lifecycles, time-weighted occupancy, histogram transport, and the limits of Rayon instrumentation.
resource: /design/performance/pool-occupancy0.gpt61tm.md
status: proposed-design
generated: { by: "model:openai/gpt-6.1-terra#medium", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61b4c792ffeIrVRfSYP1Hgi6K"
    title: Independent design of frontier occupancy and queueing histograms
  - resource: /perf/README.md
    title: Existing diagnostic definitions and separate timing-build discipline
  - resource: /tree/compare/src/parallel.rs
    title: Borrowed pools, admission budgets, and install boundary
  - resource: /tree/compare/src/frontier.rs
    title: Actual reservation, dispatch, worker start, completion and epoch boundaries
  - resource: /tree/api/examples/perf.rs
    title: Current diagnose and compare instrument output
  - resource: /perf/runner/src/execution.rs
    title: Campaign sample and details channel
  - resource: /perf/runner/src/report.rs
    title: Existing timing-only paired spread semantics
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Complementary per-thread and kernel accounting layers
  - resource: /Cargo.lock
    title: Locked Rayon and rayon-core versions
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-1.12.0/src/lib.rs"
    title: Rayon re-exports of core thread APIs
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/lib.rs"
    title: Builder callbacks and current registry thread count
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/thread_pool/mod.rs"
    title: Pool install, worker identity and local pending-work API
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/registry.rs"
    title: Worker deques, injection, TLS and install implementation
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/job.rs"
    title: Private job execution machinery
verification:
  method: Read the listed repository and locked local registry sources; no implementation or runtime measurements.
  scope: Proposed diagnostic definitions and reporting; not a verified performance or scheduler behavior claim beyond the inspected versions.
---

# Decision in brief

Instrument **this walk's directory jobs**, not an alleged whole-pool monitor.
Record lifecycle durations and time-weighted integer occupancy distributions at
frontier transitions; preserve the existing counters as cross-checks. An optional
sampler may show coarse evolution but cannot discover opaque Rayon queues or
unwrapped work. Report everything from a separate instrumented run, never as a
replacement for the ordinary timing sample. Pool-wide occupancy needs explicit
cooperation from the owner or external observation and remains a different scope.

## Ground truth: the borrowed pool

The lockfile selects Rayon 1.12.0 and rayon-core 1.13.0. In the inspected core
source, each worker has a local crossbeam deque (normally LIFO, configurable
breadth-first); the registry also has an injector for externally submitted work
and separate broadcast queues. Workers pop locally, steal from peers and then
check injected work. These are implementation details, not a stable queue-depth
API. `ThreadPool::current_thread_has_pending_tasks` is a racy **local boolean**,
not a count, global view, or a way to inspect another worker. Internal `JobRef`
and execution helpers are private; they are not general job hooks.

`ThreadPool::install` runs in its target pool and waits for completion. Same-pool
calls execute through the current worker; outside callers inject and wait; a
worker from another pool can execute work from its own pool while waiting. Thus
neither installing nor wrapping the outer closure observes every task in the
target pool. Thread-local state belongs to the executing worker, not the caller.
`pool.current_num_threads()` is the target count; the free function uses the
current registry or global pool outside workers. Pool-specific
`current_thread_index()` returns `None` for other pools/nonworkers; indices are
stable during a worker lifetime but can coincide across pools and potentially be
reused in future versions. Capture pool identity and worker generation if the
owner supplies them; never treat a bare index as process-global identity.

Builder `start_handler` and `exit_handler` run once per worker lifecycle, with
the index, and `thread_name` supplies names. `spawn_handler` customizes **thread
creation** and calls `ThreadBuilder::run`, not task dispatch. These can establish
index-to-OS-TID mappings for an owner-created diagnostic pool, but cannot be
added retrospectively to a borrowed pool and do not report worker busy/idle or
queues. They are not necessary for walk-local histograms.

## Measurements and boundaries

Use a monotonic clock, per-job ephemeral identity and the following precise
boundaries. Call `t_submit` immediately **before** `scope.spawn`; the child may
start before `spawn` returns, so a post-return timestamp is invalid as an enqueue
boundary. It is an observable submission attempt, not Rayon's internal enqueue
or dequeue instant. Carry timestamps in the owned job/closure; do not publish a
partially initialized record to a worker.

| Signal | Definition and interpretation |
| --- | --- |
| Admission delay | `t_submit - t_reserve`, where reserve is inside `pump`; includes time while a batch is formed, unlocked and reverse-dispatched. |
| Submission-to-entry | `t_entry - t_submit`, with entry as first closure instruction. Proxy for scheduling delay plus spawn overhead, not exact queue residence. |
| Entry-to-start | `t_start - t_entry`, start at the frontier's successful `start` transition under the mutex. Includes acquisition contention and diagnostic overhead. |
| Active job | `t_complete - t_start`, ending at the existing `complete` transition before decrement; includes inspection and waiting to acquire completion lock. This matches the existing active integral's boundaries, not closure runtime or pure filesystem work. |
| Inspection | optionally bracket `inspect` itself; distinguish errors and successful observations. Do not include successor dispatch. |
| Drain | per-epoch `set_stop` to after `rayon::scope` join, matching existing `drain_nanoseconds`, excluding final outer install return. Classify stop reason. |
| Job size | actual counts already generated by a completed inspection, e.g. entries listed per side and eligible paired children, if available without another traversal. Record missing/error separately; never equate file byte size with metadata inspection cost. |

For size/duration correlation maintain a bounded two-dimensional histogram:
entry-count buckets × active-duration buckets, with completion count per cell;
optionally separate demand/speculative **at admission** and result class. This
preserves association that independent marginal histograms lose; it does not
establish causation. Size becomes known only at completion. Explicitly define
whether entry counts are original plus target and how partial errors are handled.
Avoid raw path names and unbounded per-job output.

At each serialized frontier transition, integrate elapsed time into histograms
indexed by `active` and by `outstanding - active` before changing the values.
The latter is **reserved but not started**, including not-yet-submitted batch
members and closures waiting for the frontier lock, not Rayon queue depth. The
existing `outstanding` is queued+running and bounded by J; speculative nodes
include completed results and are bounded separately by K plus demand. A joint
active/reserved-not-started time histogram is useful to distinguish lack of
admitted work from work waiting to start. Start and close every observation
window explicitly, including zero-state intervals; report total integrated ns.

Provide two windows: sum of active epoch intervals (begin through scope join)
and complete instrumented walk wall interval. Label denominator and interval
union precisely; caller time between `next` calls is included only in the latter.
The latter requires window transitions outside `install` and adds root setup and
consumer gaps as specified. Occupancy in `0..P` is only valid if tracking unique
workers with at least one observed frontier job, not a raw nested job count.
Existing active counts can exceed unique occupied workers if user callbacks
reenter Rayon; report both if needed, using worker nesting/refcounts and a
separate unknown-worker category. Fraction `sum(active ns)/wall ns` is mean
active **jobs**; unique-worker occupancy divided by `P × wall ns` is the fraction
of worker-time covered by observed frontier jobs, not overall worker utilization.
P and pool identity must be recorded at the relevant window boundaries.

Per-worker job counts and active-duration histograms identify skew. If reporting
per-worker occupied fractions, union overlapping nested intervals via refcounts
rather than summing nested spans. Per-worker aggregation is scoped to a pool
instance and observation window, with unknown identities counted explicitly.
Do not interpret missing indices as idle without an owner-provided complete
worker inventory and exact interval coverage.

## Histogram contract

For durations use integer nanosecond buckets: exact zero, then `[2^k, 2^(k+1))`
for k=0..63, with explicit overflow for larger durations. Keep count, exact
integer sum, min/max, and overflow; bucket boundaries and units are serialized,
not inferred. Quantiles are bucket ranges, not exact values. Count histograms
for active and pending use exact integer bins up to their declared limit and an
overflow bin; their weights are **nanoseconds**, not transition counts. For size
use exact zero then powers of two entries with overflow. Repeated start/finish
events at the same instant contribute zero time but remain in event counts.

Emit pooled and per-worker views with the same schema. Merge by summing only
identically versioned boundaries, units, scope, event definition and weighting;
retain sample/run identity and report count, sum, min/max and overflow. A pooled
job histogram weights jobs, while pooled occupancy weights time; neither is an
equal-run distribution. Never average per-run percentiles or silently merge
different P/J/K, workloads, windows, pool identities or partial failures. Keep
individual samples; if cross-run aggregation is desired, label its weighting.
Use checked/wide counters, and expose any overflow, missing, incomplete or panic
observations instead of silently pretending they completed.

## Capture and transport

Add feature-gated instrumentation alongside `parallel-diagnostics` at `reserve`,
`dispatch`, closure entry, `start`, `complete`, and scope-join boundaries. Wrap
each spawned directory closure, not only `pool.install`; the latter misses
individual jobs and would conflate coordinator and worker execution. Reuse the
frontier mutex's serialized transition clock for consistent integrals; keep
histogram updates bounded and avoid additional allocation or filesystem IO on
the hot path. Clock reads, counters, mutex hold times and extra job fields still
perturb scheduling. A panic/unwind or interrupted sample must mark histograms
partial; diagnostic cleanup must not obscure the original failure.

An optional sampler thread could read purpose-built atomics at a stated cadence
and timestamp every actual observation, then report counts, missed ticks, jitter
and duration weights. It cannot read hidden Rayon queues, and separately read
atomics are not a consistent snapshot without a protocol. It can miss short
jobs, alias periodic behavior and contend for CPU/cache; never present sampled
depth as exact or infer idle from its absence. Transition integration is the
preferred baseline; use sampling only for a time series or less invasive owner
instrumentation whose cost is separately assessed. Builder lifecycle hooks have
small lifecycle costs but require owner cooperation; `/proc` polling is another
separate measurement. Compare instrumented vs uninstrumented behavior only as
an overhead study, never substitute the instrumented build for `compare` timing.

Propose a versioned single JSON `diagnose` observation containing P/J/K,
window definitions, counters, duration histograms, occupancy weighted bins,
worker breakdown, 2-D correlation, and completeness/overflow metadata. The
current `diagnose` prints CSV plus debug text, **not JSON**; a new mode or output
contract is required. A dedicated campaign workload must parse/validate and
place the observation under a namespaced `Sample.details` key while retaining
raw stdout and binary identity; the existing runner does not ingest this
diagnose format automatically. Keep diagnostics separate from timing controls:
`report::pairs` currently pairs successful samples using `api_ns` or `native_ns`
and computes timing spreads only. Do not feed diagnostic elapsed values into
that timing report as ordinary performance evidence; if a diagnostic campaign
uses the existing engine, explicitly prevent its timing pairs from being
interpreted as benchmark comparisons. Preserve failures and schema mismatches.

## Interpretation and validation

Long submission-to-entry with available observed workers suggests a question
about scheduling, other application work or measurement overhead, not proof of
a full Rayon queue. High active with long runs may be blocked filesystem calls,
descheduling, CPU work, lock waits or nested execution. Existing active-job
duration is neither syscall overlap nor CPU utilization; occupancy cannot reveal
steals, total pool jobs, per-deque depth, application work outside wrappers,
I/O completion, runnable state or CPU saturation. Even a deliberately exclusive
pool only rules out other clients if the owner establishes exclusivity.
Complement with the [kernel accounting reference](/design/performance/kernel-accounting0.glm53max.md),
including owner-captured worker TIDs and per-thread CPU ticks where appropriate;
those counters have their own resolution and scope limits.

Before adoption, test deterministic controlled transition traces with a fake
clock, zero/overflow bins, sum-of-bin weights versus window duration, integrated
active count versus existing cumulative active ns, and histogram counts versus
admitted/completed counts. Exercise P=1, J=1, K=0, delayed work, nested work,
errors, early stops, empty epochs, sampling gaps, and merge incompatibility.
Check parity of records/summaries against the noninstrumented implementation and
run separate overhead experiments across small and skewed fixtures. Avoid claiming
exact queue time, CPU usage or true pool occupancy even when checks pass.

## Open forks

- Whether the first deliverable needs both time windows and nested-worker union,
  or only the existing epoch-local active-job integral with explicit limitations.
- Whether entry counts are already reliably accessible for all inspection paths;
  choose an exact size definition and error policy before committing a schema.
- Whether to introduce a separate diagnostic campaign workload or keep JSON
  observations outside the paired timing engine until it supports explicit
  non-timing sample kinds.
- Whether the application can supply pool identity, lifecycle hooks and a
  representative shared workload; without that, whole-pool signals remain out
  of scope rather than being approximated by frontier counters.
