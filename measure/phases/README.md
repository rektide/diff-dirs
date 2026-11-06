---
type: CrateGuide
title: Per-run phase diagnostics
description: Explicit phase-class timing and count-only selected-comparison work, with checked bounded recorder ownership.
resource: /measure/phases/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e5009bd83ffehhoGoyVjYkbBmu"
    title: Extends the existing recorder with v2 observed-comparison classes and count-only work/idle peaks, retaining prior timing semantics
  - resource: /measure/phases/src/lib.rs
    title: Actual class table, work counters, guarded timing, bounded allocation and merge rules
---

# diff-dirs-measure-phases

Per-run phase-class counters for the diff-dirs measurement instruments. The
package owns the recorder contract — a fixed versioned class table, declared
outcome domains, guarded monotonic timing, padded relaxed-atomic shards,
checked merges and optional logarithmic histograms — and nothing else: no
domain dependencies, no serializer, no filesystem access, no ambient
thread-local active recorder. The operation instrument converts plain
snapshots into JSON.

Durations are summed userspace service spans: elapsed nanoseconds at a named
library boundary, including waiting or descheduling inside that boundary.
They are not CPU time, kernel-only time or exclusive wall-time partitions,
and parallel sums may exceed whole-operation API time. An accumulated
duration is already a sum; never multiply it by its count.

## Recording rules

- Resolve the shard and take the start clock before the expression; stop the
  clock immediately after it returns; update counters afterwards. Error
  wrapping outside the recorded expression stays outside its duration.
- `?` inside a recorded closure records a normal `error` outcome; a guard
  dropped by unwinding records `aborted` and invalidates the run. A counter
  failure or overflow marks diagnostics invalid rather than altering
  behavior.
- No recorder locks or mutable shard borrows span filesystem calls or user
  callbacks; recording never requests facts or retries operations to improve
  diagnostic completeness.
- Merge only after all work has joined; one fresh recorder per destination is
  preferred, with checked merges outside the timed region.

## Features

- `phase-histograms` — compile in per-class 65-bucket `zero-log2-ns-v1`
  histograms (bucket 0 is exactly 0 ns; bucket `k+1` covers `[2^k, 2^(k+1))`
  ns). Off by default; histogram updates and allocation are absent from
  counter-only builds.

## Storage

Fixed padded shard arrays of `AtomicU64` with relaxed updates. A recorder
configured with `P` worker shards allocates `P + 1`; worker hint `i` selects
shard `1 + i % P` and non-worker work uses shard 0. Allocation is bounded by
class count, shard count and bucket count — never by entries or paths — and
checked against a configured memory bound. The crate has no dependencies.

## Selected comparisons

The current class table is `diff-dirs.phases-v2`: FIEMAP and extent comparison are
active, with named comparison opens/reads/verifications/bindings and content/layout
sample/full/exact expressions. Reserved privacy/dedupe classes remain unimplemented.
Physical classes measure actual after-cache operations; comparison expressions do
not include all hash-update CPU work or pretend to partition API time.

`PhaseContext::work(WorkCounter, amount)` has no clock read. Ordinary counters add
with overflow detection; idle scratch/descriptor peaks update by maximum, and
snapshot merges preserve that distinction. `WORK_COUNTERS` names the snapshot's
fixed-array order: delivered content bytes/read attempts, FIEMAP pages/SYNC attempts,
source sample/full hits, prefix rereads, exact source passes, map hits/rereads,
sample rejections/full reaches and idle peaks. These are neither RSS nor a total
process FD high-water mark. See [selected comparisons](../../tree/inspect/comparison.md)
for the observation and resource contracts. No recorder is installed implicitly.
