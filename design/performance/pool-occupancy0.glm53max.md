---
type: Design
title: Pool occupancy and queueing histograms for the caller-owned Rayon frontier
description: What occupancy and queueing signals the borrowed-pool frontier can honestly produce, which Rayon 1.12 hooks exist, how log-spaced duration-weighted histograms are defined and merged into diagnose JSON, and what occupancy can never tell us.
resource: /design/performance/pool-occupancy0.glm53max.md
status: proposed-design
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61b4c790ffeG4MzEkgTcmpoJS"
    title: Independent occupancy design wave (GLM 5.3 max) answering the human histogram commission
  - resource: /perf/README.md
    title: diagnose instrument semantics, existing counters, and the instrumented-builds-are-not-timing rule
  - resource: /tree/compare/src/frontier.rs
    title: Frontier reducer, dispatch closure anatomy, ParallelDiagnostics and the single-mutex transition points
  - resource: /tree/compare/src/parallel.rs
    title: ParallelWalk install-per-epoch structure and borrowed caller-owned pool
  - resource: /tree/api/examples/perf.rs
    title: diagnose command, Sample plumbing, and instrumented-build feature gates
  - resource: /perf/runner/src/execution.rs
    title: Campaign Sample fields and the free-form details channel
  - resource: /perf/runner/src/report.rs
    title: Paired descriptive spreads that histograms must not leak into as timing claims
  - resource: /perf/runner/src/process.rs
    title: Child stdout/stderr retention that a JSON-emitting instrument composes with
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Kernel-side layer map this userspace view must stay separate from
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/lib.rs"
    title: "ThreadPoolBuilder surface: start_handler/exit_handler types, spawn_handler, thread_name, breadth_first deprecation"
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/thread_pool/mod.rs"
    title: install, current_thread_index/current_num_threads semantics, current_thread_has_pending_tasks boolean
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/registry.rs"
    title: "Registry internals: main_loop handler invocation, WORKER_THREAD_STATE, inject/in_worker paths, find_work and steal order, private injector"
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/job.rs"
    title: JobRef as closure-plus-latch with no per-job hook, and StackJob injection
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rayon-core-1.13.0/src/sleep/counters.rs"
    title: Private packed sleeping/inactive/JEC counters that no public API exposes
  - resource: "file:///home/rektide/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/crossbeam-deque-0.8.8/src/deque.rs"
    title: Injector len()/is_empty() existence inside the private Registry only
  - resource: /tree/compare/Cargo.toml
    title: parallel-diagnostics feature-gating precedent
verification:
  method: Read-only design wave; every Rayon claim was read directly in the pinned registry sources (rayon 1.12.0 + rayon-core 1.13.0 + crossbeam-deque 0.8.8 from this checkout's Cargo.lock), every diff-dirs claim in the working copy at jj change wonktrnlkzxx (commit 08dbca0a3601, working copy twxvqtwxozkl)
  scope: No code was written or run and no measurements were taken; overhead figures are orders of magnitude to be verified by the implementing slice, not observations
---

# Pool occupancy and queueing histograms

The human asked: for the caller-owned Rayon pools the frontier borrows, "what
kind of occupancy information can we be generating? histograms of these
please." This wave answers three things in order: what is *obtainable* (and
from which side of the Rayon boundary), how histograms over those signals
should be bucketed, merged, and emitted, and what occupancy data structurally
**cannot** tell us regardless of instrument effort. The `diagnose` instrument
([perf/README.md](/perf/README.md)) already reports event counters and
high-water marks; this design turns the same transition points into
distributions, without touching the timing builds.

## 1. Ground truth: what Rayon 1.12.0 actually exposes

Verified in the registry sources this checkout pins (`rayon 1.12.0`,
`rayon-core 1.13.0`, `crossbeam-deque 0.8.8`):

| Surface | Semantics (file:line in rayon-core-1.13.0/src) | Occupancy value |
| --- | --- | --- |
| `start_handler(Fn(usize)+Send+Sync)` | Runs once per spawned worker thread after the thread-local `WORKER_THREAD_STATE` is set, before the work loop (`registry.rs:910-938`) | Worker index → OS thread id map; thread-start count and latency; never per-job |
| `exit_handler(Fn(usize))` | Runs once per worker at pool termination, after the loop exits | Thread lifetime bounds per worker |
| `spawn_handler(FnMut(ThreadBuilder))` | Replaces thread creation entirely; caller must invoke `ThreadBuilder::run()` (`lib.rs:433-449`) | Nothing occupancy-specific; changes spawn semantics, avoid |
| `thread_name(FnMut(usize)->String)` | Cosmetic naming only | None |
| `current_thread_index()` | `Some(idx)` on a worker of the current registry, `None` on a foreign-pool worker or the caller thread; stable for the thread's lifetime (`thread_pool/mod.rs:211-235,437-443`) | Executing-worker identity per job |
| `ThreadPool::current_num_threads()` | Fixed length of `thread_infos` for explicitly-sized pools | Pool width P |
| `install(op)` | From a non-worker: wraps `op` as a `StackJob`, pushes it into the registry-private `Injector`, and blocks the caller on a `LockLatch` (`registry.rs:516-540`); from a same-pool worker: runs inline; from a foreign-pool worker: injects and the caller keeps stealing while waiting (`registry.rs:542-563`) | Epoch entry path; caller-blocked time is observable from our side only |
| `current_thread_has_pending_tasks()` | Boolean "my own local deque non-empty", callable only on a worker, inherently racy (`thread_pool/mod.rs:237-262`) | The only public queue-depth *shape*, and it is a boolean |
| Work order (`find_work`, `registry.rs:833-842`) | Own local deque pop → own broadcast stealer → random-start victim scan of other workers' deques (`steal`, `registry.rs:873-905`) → registry `Injector` | Steal outcome is inferable (spawner ≠ executor); search effort is not |
| Local deques | crossbeam `Worker::new_lifo()` per thread by default (FIFO only via deprecated `breadth_first`, `lib.rs:590-621`) | LIFO preference is what the dispatch-order comment in frontier.rs relies on |

What does **not** exist as a public surface, and therefore cannot be claimed:

- No per-job start/finish hook. `WorkerThread::execute` calls `job.execute()`
  directly (`registry.rs:864-867`); a `JobRef` is just an erased `FnOnce` plus
  latch (`job.rs`). Per-job timing must wrap the closure *we* spawn — which we
  can, because every frontier job funnels through one `dispatch` function.
- No idle/parked thread counts. Sleeping-thread, inactive-thread and
  jobs-event counters are packed into one private `AtomicCounters`
  (`sleep/counters.rs:3-16`); `Registry` itself is `pub(super)`.
- No global queue depth. `Injector::len()` exists in crossbeam-deque 0.8.8
  (`deque.rs:2003`) but the injector is a private field of the private
  Registry; `Registry::wait_until_primed` (offered "for benchmarking
  purposes", `registry.rs:386-394`) is likewise `pub(super)`.
- One caveat for any future `use_current_thread` experiment: index 0 then
  never runs the spawn/exit handlers (`lib.rs:534-550`). Our pools are
  normally spawned workers only.

## 2. What diff-dirs owns (the actual instrument points)

The frontier is unusually instrumentation-friendly because every interesting
transition already passes through one short-held mutex
([frontier.rs](/tree/compare/src/frontier.rs)):

- **Admission** — `pump()` reserves nodes under the mutex (`reserve`, demand
  slots included and labeled), pushing `Job`s out; J/K budget checks and the
  speculative-stall observation happen here (`frontier.rs:522-562`).
- **Dispatch** — the single `dispatch` function `scope.spawn`s closures in
  reverse order so the demand cursor is submitted last (LIFO preference,
  `frontier.rs:633-647`). Each closure locks, calls `start(id)`, runs `inspect`
  **outside** the lock, locks again for `complete(id, result)`, then
  recursively dispatches successors.
- **Epoch boundary** — `next_finalized` opens a `rayon::scope` per `next()`
  call (`frontier.rs:281-312`), reached through `pool.install` in
  `ParallelWalk::next` ([parallel.rs](/tree/compare/src/parallel.rs)). `set_stop`
  timestamps the drain start; scope join closes the epoch.

So a per-job record costs: one `Instant::now` in `reserve` (already under the
lock), two in the closure around `inspect` (the only additions outside a
critical section), one in `start`/`complete` (already under the lock, already
taken for `update_clock`), plus `rayon::current_thread_index()` at the top of
the closure. No new atomics, no allocation on the hot path — records live in
the existing arena nodes.

## 3. Obtainable signal catalog

| Signal | Definition | Source | Overhead class |
| --- | --- | --- | --- |
| Job wait (`wait_ns`) | `start`-lock entry minus admission timestamp | `reserve` + `start` | ~2 clock reads under existing locks |
| Job run (`run_ns`) | Closure timestamps bracketing `inspect` | `dispatch` closure | 2 clock reads outside locks |
| Job machinery (`finish_ns`) | `complete`-lock entry to successor spawn return | closure + `complete` | 1 clock read |
| Spawner vs executor | `current_thread_index` at spawn site vs closure top | both sides of `scope.spawn` | 1 TLS read |
| Demand/speculative label | Already tracked per node | `reserve` | none |
| Job size | Entries classified + children discovered, from the completed `ComparedPair` | `complete` | arithmetic under held lock |
| Active/outstanding occupancy integral | Piecewise-constant `(active, outstanding)` time series; every transition is under the frontier mutex, so the integral is exact, not sampled | `pump`/`start`/`complete` | 1 clock + 2 bucket stores per transition |
| Worker busy fraction | Per-worker `Σ run_ns` (and `Σ finish_ns`) over per-worker span first-start→last-complete | derived from job records | none extra |
| Epoch drain | Already `drain_nanoseconds`/`max_drain`; upgrade to per-epoch distribution | `set_stop`→scope join | already paid |
| Epoch time-to-first-start | First job `start` minus epoch entry | job records | none extra |
| Worker index → tid | `start_handler` records `std::thread::current().id()`/tid per index | pool build | one-time |
| Inter-epoch gaps | Caller-side timestamps between `next()` returns and calls | perf example loop | none in library |

The occupancy integral is the key generalization: today's
`active_job_nanoseconds` is `∫ active dt` sampled only at start/complete
(`update_clock`, `frontier.rs:599-605`). Recording the same integral at *every*
transition (including `pump` admissions) yields exact duration-weighted
distributions of both `active` and `outstanding`, and its `active` marginal
must equal the existing counter — a built-in consistency check.

## 4. Histogram design

**Time domain (wait, run, finish, drain, time-to-first-start):** one fixed
schema, 1-2-5 decades in nanoseconds from 10² to 10¹⁰ — edges
`100, 200, 500, 1e3, 2e3, 5e3, … 1e10` (24 buckets) plus underflow/overflow.
Two clock reads per job resolve comfortably against the ~µs floor of a
`getdents64`-driven inspection. Fixed literal edges make histograms from
different runs, workers and epochs *additive*: merging is bucket-wise count
summation after asserting edge equality. The schema id ships in the JSON so a
future change is detectable, not silent.

**Count domains:** `active` (0..=P) and `outstanding` (0..=J) are tiny integer
domains — one bucket per value, no binning, duration-weighted in nanoseconds.
Job entry counts use `ceil_log2(entries+1)` buckets.

**Views worth emitting:**

- `wait_ns` and `run_ns` overall, and `wait_ns` split by
  spawner-equals-executor vs mismatch (the steal/injection lower bound).
- `run_ns` per entry-count bucket (size-vs-duration correlation: is the tail
  a few big directories or uniform small ones?).
- per-worker `run_ns`/`wait_ns` plus job counts (imbalance and the
  wide-shape no-fanout case).
- duration-weighted `active` and `outstanding` distributions per walk, with
  their integrals; `outstanding` at admission (event-weighted) complements
  `speculative_budget_stalls` by showing whether K-pressure *persists* or
  blips.
- per-epoch `drain_ns` and `time_to_first_start_ns` distributions.

**Merge rules:** aggregate only within one (P, J, K, label, revision)
configuration; never across bucket schemata; report merged histograms as
distributions with their sample counts, and never as paired-spread evidence —
[report.rs](/perf/runner/src/report.rs) spreads describe *timing* samples, and
instrumented runs stay outside that matrix (standing rule,
[perf/README.md](/perf/README.md): instrumentation adds work and is never
substituted for timing samples).

**Emission path:** `diagnose` becomes a two-channel instrument — one JSON
document on stdout (`{schema, mode, p, j, k, counts: <existing
ParallelDiagnostics>, histograms: {…}, histogram_schema: {…}}`), human summary
on stderr. The runner already retains child stdout verbatim
([process.rs](/perf/runner/src/process.rs)) and parses child JSON into
`sample.details["observation"]` ([execution.rs](/perf/runner/src/execution.rs));
a campaign workload variant can drop the same document into
`sample.details["physical"]` unchanged, because `details` is a free-form
`serde_json::Value`. The compare crate stays dependency-free: it exposes plain
edge/count arrays and the example serializes them. Raw per-job records
(enabling later re-bucketing without re-running) are proposed as a separate
`--jobs PATH` side file, capped, rather than inline JSON bloat — a fork below.

## 5. Capture mechanism comparison

| Mechanism | What it buys | Cost / risk | Verdict |
| --- | --- | --- | --- |
| Closure + transition wrapping at `dispatch`/`reserve`/`start`/`complete` | Everything in §3; exact, no sampling error | A few clock reads per job, most under already-held mutexes; expect well under 1% of a job whose `inspect` performs even one directory read (to be verified, not assumed) | Primary mechanism |
| Occupancy integral in the frontier mutex | Exact duration-weighted `active`/`outstanding` | One clock + two bucket stores per transition | Primary mechanism |
| `start_handler`/`exit_handler` on the caller-built pool | index→tid map, thread-start latency, confirmation P threads really spawned | One-time, zero hot path | Cheap adjunct; handlers belong to the perf example's pool construction, not the library |
| Sampler thread polling shared atomics | Wall-aligned occupancy independent of job boundaries | Cannot see Rayon-internal state anyway (§1); adds a runnable thread that perturbs small-P runs; sampling error | Optional cross-check only, cadence recorded, off by default |
| `spawn_handler` | Thread-creation control | Changes semantics; nothing occupancy-specific | Do not use |

**Gating:** extend the existing `parallel-diagnostics` feature
([Cargo.toml](/tree/compare/Cargo.toml)) rather than adding a parallel
`parallel-histograms` feature — one instrumented build, one `cfg(any(test,
feature = "parallel-diagnostics"))` seam already threading `stats` through the
frontier. The timing/instrumented split stays exactly as the README's
`target/frontier-timing` vs `target/frontier-instrumented` discipline.

## 6. What occupancy cannot tell us (explicit)

- **Not CPU utilization, not syscall overlap.** Mean active-job occupancy is
  duration-weighted job presence; the README already says this and histograms
  refine the distribution, not the meaning. CPU-side truth is the kernel
  layers ([kernel-accounting](/design/performance/kernel-accounting0.glm53max.md)):
  per-worker `/proc/<tid>` tick deltas against the index→tid map, `wait4`
  rusage for the process.
- **Not Rayon scheduler internals.** Idle/sleepy/parked thread counts and the
  global injector backlog are private (§1). `wait_ns` conflates deque
  residence, steal transit, lock queueing, and workers being parked; we can
  report our lock-held/lock-wait share (the mutex is ours) but not Rayon's
  decomposition of the remainder.
- **Our "queue depth" is the admission ledger, not Rayon's queues.** Jobs
  admitted by `pump` are immediately `scope.spawn`ed; `outstanding` measures
  J-budget occupancy, which is the knob we actually control — the right
  quantity, but it must not be described as scheduler backlog.
- **Steal detection is outcome-only.** Spawner≠executor proves cross-worker
  movement; failed steal searches, steal retries, and sleep/wake transitions
  are invisible.
- **Busy-fraction residuals are unattributed.** Per-worker gaps between our
  jobs are steal search, parking, allocator, or Rayon machinery; without the
  kernel adjunct we can bound them, not explain them.
- **The instrument perturbs.** Clock reads, bucket stores, and the extra
  record fields change the instrumented build's own behavior; that is why
  instrumented output never enters the paired timing matrix.
- **Occupancy ≠ progress.** A worker can be "active" in a directory
  inspection that is blocked in D state on IO; occupancy histograms say jobs
  are resident, not that they advance. Cross-check `io_pressure` fields and
  per-thread ticks before reading a low-occupancy tail as scheduler slack
  versus storage latency.
- **Epoch gaps are caller time by design.** "No jobs run between calls"; the
  walk cannot see return-to-next-call gaps, only the example loop can.

## 7. Proposed forks (not decidable alone)

1. One `parallel-diagnostics` feature (recommended) vs a sub-feature for
   histograms — build-matrix simplicity vs stricter provenance that a binary
   carries no histogram code when unrequested.
2. Raw per-job records: side file (recommended), inline-capped, or
   aggregates-only. Raw records allow re-bucketing after the fact; aggregates
   are smaller and schema-stable.
3. Sampler thread in `diagnose` as an optional mode vs dropped entirely.
4. 1-2-5 decade edges (recommended, dashboard-familiar) vs pure powers of two
   (simpler mental model) — pick one schema; merges require identical edges.
5. JSON-on-stdout for `diagnose` changes its current text output shape; keep
   the human Debug line on stderr (recommended) or preserve both on stdout.
6. Whether per-frame/serial backends get parallel instrument parity, or the
   instrument stays frontier-only.

## 8. Verification honesty

Rayon surface claims were read in the pinned sources; nothing here was
executed. The implementing slice should add the consistency check
(`active`-histogram integral equals `active_job_nanoseconds`), an overhead
self-report (instrumented epoch counts and clock-read counts per job), and a
smoke run on the `wide` shape (no fanout → occupancy should pin near 1,
wait near zero) plus `dense`/`skewed` for contrast — and record any
divergence between expected and observed overhead rather than smoothing it.
