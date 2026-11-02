---
type: Design
title: Per-run phase-class counters with explicit diagnostic ownership
description: Feature-gated counts and monotonic elapsed-duration sums for comparison predicates, fact acquisition and effect primitives, with bounded sharded recording and separate instrumented campaign rows.
resource: /design/performance/phase-counters0.sol61h.md
status: proposed-design
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61b4656cffef0o2hdJtBmV2Qr"
    title: Independent Sol-high design of phase vocabulary, explicit recording seams, diagnostic validity and implementation gates
  - resource: /tree/inspect/src/comparison.rs
    title: Comparator contract, stat-check order and fallible short-circuited timestamp extraction
  - resource: /perf/README.md
    title: Instrumented-build separation, timing boundaries and owned-fixture rules
  - resource: /perf/operation/src/main.rs
    title: Whole-operation API timer, per-destination reports and schema-one JSON emission
  - resource: /perf/runner/src/execution.rs
    title: Operation identity validation and free-form observation retention in Sample.details
  - resource: /perf/runner/src/report.rs
    title: Existing API/native pairing and descriptive spreads
  - resource: /tree/inspect/src/acquire.rs
    title: Physical acquisition seam, cached successes and independently masked facts
  - resource: /tree/inspect/src/check.rs
    title: Refusal-only checks, disabled-check specialization and speculative invocation contract
  - resource: /tree/inspect/src/prepared.rs
    title: Runtime facts versus immutable selected interpretation
  - resource: /tree/observe/src/facts.rs
    title: Cached hints, explicit acquisition and observation-origin distinctions
  - resource: /transfer/sync/src/kernel.rs
    title: Clone/copy fallback, publication, metadata writes, private staging and cleanup
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Proposed FIEMAP observation, pure assessment and separately deferred dedupe executor
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Userspace span limits and complementary syscall/kernel accounting
  - resource: /Cargo.toml
    title: Current workspace membership and domain-grouped package layout
  - resource: /tree/inspect/src/lib.rs
    title: Public ownership and reexports of inspection and comparison interfaces
  - resource: /tree/inspect/Cargo.toml
    title: Inspection dependency and feature graph
  - resource: /tree/compare/Cargo.toml
    title: Parallel diagnostic feature precedent in traversal
  - resource: /transfer/sync/Cargo.toml
    title: Effect dependency and feature graph
  - resource: /perf/operation/Cargo.toml
    title: Operation artifact features and shared runner dependency
  - resource: /tree/api/Cargo.toml
    title: Facade forwarding of optional library features
  - resource: /transfer/sync/src/apply.rs
    title: Effect-call construction, route admission and whole-batch input validation
  - resource: /tree/observe/src/lib.rs
    title: No-follow metadata and literal-link physical APIs
  - resource: /tree/observe/src/listing.rs
    title: Enumeration boundaries, deferred metadata and Windows cached metadata exception
  - resource: /tree/inspect/src/epoch.rs
    title: Cached route admission and actual uncached metadata calls
  - resource: /tree/inspect/src/source.rs
    title: Cross-call source reuse, work counters and acquisition-once behavior
  - resource: /transfer/sync/src/opaque.rs
    title: Recursive effect context, parallel mapping and private progress discard
  - resource: /tree/inspect/src/shared.rs
    title: Target inspection and comparator dispatch sections, physical acquisition construction and parallel mapping
  - resource: /tree/inspect/src/declared.rs
    title: Declared-selection comparator dispatch and acquired-fact masking sections
  - resource: /perf/runner/src/artifacts.rs
    title: Artifact hash preservation and control provenance
  - resource: /transfer/sync/src/lib.rs
    title: Applier binding and serial/parallel mirror execution sections
  - resource: /tree/inspect/src/roots.rs
    title: Mandatory root binding and contextual inspection sections
verification:
  method: Independent source reading and design reasoning; explicit Markdown/OKF checking before commit
  scope: Design only; no production edits, runtime counter prototype, overhead measurements or new performance evidence
---

# Recommendation and interpretation

Add **optional per-run phase diagnostics**, not another comparison policy and not
a field changing `Report`'s completed-effect meaning. A run owns a recorder; its
inspection, comparator and effect calls explicitly borrow or clone that context.
Each reached primitive records an attempt count, outcome and monotonic elapsed
nanoseconds. Merge only after all work has joined. Emit the result beside the
existing operation report in a new diagnostic observation schema.

The initial useful slice includes **predicate evaluation, physical fact acquisition
and mirror effect primitives**. Timing only the size/mtime expressions would miss
the much larger metadata/readlink costs and make a misleading attribution chart.
No FIEMAP or dedupe operation is authorized by reserving its counter names.

These are **summed userspace service-span durations**: elapsed time at a named
library boundary, including waiting/descheduling inside that boundary. They are
not CPU time, kernel-only time, syscall counts, exclusive wall-time partitions or
proof that a predicate is a good heuristic. Parallel sums can exceed `api_ns`.
Do not multiply an accumulated duration by its count: it is already the sum.
The [kernel-accounting reference](kernel-accounting0.glm53max.md#userspace-instrumentation-is-not-kernel-accounting)
explains the complementary evidence needed for kernel attribution.

## Semantic constraints

1. Never request facts, open files, evaluate omitted predicates or retry operations
   to improve diagnostic completeness. Source-cache hits stay hits. Instrumentation
   must not change `SemanticId`, selection equality or serialized preparation.
2. Preserve the precise predicate order in
   [`compare_leaves`](../../tree/inspect/src/comparison.rs): selected size, then
   selected mtime, then selected mode; stop at the first false/error. In particular,
   size rejection must still avoid *both* `modified()` extractions. Mtime source
   extraction still precedes target extraction, and source error skips target.
3. Counts describe executed attempts, including speculative/discarded work, not
   committed DFS entries. No per-path event log, path cloning or deduplication of
   attempts is needed. Clean full exhaustion is the easy exact-count test;
   cancellation/pruning is not a census of the whole fixture.
4. Preserve the raw `Result` and its cause. Diagnostic error means a failed
   primitive attempt; a handled clone failure followed by copy can still yield a
   successful mirror. A counter failure/overflow marks diagnostics invalid rather
   than altering filesystem decisions; the harness rejects that observation.

# Recorder, ownership and threading

## Proposed small shared leaf package

Use `measure/phases/` (proposed package `diff-dirs-measure-phases`) for the common
recorder and versioned class table. Both observation and transfer need the types;
neither should depend upwards on the other's domain. This package depends on
neither domain and needs no serde, tracing subscriber or filesystem support.
The operation instrument converts its plain snapshot into JSON. Keep the package
an optional dependency behind the forwarding features below. This is a proposed
location, not a mandate to reorganize existing crates.

Illustrative interfaces, not implemented signatures:

```rust,ignore
struct RunRecorder { /* Arc<Collector>, fixed configuration */ }
struct PhaseContext { /* cheap shared handle plus shard-selection hint */ }
struct PhaseSnapshot { /* immutable merged arrays, validity, coverage */ }

impl PhaseContext {
    fn predicate<E>(&self, class: Class, f: impl FnOnce() -> Result<bool, E>) -> Result<bool, E>;
    fn operation<T, E>(&self, class: Class, f: impl FnOnce() -> Result<T, E>) -> Result<T, E>;
}
```

Every class has a declared outcome domain. Predicates use `true`, `false`, `error`,
`aborted`; ordinary operations use `ok`, `error`, `aborted`. A custom comparator uses
`equal`, `different`, `unsupported`, `unresolved`, `not_assessed`, `error`, `aborted`.
The last comparison outcome remains subject to today's inspector rejection; it
does not become legal because diagnostics can describe it. Record class `count`,
`duration_ns`, its outcome counts, and optional histogram. `count` includes every
attempt. Zero attempts implies zero duration, not conversely.

Resolve the shard and create a guard before the start clock; stop the clock
immediately after the expression returns, then update counters. Error wrapping
outside that expression remains outside its duration. `?` belongs inside the
closure, so early errors record normally. A guard dropped by unwinding records
`aborted` and invalidates the diagnostic run; its destructor must not panic. Do
not hold recorder locks or mutable shard borrows across filesystem calls or user
callbacks. No timing of the timing helpers themselves on every event.

## Explicit context, not ambient thread-local activation

Pass `PhaseContext` through an internal diagnostic call context. Feature-only
diagnosed entrypoints must establish it **before root binding**, so the existing
API timer's constructors/root observations are not silently omitted. Proposed
`mirror_diagnosed` / `mirror_in_pool_diagnosed` take the recorder and enter the same
binding/run implementations as ordinary mirror, not a diagnostic-only walk.
Existing unchecked and checked operation modes use the same attachment path.

The context must reach:

- root binding, `SourceSession` creation and the walk's own `InspectionEpoch`;
- `inspect_group_with_work`, declared inspection and every `Physical` acquisition
  wrapper, including nested `indexed_map` work;
- built-in comparator evaluation;
- the separate effect epoch and `EffectCall`, recursive/parallel opaque work,
  `DirectoryScope` cleanup and physical kernel calls.

The mirror owns more than one epoch today; attaching only to `SourceSession` or
only to `EffectCall` would leave holes. Pass context explicitly at construction;
use it at call sites, not retained `SuccessfulCell` state. Reusing a source across
runs must not cause later cache misses to charge an earlier run's recorder.
Do not store recorders in `DirectorySelection`, `SemanticId`, `PreparedDirectory`
or saved work. A feature-only diagnostic constructor/options path may retain a
handle in a live walker; it must have a fresh run's ownership and must not outlive
that collector's intended operation boundary.

Reject a global or thread-local **active-recorder** scope: `pool.install` does not
inherit caller TLS, Rayon steals work, two callers can use a pool concurrently,
and nested operations require explicit attribution. TLS used solely as a future
thread-to-shard lookup optimization is different, but unnecessary initially.

## Sharded relaxed atomics, not unsynchronized worker cells

Recommended first implementation: fixed, padded shard arrays of `AtomicU64`,
using relaxed increments. For a known caller pool allocate `P + 1` shards before
timing: worker hint `i` selects `1 + i % P`, non-worker work uses shard 0. Without
a pool use one shard. Pass the hint at task entry; do not make the common recorder
depend on Rayon. Nested pools/index collisions may share a shard safely. The hint
is a contention optimization, never a worker identity claim. Record configured
and used shard counts, not purported OS-thread attribution.

One global atomic array is correct but contends exactly when measuring cheap
parallel comparisons. Plain per-worker `Cell`/`UnsafeCell` is not justified by
Rayon's numeric worker index: indices are pool-local, reentrancy exists, and
external callers can share a recorder. Task-local ordinary arrays plus returned
reductions are plausible later, but would intrude on many result/control paths.
Padded atomic shards are a small, safe first compromise. Histograms allocate only
when requested; all storage is bounded by class count, shard count and bucket
count, never by entries or paths. Apply a checked configuration memory bound.

Use two clock reads per completed event. Convert elapsed nanoseconds to `u64`
with checking. Detect atomic wrap from the old `fetch_add` value and latch an
overflow flag; merge with checked wide arithmetic and reject any wire value that
does not fit `u64`. An invalid snapshot is never silently reported as smaller
work. A relaxed multi-field snapshot is valid only after join/operation completion;
the joining control flow supplies synchronization. No concurrent reset, live
snapshot or reuse by another operation during finalization. Prefer one fresh
collector per destination, then checked merge outside `api_ns`.

# Class vocabulary and recording sites

Use stable dotted string names on the wire, not Rust enum ordinals. Version the
class table independently from operation JSON. The first implementation need not
claim exhaustive attribution: `api_ns` also contains sorting, scheduling,
allocation, path handling, selection, descriptor destruction and unclassified
validation. Emit a coverage profile; do not label their difference “exclusive
overhead” or force the class sums to equal wall time.

## Comparison and observation

| Class | Unit and exact recording boundary |
| --- | --- |
| `compare.size` | One enabled, reached pairwise `s.len() == t.len()` expression in `compare_leaves`; false is the stat fast-path rejection. No stat syscall is performed here. |
| `compare.mtime` | One enabled, reached pair expression, including the existing fallible source then target `modified()` extraction and comparison. Not one event per side and not metadata acquisition. |
| `compare.mode` | One enabled, reached `same_mode(s, t)`; retains Unix `0o7777` versus portable readonly semantics. |
| `compare.literal_link` | One comparison of already-known native literal link targets. No `readlink` inside this span. |
| `compare.custom` | One invocation of a comparator without finer native reporting, outcome-preserving. Built-ins do not also report this enclosing class. |
| `observe.list` | One actual `Acquire::list`/backend enumeration call, including collecting that listing, before inspector sorting. Source listing cache reuse does not count again. It is not one event per getdents or directory entry. |
| `observe.metadata` | One actual metadata-acquisition API invocation: listed entry, path lookup, root bind, uncached epoch-route acquisition, publication destination recheck or descriptor postcheck. Cached cells/route hits and `Metadata` accessors do not count. |
| `observe.readlink` | One actual `Acquire::link` / physical read-link invocation; cached target text contributes no new event. |
| `observe.open_source` | One explicit source-file open in effect preparation; never an added open solely for instrumentation. |

Do not time the whole `Comparator::compare` **and** its built-in subchecks as
additive classes. Proposed additive feature-only trait method
`compare_with_phases(input, phases)` defaults to one `compare.custom` call around
the existing `compare`. Built-ins override it using the same `compare_leaves`
implementation with conditional timing of each reached expression. The ordinary
method still works without a recorder. The `Comparator for &M` implementation
must forward the new method or borrowed comparators lose their detailed events.
Dispatch it from **both** `shared.rs` and `declared.rs`. It changes neither
`ComparisonInput` nor the comparator's semantic identity. A custom comparator's
internal phases remain opaque unless it explicitly adopts the new method.

The `Physical` decorator records actual acquisition calls **after cache decisions**.
Route/constructor/kernel-revalidation calls bypassing it need the same metadata
boundary helper. Never instrument both wrapper and lower observation function
for the same invocation. Ordinary `observe::*` APIs remain usable without context;
feature-only contextual forms or private wrappers carry it where needed.

`observe.metadata` means a library acquisition, **not guaranteed kernel stat**:
Windows `Entry::metadata` returns enumeration-cached metadata. Report platform
and observation backend in coverage. On Windows those requests remain visible but
must not be presented as syscall counts. Likewise backend internal enumeration
work stays inside `observe.list`; do not also time its internal metadata as a
nested additive event. Actual syscall counts belong in a separate audit.

Keep diagnostic **count-only denominators**, without clocks, at the inspector's
existing dispatch decisions: `regular_dispatches`, `symlink_dispatches`,
`other_dispatches`, `structural_conclusions`, and `omitted_comparisons`. A dispatch
means the engine actually invokes the comparator on that shape, not all names in
the union. Count per lane and per attempted inspection, including repeat or
speculative work. These are operational eligibility bounds, not unique-path
counts or permission to assess omitted entries. Structural conclusions remain
outside leaf predicate durations in the initial profile.

Check/policy callbacks are not equality predicates. Leave their durations outside
the initial profile, stating that explicitly. A later `policy.check` class must
honor `Check::ENABLED`; disabled `NoCheck` must not be invoked for accounting.

## Effect primitives

Record below selection and above each actual effect primitive in `kernel.rs`.
No broad `prepare_file`, `publish`, or recursive-cleanup timer enclosing these
rows is an additional additive class. Permission inspection and route admission
are observations, not effects.

| Class | Boundary |
| --- | --- |
| `effect.open_output` | Create/open of the private output descriptor; the create-new call can mutate even before clone/copy. |
| `effect.clone` | The Linux `rustix::fs::ioctl_ficlone` call only; record failed attempts too. |
| `effect.copy` | Each `io::copy` call, including fallback after a failed clone. |
| `effect.truncate` | Existing fallback `output.set_len(0)`. |
| `effect.publish` | Existing `fs::rename` only, after `BoundDestination::check`, before epoch invalidation. |
| `effect.symlink` | Existing platform symlink creation primitive; no readlink added. |
| `effect.remove_leaf` | Existing platform leaf removal, including private cleanup leaves. |
| `effect.create_directory` | Explicit user-tree `fs::create_dir`. |
| `effect.remove_directory` | Explicit `fs::remove_dir`, user-tree or private cleanup. |
| `effect.stage_arena` | `tempfile` builder's `tempdir_in` boundary; a composite private arena acquisition, not an exact mkdir syscall count. |
| `effect.set_mtime` | Existing `File::set_modified`, not extraction of its source value. |
| `effect.set_permissions` | Every explicit permissions write: file preservation, directory relax/finalize, retained-executable repair and private cleanup. |
| `effect.clone_or_copy_backend` | Portable opaque `reflink_copy` calls where internal clone/fallback timing cannot honestly be separated. Not emitted additionally as `effect.clone`/`effect.copy`. |

For the initial Linux operation instrument, the opaque portable row is inactive.
Cross-platform implementations must expose that limitation rather than calling
the whole fallback library boundary a measured clone ioctl. The initial profile
also excludes descriptor close/destructor time, which stays in API wall time.

Physical attempts and `Report.completed` intentionally differ: private clone work
can later be discarded; permission relaxation and staging are not leaf installs;
a cloned file can fail publication. Never zero or roll back these durations when
`discard_private` clears progress. Durations of unsuccessful attempts remain
visible even when completed user-tree effects are zero. Existing operation counts
retain their current meaning without new duration fields or fabricated progress.

## Reserved future classes, not implementations

Reserve `observe.fiemap`, `compare.extent_map`, `compare.inode_privacy`, and
`effect.dedupe` in class-table v1. Mark them `reserved`, not supported zero-work.
When implemented, a FIEMAP event should mean **one ioctl page request**, including
its chosen SYNC behavior; a normalized extent-map predicate is a separate pure
pair assessment. Shared donor acquisition counts once, per-receiver comparisons
count independently. Do not rename read-only FIEMAP observation as an effect just
because SYNC may trigger writeback; state that observation's behavior explicitly.

`effect.dedupe` means one actual FIDEDUPERANGE invocation, potentially containing
many receiver ranges, not one event per range. Future counters must separately
describe requested ranges, completed statuses and bytes; syscall success is not
all-destinations success. This reservation neither authorizes dedupe nor puts it
inside `Comparator`. The [sharing proposal](../comparison/reflink0.gpt6a.md#review-forks-and-related-work)
preserves that effect boundary.

# Optional logarithmic histograms

Feature `phase-histograms` implies `phase-diagnostics`; histogram updates are
absent from the ordinary counter build. No per-event allocation, floating point,
quantile sketch or event retention. Each measured duration contributes once:

- bucket 0: exactly 0 ns;
- bucket `k + 1`, for `k = 0..63`: integer durations in
  `[2^k, 2^(k+1))` ns (last upper edge is the mathematical `2^64`);
- therefore 65 buckets, including 1 ns, 2–3 ns, 4–7 ns, and so on.

Emit `histogram_layout: "zero-log2-ns-v1"` and a 65-element count array per active
class when enabled, otherwise `histogram: null`. Durations outside `u64` invalidate
the row, not clamp into the last bucket. Merge arrays elementwise only when table,
layout, timing scope and coverage profile match; merge sums/outcomes with checked
addition. Histogram sum must equal class count, including failed/aborted events.
Quantiles are bucket intervals, not interpolated exact latency. Atomic buckets
increase cost and memory; they must have distinct artifact provenance.

# Build separation, emission and validity

## Features and artifact identity

Forward non-default `phase-diagnostics` through `tree/observe`, `tree/inspect`,
`tree/compare`, `tree/api` and `transfer/sync`; the operation package enables the
needed branches together. Keep it independent of `parallel-diagnostics`: phase
counters must work in serial and must not silently enable scheduler accounting.
Forward `phase-histograms` similarly. Feature-off code must not construct
recorders, read clocks, load optional handles or allocate diagnostic state in
the leaf loops. Feature-on-but-unattached is a diagnostic control, not equivalent
proof of the normal binary's performance. Cargo feature unification makes an
all-features workspace build unsuitable as the timing artifact.

Proposed commands after implementation:

```sh
cargo build --release -p diff-dirs-perf-operation --target-dir target/operation-timing
cargo build --release -p diff-dirs-perf-operation --features phase-diagnostics --target-dir target/operation-phases
cargo build --release -p diff-dirs-perf-operation --features phase-histograms --target-dir target/operation-phase-histograms
```

Preserve each binary hash, compiler, library revisions, locks, exact features,
class-table version, recorder configuration and coverage profile in control
provenance. Do not overwrite a timing control with an instrumented artifact.
Run diagnostic comparisons as separately labeled campaigns, preserving the
[existing discipline](../../perf/README.md#joined-frontier-versus-retained-controls).
Diagnostic `api_ns` can be paired descriptively against other diagnostic controls,
but never promoted into an uninstrumented timing table.

## Observation schema 2

Keep today's fields and bump the operation observation to `schema: 2`. Include
`measurement: "timing" | "phase-diagnostic"`; ordinary schema-two timing rows have
`phase_counters: null`. Diagnostic rows use this shape (illustrative, not a full
valid sample):

```json
{
  "schema": 2,
  "measurement": "phase-diagnostic",
  "api_ns": 123456,
  "phase_counters": {
    "schema": 1,
    "class_table": "diff-dirs.phases-v1",
    "coverage": "mirror-primitives-v1",
    "duration_scope": "summed-elapsed-library-primitive-ns",
    "histogram_layout": null,
    "destinations": [
      {
        "index": 0,
        "valid": true,
        "denominators": {"regular_dispatches": 10, "symlink_dispatches": 0},
        "classes": {
          "compare.size": {
            "count": 10,
            "duration_ns": 421,
            "outcomes": {"true": 9, "false": 1, "error": 0, "aborted": 0},
            "histogram": null
          }
        }
      }
    ],
    "total": {},
    "validity": {},
    "overhead": {}
  }
}
```

For real rows emit all supported classes, including explicit zero counters, plus
an `inactive_classes` list distinguishing `reserved` and `platform-opaque` cases.
Include all denominators, comparator identity/check configuration, platform,
backend, shard configuration and validity fields. Each destination corresponds
to the existing `completed[index]`; `total` is their checked sum, never a second
independent measurement. `api_ns` still spans all destinations and existing mirror
construction/work. Collector allocation/calibration precedes the timer; snapshot,
merge, validation, serialization and fixture verification follow it. Their
durations are separate self-report fields. Clock/counter work *during* execution
remains in diagnostic `api_ns`; do not subtract it.

The [runner](../../perf/runner/src/execution.rs) currently hard-requires schema 1.
Make a focused validator change accepting legacy schema 1 under its old contract,
and schema 2 under the new identity/measurement/counter contract. Preserve the row
unchanged at `Sample.details.observation`. Check its measurement kind against
artifact provenance so a mislabeled diagnostic cannot enter a timing campaign.
Phase-enabled campaigns require schema-two diagnostic rows; a legacy row is not
a counter table of zeros. Retain invalid observation details before returning a
sample error so evidence is not lost.

No `Sample` field or generic pairing/spread change is required: the runner already
retains arbitrary details and pairs API duration. Later phase analyses can join
raw rows by block/label and class. Do not automatically compute percentages when
the baseline class has zero attempts/duration, pool mismatched coverage, or claim
that class-duration differences explain a causal wall-time difference.

## Validity gates

Compute diagnostic validity beside the existing `zero_operations` check and
validate it again at the operation-row parser boundary. Do not trust a child's
`valid: true` without checking the cheap arithmetic/identity invariants.

| Gate | Required condition |
| --- | --- |
| Run completeness | Successful operation, joined workers, no active guards, no aborted events, overflow or clock-conversion anomaly; counters cover the named scope. |
| Class arithmetic | Count equals sum of declared outcomes; zero count means zero duration; optional histogram totals equal count. Nonzero count with zero ns is legal at clock resolution. |
| Denominators | Built-in size/mtime/mode attempts each do not exceed `regular_dispatches`; literal-link attempts do not exceed `symlink_dispatches`. Custom-only comparisons do not pretend to have builtin coverage. |
| Disabled checks | A disabled size/mtime/mode class is zero; a comparison omitted by policy contributes no predicate events. |
| Short circuit | If size is enabled, mtime and mode attempts cannot exceed size's true outcomes. If mtime is enabled, mode attempts cannot exceed mtime's true outcomes. These apply to built-in stat-family runs, not opaque custom comparators. |
| Clean effects | For a successful `Scenario::Clean`, require existing `zero_operations == true` **and** every supported `effect.*` class count/duration/histogram to be zero, including arena, permission and output-create work. Emit `zero_effect_phases: true` only after this check. |
| Per-destination merge | Destination count/order matches the case; total classes, outcomes, histograms and denominators equal checked per-destination sums. |
| Identity | Schema, coverage, table version, features, comparator identity, histogram layout, scenario, mode, threads and destinations match the requested artifact/case. |

Do **not** require `sum(duration_ns) <= api_ns` in parallel runs. Do not bound total
comparison attempts by a static fixture census: repeated inspections, lanes and
speculation can validly exceed it. The operational dispatch denominators give
valid bounds. For narrowly controlled complete one-pass serial tests, stronger
exact fixture-count assertions are valuable.

Do **not** generalize clean's gate to `zero_operations ⇒ zero effect attempts` on
failures or arbitrary scenarios: private/discarded preparation is a counterexample.
Nor require clones to equal `files_reflinked`, or permission writes to equal
`directory_permissions_set`. Per-class primitive errors can be handled fallbacks;
they do not alone invalidate a successful sample. Failed operation diagnostics
may be retained with `complete: false`, but are not paired as successful samples.

# Instrumentation-overhead self-report

There is no reliable per-event subtraction turning these into uninstrumented
nanoseconds, especially for the tiny stat expressions. Report their cost openly:

- `events_recorded`, `clock_reads`, configured/used shards and allocated recorder
  bytes; count-only denominator updates are named separately;
- empty clock-pair duration distribution (min/median/p95 and zero fraction), using
  the same monotonic clock, outside operation timing;
- calibration loop sizes and raw elapsed times for a black-box bare empty closure,
  counter-only updates, and fully timed empty events, with the actual histogram
  mode; report signed per-event full-minus-bare estimates rather than silently
  clamping negative noisy estimates;
- serial and caller-pool calibration results labeled separately, with their
  worker count/configuration and workload-free nature;
- `calibration_ns`, `snapshot_merge_ns`, `counter_validation_ns` and JSON emission
  exclusion from `api_ns` explicitly documented.

An `estimated_recording_cost_ns` may multiply actual event count by the calibrated
positive per-event delta, but must be nullable when calibration is unusable and
labeled **heuristic, not measured operation overhead**. It does not model
optimization barriers, cache-line contention, scheduling changes, cache warmth or
the denominator updates precisely. Never subtract it from class durations or
`api_ns`. A cheap predicate near the empty clock-pair floor is resolution-limited;
show count and that caveat rather than claiming exact nanosecond work. Compare
normal, enabled-unattached, counters-only calibration and full-diagnostic controls
on the same tiny fixture if an implementing wave investigates perturbation;
retain all raw values. This is validation of the instrument, not speed evidence.

# Implementation-ready seam list and verification

1. **Shared recorder:** fixed table/outcome domains, guarded timing, checked merge,
   padded shards, optional histograms, fake-clock tests and bounded allocation.
   No domain dependencies, serde requirement or active-recorder TLS.
2. **Context propagation:** diagnosed mirror constructors plus internal call
   contexts; root binding, source session call sites, both inspection/effect
   epochs, physical wrapper, nested Rayon closures and cleanup. Ordinary paths
   remain the same algorithm with recording compiled out.
3. **Comparator seam:** additive default method and forwarding impl; one shared
   built-in implementation preserving original boolean and error ordering; both
   physical-union and declared dispatch sites plus count-only denominators.
4. **Observation/effect coverage:** acquisition-after-cache recording, uncached
   route/constructor/revalidation metadata and primitive kernel call boundaries.
   Keep fallback attempts, private work and existing progress accounting distinct.
5. **Harness:** feature forwards, schema-two emission, per-destination snapshots,
   class gates, calibration and provenance; focused runner schema validator,
   existing details/pairing unchanged. Update perf guidance only in the authorized
   implementing wave, not as part of this independent design deliverable.

Verification gates for that wave:

- **Deterministic recorder tests:** fake times at 0/1/2/3/4 ns and every power-of-two
  boundary through `u64::MAX`; outcome accounting on success/error/unwind; invalid
  conversion/atomic wrap/merge overflow; histogram mismatch refusal; exact merge
  independent of shard update order. No wall-clock threshold in correctness tests.
- **Predicate sequence tests:** size false with a source/target timestamp-access
  hook that would fail if reached; source timestamp error skips target and mode;
  timestamp false skips mode; size-only, mode-only, mtime+mode and all-checks cases.
  If necessary factor private test-only accessor hooks without changing production
  acquisition or exposing fabricated facts. Compare diagnostics-on/off selected
  results, error kinds/paths/causes and existing legacy projections.
- **Acquisition tests:** unknown kind fallback, literal link, root binding, route
  cache hit/miss, two lanes sharing one donor acquisition, cross-call source reuse
  and unrequested facts. Assert actual acquisition counts, not logical fact reads.
  Verify a later run never updates the previous run's recorder.
- **Effect tests:** one tiny owned first-fill/delta/clean fixture on a filesystem
  supporting required reflink; clone failure/copy fallback with deterministic test
  substitution; clone succeeds then publish fails; private cleanup and permission
  restoration failures. All failed attempts remain measured while `Progress`
  semantics stay unchanged. Test postcheck metadata separately from metadata writes.
- **Parallel attribution:** P1 and small multi-worker pools, concurrent independent
  runs on one pool, nested pool indices colliding, non-worker fallback, cancellation
  and early error with joined outstanding work. Compare counts only where executed
  work is deliberately identical; speculative schedules need not have equal counts.
- **Feature/build matrix:** no features, parallel only, phases serial/parallel,
  histograms and phases plus scheduler diagnostics. Use nextest and clippy under
  each relevant supported combination; inspect feature-off generated code or a
  targeted no-clock test seam to establish zero new clock/collector work. All-
  features passing alone does not establish the default path is untouched.
- **Row/parser tests:** schema-one compatibility, schema-two timing and diagnostic
  success, missing/unattached diagnostics, wrong measurement/provenance, disabled
  check nonzero, clean zero-progress with injected effect event, bad denominator,
  histogram/merge corruption, overflow and retained invalid child rows. Confirm
  `Sample.details` round-trips the entire row and rejected samples are not paired.
- **Bounded smoke campaign:** only after correctness gates, use tiny fresh owned
  fixtures for serial and borrowed-pool clean/delta samples. Verify final contents,
  zero clean effects and recorder calibration presence. Build before sampling;
  no overlapping mutating campaigns or use of instrumented rows as timing evidence.
  A separate syscall audit can check observation/effect coverage, not calibrate
  true timings from strace's duration column.

## Open review forks

- **Shared home:** choose the proposed neutral `measure/phases` package versus a
  lower-level existing-crate module with carefully separated class ownership.
  The dependency boundary matters more than the spelling; do not make observation
  depend on transfer or put effect semantics into comparison policy.
- **Initial public reach:** this design requires diagnosed ordinary mirror and
  physical/declared internal dispatch, but does not require every public cursor,
  listed/seed/clear convenience API to expose attachment in the first release.
  Decide which are in the advertised coverage profile; unsupported entrypoints
  must not silently emit an apparently complete zero table.
- **Histogram default:** recommended off, with explicit separate artifact. Decide
  whether the first implementation lands the histogram alongside sums or retains
  only its specified wire reservation; do not infer latency quantiles from sums.
- **Public API/versioning:** feature-only constructor/method additions and the
  optional leaf package need a deliberate coordinated pre-1.0 version decision.
  Operation wire schema 2 is mandatory for the proposed row shape; it does not
  imply changes to the consumer's filesystem-operation semantics or dedupe support.

These forks do not require guessing timing results. The implementation can be
commissioned around the recorder contract, preserved short circuit and explicit
coverage gates while the parent selects package placement and public reach.
