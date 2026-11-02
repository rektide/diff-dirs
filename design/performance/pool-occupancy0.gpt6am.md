---
type: Design
title: Attributed Rayon occupancy and frontier queueing histograms
description: Event-driven residence histograms for borrowed-pool directory work, with explicit submission boundaries, worker attribution, and diagnostic-only reporting.
resource: /design/performance/pool-occupancy0.gpt6am.md
status: proposed-design
generated: { by: "model:openai/gpt-6-astra#medium", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61b4c72effeoR9AldrRRFNvus"
    title: Independent Astra-medium occupancy design grounded in frontier implementation and local Rayon sources
  - resource: /perf/README.md
    title: Existing diagnostic meanings and separate instrumented-build discipline
  - resource: /tree/compare/src/parallel.rs
    title: Borrowed pool, J and K limits, and per-next install boundary
  - resource: /tree/compare/src/frontier.rs
    title: Reservation, scoped dispatch, start, completion, and drain accounting
  - resource: /tree/api/examples/perf.rs
    title: Current comparison CSV and diagnostic debug output
  - resource: /tree/api/Cargo.toml
    title: Existing parallel-diagnostics feature forwarding
  - resource: /perf/runner/src/execution.rs
    title: Sample details and workload-owned observation validation
  - resource: /perf/runner/src/report.rs
    title: Existing timing-only pairing and retained-sample validation
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Complementary process, per-thread, syscall, and kernel accounting layers
  - resource: /Cargo.lock
    title: Resolved Rayon 1.12.0 and rayon-core 1.13.0
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-1.12.0/src/lib.rs"
    title: Public reexports of core pool and worker APIs
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/lib.rs"
    title: Pool builder hooks and global current_num_threads semantics
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/thread_pool/mod.rs"
    title: install, pool-local worker identity, and local pending-work Boolean
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/registry.rs"
    title: Thread-local registry identity, cross-pool install, and stealing implementation
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/scope/mod.rs"
    title: Scope spawn wraps a heap job and injects or pushes internally
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/job.rs"
    title: Private job execution machinery and FIFO indirection
verification:
  method: Read standing implementation and exact resolved local Rayon sources; checked this document with the Rekon Markdown checker.
  scope: Design only; no production changes, measurement runs, overhead benchmarks, or sibling-wave consultation.
---

# Recommendation

Extend `parallel-diagnostics` with **event-driven histograms of our directory
jobs**, plus per-worker attributed residence. Keep pool ownership with the
application. Report three distinct things: job latency distributions, time spent
at each frontier occupancy level, and fractions of the declared observation
window spent inside instrumented job spans. None is whole-pool CPU utilization.

The most useful first plot is `active_jobs -> nanoseconds`, next to
`reserved_not_started -> nanoseconds` and submission-to-closure-entry latency.
High-water marks alone cannot distinguish a brief spike from sustained occupancy.
Do not begin with a polling thread or a custom Rayon fork.

## Actual Rayon surface

The lock resolves Rayon **1.12.0**, reexporting pool facilities from rayon-core
**1.13.0**. In these sources builder methods are in `src/lib.rs`, not a
`pool/builder.rs` file; worker TLS is in `registry.rs`, not a separate
`thread_local` module. These are inspected implementation locations, not proposed
dependencies on private modules.

| Surface | What it actually provides | Consequence |
| --- | --- | --- |
| `ThreadPoolBuilder::start_handler` / `exit_handler` | Worker lifecycle callbacks carrying an index, potentially concurrent | Capture worker identity/TID at creation; no per-job or busy/idle notification |
| `spawn_handler` | Custom OS-thread creation with `ThreadBuilder`; caller must arrange `thread.run()` | Wrapping this measures worker lifetime, not job residence |
| `thread_name` | Index-to-name callback at build | Useful profiler labels, no occupancy stream |
| `pool.current_num_threads()` | Count for that pool | Use as explicit denominator; it is not an active-worker count |
| `rayon::current_num_threads()` | Current worker's pool count, otherwise global pool count | Do not call on an external sampler to discover the borrowed pool |
| `pool.current_thread_index()` | Index only if this thread belongs to this pool | Suitable attribution check; `None` is unknown, never worker zero |
| `rayon::current_thread_index()` | Index of current worker's pool, or `None` outside Rayon | Safe in the known target closure; indices alone are not globally unique |
| `pool.current_thread_has_pending_tasks()` | Racy Boolean for calling worker's local deque, or `None` | Neither a queue length nor a pool-wide pending-work gauge |
| `pool.install(op)` | Runs directly when already in the same pool; otherwise injects and waits | Every call is not an enqueue; measure entry latency as a boundary cost |

`registry.rs::in_worker_cold` blocks an external caller on a latch. Its
`in_worker_cross` lets a caller from another pool process that pool's work while
waiting. The target operation's TLS is therefore not the original caller's TLS.
`WORKER_THREAD_STATE` privately identifies the current worker and registry.
Explicit fixed P is preferable for repeatable denominators; public docs reserve
future dynamic sizing when thread count was not specified.

The private scheduler uses worker-local deques, a registry injector, and
additional broadcast/FIFO machinery. `find_work` tries local work, stealing,
then injected work; local default scheduling is LIFO, with steals from the
opposite end. `Scope::spawn` allocates a `HeapJob` and calls `inject_or_push`.
`JobRef`, `StackJob`, `HeapJob`, and `WorkerThread::execute` are private. There
is no public all-job dispatch hook, dequeue timestamp, total queue length,
steal counter, or idle-transition callback in the inspected surface. Submission
worker differing from execution worker is a migration observation, not proof
of one particular steal event. No access to these internals is required here.

Builder hooks cannot be retrofitted onto the borrowed `&ThreadPool`. The harness
may install identity hooks when it builds a pool; consumers may opt into the
same convention. Basic occupancy must work on an ordinary existing pool.

## Job lifecycle: name boundaries we can observe

The [frontier](/tree/compare/src/frontier.rs) already reserves under its mutex,
unlocks, dispatches scoped closures, marks a job started under that mutex,
inspects outside it, then publishes completion and pumps successors. Add a
diagnostic identity `(walk_id, epoch_id, admission_sequence)`, independent of
recycled arena slots, and these monotonic timestamps:

| Timestamp | Capture site | Derived distribution |
| --- | --- | --- |
| R: reserved | `reserve`, at admission-state transition | S−R: reservation-to-submission |
| S: submit intent | Immediately before this job's `scope.spawn` | E−S: submit-to-entry latency |
| E: closure entered | First instrumented statement in spawned closure | A−E: entry-to-start bookkeeping/lock delay |
| A: active | Existing `start` transition under frontier mutex | C−A: legacy active-job residence |
| I: inspect finished | Immediately after `inspect` returns | I−A: inspection envelope |
| C: completed | Existing `complete` accounting transition under mutex | C−I: completion-publication wait; C−R: admission-to-completion |
| X: closure exit | After successor dispatch, just before returning | X−C: reducer/pump/dispatch tail; X−E: closure envelope |

There is **no exact enqueue→Rayon dispatch timestamp** available. S is the
application's submit intent; E includes Rayon wrapper and dispatch overhead
before our first instruction. A returned `spawn` timestamp would be unsafe as
an enqueue surrogate: a thief may enter the closure before `spawn` returns.
Capture S by value before submitting. Keep reservation, submission, closure
entry, and inspection start separate; conflating them hides frontier-lock
contention inside an alleged Rayon queue wait.

`complete` decrements active/outstanding before its `pump` returns. The remaining
reduction and successor dispatch are real worker work outside the existing
active counter. Conversely, a started job waiting to publish remains active.
Preserve this legacy definition and name the new envelopes explicitly.
Wrapping only the outer `install` cannot recover these per-job boundaries.

At each `ParallelWalk::next`, additionally record caller-before-install,
target-closure-entry, target-closure-exit, caller-after-install. Emit
install-entry latency, epoch envelope, and return handoff separately. Preserve
the existing ordered-stop→scope-join drain definition, but emit **one drain
histogram observation per stopped epoch**, with stop reason. Include the final
outer-return tail separately rather than silently widening drain.

### Size and outcome correlation

Use a size-by-duration matrix: immediate entries inspected on both sides versus
I−A, with entry-count bins `0`, `1`, `2–3`, `4–7`, etc. Collect counts from the
inspection that already occurred; do not add a census, metadata calls, or retain
paths merely for metrics. The instrumented inspection boundary may need to
return a small diagnostic summary if complete listing counts are unavailable
from `ComparedPair`; record size as unknown until it does. Logical child count
and physical entry count are different measures. Empty/error/partial listings
need explicit outcome and known-size status.

Use separate demand/speculative strata and success/error outcomes. Completed
but uncommitted work still belongs in physical job histograms. If useful later,
tag eventual committed/discarded fate while the node is retained, without
calling all completed work useful. The public committed-prefix summary remains
the correctness view. Histogram correlation is descriptive: directory size
does not control cache warmth, check cost, name sorting, or filesystem layout.

## Occupancy is a time distribution

### Frontier state residence: exact at instrumented transitions

Extend the existing `update_clock` idea: immediately before **every mutation**
of active or outstanding, add elapsed time to the previous state's bins. Flush
at scope join; initialize at epoch entry, so zero-active startup/tail intervals
are retained. Maintain:

- `active[k] += delta_ns` for k active jobs;
- `outstanding[k] += delta_ns` for admitted, not-yet-completed jobs;
- `reserved_not_started[k] += delta_ns` for outstanding minus active.

The last includes reserved jobs not submitted yet and entered closures waiting
for the start lock. Call it frontier backlog, **not Rayon deque depth**.
All these transitions share the existing frontier mutex, so coherent snapshots
and integration need no new polling lock. Flush before admission as well as
start/completion: extending only today's `update_clock` call sites would miss
backlog transitions. For each epoch all residence-bin weights sum to its
declared window. The first moment of `active` reproduces
`active_job_nanoseconds` on the same boundaries.

J bounds outstanding, not workers. K bounds uncommitted speculative directories,
including ready results, not the runnable queue. Keep their high-waters,
committed/admitted/completed totals, demand-reserve uses, and budget-stall event
count beside these plots. K pressure plus low active occupancy suggests a
policy/topology constraint; it does not prove an underperforming pool. Never
convert existing budget-stall observations into stalled nanoseconds. A future
duration gauge would require a maintained predicate updated at all relevant
state changes, with a newly declared meaning.

### Worker-attributed residence

For each `(observation_pool_id, worker_index)`, accumulate closure-envelope
residence and job counts. Report busy fraction as **union of attributed closure
intervals / window duration**, retaining numerator and denominator. Include
zero-job workers; observing only participating IDs biases occupancy upward.

Use per-worker nesting depth and charge time only across depth 0↔1 transitions,
not summed nested spans. User callbacks can invoke Rayon themselves; an outer
inspection may remain open while nested jobs execute on the same worker.
Even union residence is an attribution envelope, not exclusive execution: it
can include waiting or unrelated work executed during nested joins. Keep legacy
summed active-job duration separate; do not clamp logical active count to P or
silently treat its ratio as worker utilization.

Primary denominator: union of target-pool epoch windows for this walk. Secondary
denominator: whole instrumented walk window, explicitly including inter-next
caller gaps and install latency. No library jobs run between joined calls, but
the caller may be doing substantial work. For a pool shared by concurrent walks,
union the windows and worker intervals in a shared observer; summing per-walk
fractions would double count. Until that observer exists, label scope as one
walk's attributed activity, even when its pool is shared.

For a temporal view, optionally accumulate worker residence in fixed-width
windows (for example 1 ms, configurable). Split intervals across window edges;
emit busy-fraction bins in 5-percentage-point bands, weighted by actual window
duration, including a short final window. This answers sustained imbalance
better than a histogram of one fraction per worker alone. Integer active-count
residence remains the primary plot and requires no arbitrary time resolution.

## Histogram format and composition

Use a small fixed integer histogram before introducing a dependency:

- Duration domain: nanoseconds; bucket 0 is exactly zero; positive bucket b
  covers `[2^b, 2^(b+1))` for b=0..63, plus overflow for ≥2^64 ns.
  Store count, exact min/max, and checked wide sum as well as bucket counts.
  Powers of two are intentionally coarse; report quantiles as bucket ranges,
  not invented exact p99 values. Four sub-buckets per octave is an optional
  later schema, justified only if tails need finer resolution.
- Occupancy domain: integer job count, weights in nanoseconds. Use sparse keyed
  bins or bounded storage rather than allocating an unchecked J-sized array.
- Worker fraction: retain exact residence/window integers and derive ratios;
  a 5-point percentage-bin plot must carry its weighting convention.
- Size-duration matrix: entry-count bins above × the same duration bins;
  include an unknown-size row. Bound memory by bin cardinality, not job count.

Merge only matching schema, bucket boundaries, units, scope, timing boundaries,
P/J/K, backend, feature set, outcome/role strata, and workload identity. Sum raw
counts/weights and sums, take min/max of nonempty inputs. Derive quantiles after
merging; never average p95s. Pooled job latency is job-weighted; pooled occupancy
is wall-time-weighted. Also retain per-run summaries so a long run cannot hide
between-run variation. Worker indices are local to a pool lifetime and are not
stable cross-process identities: never merge worker zero across processes as
the same worker. Pool per-worker distributions as a labeled population instead.

An empty histogram has count zero and null min/max/quantiles, not a fake zero
duration. Keep incomplete/panicked observations marked and outside successful
aggregates; distinguish errors returned by inspection from unwinding.

## Capture mechanism and overhead

1. **First slice: diagnostic closure wrappers and existing mutex transitions.**
   Gate timestamp fields, arrays, and updates under `parallel-diagnostics`;
   ordinary builds must compile them away. Start with aggregate fixed histograms
   and per-worker slots, allocated outside traversal. No per-job logging, global
   tracing subscriber, path formatting, or unbounded event vector is necessary.
   Record job-local durations at completion under the already-held lock; a
   worker-local accumulator can reduce added lock hold time if measurements
   justify it. Worker slot storage must support nested calls without holding a
   mutable TLS borrow across user code. Final aggregation happens after join.
2. **Optional sampler: only for live visualization or coarse external metrics.**
   A dedicated OS thread can read observer atomics, not Rayon's private queues.
   Read a single coherent snapshot/versioned tuple rather than subtracting
   independently raced counters. Timestamp actual observations; scheduler
   jitter invalidates a promise of uniform cadence. Weight sampled state by
   observed intervals and label this an estimate that can miss short bursts.
   Sampling the pool by submitting jobs to it preferentially observes available
   workers and adds work to the quantity being measured. Avoid that design.
3. **Optional builder hooks: worker labels and OS-TID correlation only.**
   At application-owned pool creation, capture identity for a separate per-thread
   CPU-accounting pass. Creation/exit encompass idle time and multiple walks;
   they cannot substitute for task envelopes. Preserve caller hook behavior.

Clock reads, larger job captures, histogram writes, cache-line contention, and
longer frontier critical sections all perturb short jobs. Sampling adds wakeups
and coherence traffic even without worker logging. Hook-only lifetime capture
has much lower hot-path impact but provides no occupancy signal. Measure overhead
in a separate matched experiment; do not promise a percentage without evidence.
Keep the [timing/instrumented binary split](/perf/README.md#joined-frontier-versus-retained-controls).

For unwinding, a minimal diagnostic guard can close worker attribution spans;
do not catch or change application panic semantics. If frontier accounting cannot
complete after a panic, mark the observation incomplete rather than repairing
the successful counters or reporting a normal distribution.

## Emission and campaign integration

Today `diagnose` emits a CSV sample followed by debug text, **not machine-readable
diagnostic JSON**. Add an explicit JSON output mode with a versioned object:

```json
{
  "schema": 1,
  "kind": "parallel-occupancy",
  "instrumented": true,
  "scope": "walk-attributed",
  "pool": { "observation_id": "pool-0", "threads": 4 },
  "limits": { "j": 4, "k": 256 },
  "complete": true,
  "windows": {},
  "frontier": {},
  "histograms": {},
  "workers": []
}
```

This is a shape illustration, not an example measured row. Each histogram
contains domain, unit, weight unit, boundaries, counts/weights, and exact totals;
record source/build identity, fixture identity, observation boundaries, and
enabled capture modes alongside it. Serialize after traversal. Retain raw JSON
stdout and validation errors; do not silently parse the debug representation.

The campaign workload adapter validates the JSON and places it at
`Sample.details["parallel_occupancy"]`, retaining current generic Sample fields.
This transport is already available but this instrument is not already wired
into it. **A reporting change is required:** current `pairs()` pairs any success
with timing fields, and `retained()` requires exactly one positive timing scope.
Choose an explicit diagnostic observation kind and teach pairing to exclude it,
or put diagnostic JSON in an attached companion artifact while the timing Sample
continues to describe its uninstrumented run. Do not merely stash histograms in
details and let diagnostic wall time enter the existing paired spreads.

Keep instrumented wall/epoch durations with the diagnostic data for denominators;
they are not performance samples. Comparison across diagnostic configurations
can display per-run occupancy/latency distributions and descriptive spread, with
the same identity controls, separately from speed comparisons.

## Limits and validation targets

Occupancy cannot establish CPU utilization, syscall overlap, disk queue depth,
kernel execution time, steal efficiency, or how busy unrelated tasks in the
same pool are. Zero attributed work does not mean an idle OS thread. A long
submit-to-entry interval can include scheduling, contention, preemption and
instrumentation; it is not a causal classification. A high active count can
mean blocked filesystem calls. Use the complementary
[kernel accounting map](/design/performance/kernel-accounting0.glm53max.md)
for CPU, syscall, and storage claims.

Before implementing acceptance, verify deterministic synthetic lifecycle traces:
duration bucket boundaries; merged-versus-single accumulation; residence-bin
sums; active first moment versus legacy integral; no negative backlog; every
normal admitted job completed at epoch join; worker nesting union; zero-job
workers; partial final windows; error/unknown-size cases. Integration scenarios
should cover P1, J<P, K0, wide no-fanout trees, skewed trees, early divergence,
same-pool nested install, and cross-pool callers. Check output parity against
uninstrumented traversal; preserve separate binaries for actual timing.

## Open forks for synthesis

- Should campaign diagnostics become a first-class observation kind, or attach
  as companion artifacts to existing timing samples? Both need explicit report
  separation; the current timing-only validator cannot accept a null-timing
  successful diagnostic Sample unchanged.
- Is the immediate goal single-walk attribution, or a reusable caller-owned
  observer combining concurrent walks and other wrapped application work? The
  former fits existing diagnostics; whole-pool attribution needs caller adoption.
- Should fixed-window worker plots and OS-TID capture ship with the first
  histogram slice? Event-driven frontier residence and job latency provide the
  strongest initial evidence with less machinery.
- What physical entry-size summary should inspection expose to diagnostics?
  Until that boundary is chosen, report unknown size rather than substituting
  speculative-child count or adding IO.
