---
type: Design
title: Parent proposal for phase-class duration counters
description: Feature-gated per-class count and duration accumulation across comparison checks, observation and effects, emitted through the perf instruments into paired campaigns.
resource: /design/performance/phase-counters-parent0.glm53max.md
status: proposed-design
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61db1e41ffe6iC2LUKA5tNSqr"
    title: Parent grounds the FIDEDUPERANGE/FIEMAP status, commissions the measurement waves and authors this independent counters proposal
  - resource: /perf/README.md
    title: Harness rules, diagnose mode and the instrumented-versus-timing build separation this proposal must respect
  - resource: /tree/inspect/src/comparison.rs
    title: Actual Comparator seam, StatChecks classes and the legacy short-circuit order
  - resource: /perf/operation/src/main.rs
    title: Current single api_ns emission with operation counts
  - resource: /perf/runner/src/execution.rs
    title: Sample fields, campaign pairing and the free-form details channel
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Future FIEMAP observation and dedupe-executor classes the counter family must accommodate
verification:
  method: Source reading of the harness, comparator and runner; no new measurements or code
  scope: Design only; independent Sol-high and implementation waves follow, so nothing here is accepted
---

# Recommendation

Add a **`PhaseRecorder`**: per-class `(count, duration)` accumulators with optional
log-bucket histograms, collected at three explicit seams and emitted only through the
instruments. Compile it behind a cargo feature so ordinary builds — and every timing
binary — carry none of it, matching the harness rule that instrumented builds are
never substituted for timing samples ([perf README](/perf/README.md)).

Today `perf/operation` reports one `api_ns` for a whole mirror
([main.rs](/perf/operation/src/main.rs)). A stat fast-path rejection, an `mtime`
comparison, a `readlink`, and a future FIEMAP merge all collapse into one number, so
campaigns can pair configurations but cannot attribute time. Counters fix exactly
that, cheaply and deterministically, without adopting a tracing runtime for
measurement.

## Classes

Class names are stable vocabulary; durations are wall-clock nanoseconds per class.

| Group | Classes (initial) | Notes |
| --- | --- | --- |
| Comparison | `structural`, `stat.size`, `stat.mtime`, `stat.mode`, `symlink.readlink`, `comparator.other` | One leaf may hit several classes; the recorded set must reflect the actual short-circuit evaluation, never force all checks to run. |
| Observation | `listing`, `attributes`, `link.target` | Fact acquisition in `tree/observe`, distinct from the predicate that consumes facts. |
| Effects | `clone`, `copy`, `rename`, `mkdir`, `rmdir`, `unlink`, `metadata.write` | `Report` already counts these operations; this adds durations beside the counts. |
| Reserved | `fiemap.map`, `fiemap.merge`, `dedupe.range`, `sharing.recheck` | Unimplemented backends from the [donor-sharing design](/design/comparison/reflink0.gpt6a.md); naming them now keeps the schema stable later. |
| Self | `instrument.null` | A no-op class the recorder times on its own overhead, so campaigns can see instrumentation cost instead of guessing. |

## Mechanics

- **Explicit context, no hidden global.** Thread a `&PhaseRecorder` from walk/`Applier`
  construction down through the comparator wrapper and effect executors. The comparator
  seam already wraps every `compare` call site, so instrumentation never lives inside a
  pure `Comparator::compare` implementation.
- **Shard by worker, merge at finish.** One plain (non-atomic) slot per rayon worker,
  selected by `rayon::current_thread_index()` with a fallback slot for callers outside
  the pool. Hot paths do two `Instant::now()` calls and increments on thread-confined
  data; the merge is a sum at run end. If a wave finds sharding unworkable, relaxed
  atomics are the fallback — say which and why.
- **Histograms.** Optional per-class log-spaced buckets (powers of two, nanosecond
  domain, ~32 buckets with explicit edges in the emission). Histograms answer
  "are mtime checks bimodal because of cache misses?" which totals cannot.
- **Short-circuit preservation.** The legacy stat predicate skips remaining checks
  once size differs ([comparison.rs](/tree/inspect/src/comparison.rs)); instrumentation
  wraps stages as they actually execute and must not reorder or complete the predicate.

## Emission and campaign integration

`perf/operation` (feature-enabled build only) adds a `phases` object to its
observation row: per class `count`, `total_ns`, optional `histogram`, plus the
recorder's null-class overhead. The runner's `Sample.details` channel and pairing
already carry free-form values ([execution.rs](/perf/runner/src/execution.rs)), so
per-class paired spreads need no runner change. Two validity gates mirror
`zero_operations`: a clean run must show zero effect durations, and comparison
counts must not exceed eligible entry counts.

## Relation to the parallel waves

Pool-occupancy measurement attributes *worker* time (wait, run, drain, busy
fraction); phase counters attribute *class* time. Sampled together they let busy
time be explained by class, which is the actual question behind "where does
comparison time go?" This document deliberately does not design the occupancy side.

## Forks for the design and implementation waves

1. Shard-per-worker vs relaxed atomics — decide with contention evidence, not taste.
2. Wrap granularity: per `compare` call plus per internal check, or per check only.
3. Histogram bucket edges and whether totals alone suffice for the first slice.
4. Whether emission also belongs in the `Report` (consumer-visible) or stays
   instrument-only; this proposal says instrument-only first.
5. The feature name (`phase-metrics` suggested) and crate placement of the recorder
   type given `tree/inspect`, `transfer/sync` and the instruments all touch it.

## Verification for the implementing wave

Unit tests for bucketing, shard merge and short-circuit preservation; a campaign
smoke on an owned fixture with a clean/sparse pair showing attributed classes; the
null-class overhead reported honestly; `rkt check` on new documents; separate jj
commits for the recorder, the wiring and the emission.
