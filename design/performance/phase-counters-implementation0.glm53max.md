---
type: Implementation
title: Phase-class counters implementation report
description: Landed recorder crate, feature forwards, explicit context propagation, schema-two emission and the verification matrix for per-run phase diagnostics, with coverage limits and resolved forks recorded.
resource: /design/performance/phase-counters-implementation0.glm53max.md
status: implemented
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61aca4caffeAhWOQZHxjKskk3"
    title: Implementation wave landing the recorder crate, propagation, schema-two emission and verification matrix as separate jj commits
  - resource: /design/performance/phase-counters0.sol61h.md
    title: Governing Sol-high design (recorder contract, semantic constraints, class vocabulary, gates)
  - resource: /measure/phases/src/lib.rs
    title: Recorder crate with class table, guarded timing, padded shards, checked merge and histograms
  - resource: /measure/phases/src/recorder_tests.rs
    title: Deterministic fake-clock recorder tests
  - resource: /tree/inspect/src/comparison.rs
    title: compare_with_phases seam and the short-circuit-preserving phased evaluation
  - resource: /tree/inspect/src/acquire.rs
    title: Physical decorator recording acquisitions after cache decisions
  - resource: /tree/inspect/src/epoch.rs
    title: Epoch-carried context with uncached route admission recording
  - resource: /tree/inspect/src/source.rs
    title: Session-carried context and the session-bound physical decorator
  - resource: /tree/inspect/src/shared.rs
    title: Comparator dispatch, denominators and omitted-comparison counting
  - resource: /tree/inspect/src/declared.rs
    title: Declared-selection comparator dispatch and denominators
  - resource: /transfer/sync/src/kernel.rs
    title: Effect primitive recording boundaries and the dual-build Phases probe
  - resource: /transfer/sync/src/lib.rs
    title: RunScope refactor with mirror_diagnosed constructors
  - resource: /perf/operation/src/main.rs
    title: Schema-two emission with per-destination recorders, gates and overhead self-report
  - resource: /perf/runner/src/execution.rs
    title: Dual-contract row validation with retained invalid rows
  - resource: /tree/inspect/src/phase_tests.rs
    title: Predicate-sequence and acquisition-recording tests
  - resource: /transfer/sync/src/phase_tests.rs
    title: Effect, fallback and parallel-attribution tests
  - resource: /perf/operation/tests/phase_rows.rs
    title: Bounded smoke campaign over the diagnosed instrument
verification:
  method: cargo nextest and clippy across the feature/build matrix; separate artifact builds; rekon markdown checker on this document
  scope: Implementation and tests; instrumented rows were never used as timing evidence
---

# Implementation report

All five seams of the [implementation-ready list](phase-counters0.sol61h.md#implementation-ready-seam-list-and-verification)
landed as four jj commits, following the Sol-high design as the governing
spec and the parent's four selection rulings. Status: **implemented**, with
the test-coverage limits named below and no known semantic deviation.

| Stage | Change | Contents |
| --- | --- | --- |
| 1 | `zmskuown` | `measure/phases` recorder crate + deterministic tests |
| 2 | `wvlkvttw` | Feature forwards, explicit-context propagation, comparator seam, effect boundaries, coordinated 0.10.0 bump |
| 3 | `oxrlsyry` | Schema-two emission in `perf/operation`, runner dual-contract validation |
| 4 | `nwkvrmus` | Predicate/acquisition/effect/parallel/instrument-row tests, matrix and artifact builds |

## Recorder crate (selection 1, as designed)

`measure/phases` (package `diff-dirs-measure-phases`) owns the versioned
class table (`diff-dirs.phases-v1`, 22 active classes, 4 reserved,
`effect.clone_or_copy_backend` platform-opaque), declared outcome domains,
guarded timing with abort-on-unwind invalidation, padded relaxed-atomic
shards (`P + 1`, worker hint `i` selects `1 + i % P`, base context uses
shard 0), checked configuration memory bounds, count-only dispatch
denominators, checked merges refusing any wire value outside `u64`, and the
65-bucket `zero-log2-ns-v1` histogram behind the crate's own
`phase-histograms` feature. No domain dependencies, no serde, no rayon, no
ambient recorder: the injectable nanosecond clock makes every test
deterministic. Histograms are allocated only when requested (selection 3),
and the three artifact builds from the design's command list produce
distinct binaries (timing `96432b75…`, phases `98438078…`,
phase-histograms `584c34e4…`).

## Context propagation (selection 2)

The context rides two explicit channels, both feature-gated fields with
feature-gated constructors — never TLS or a global:

- `SourceSession` carries the run context into every inspection site and
  the session-bound `Physical` decorator, which records actual backend
  invocations after every cache decision above it.
- `InspectionEpoch` carries the context into uncached route admissions and,
  through the existing `epoch` parameters, into every kernel effect
  primitive; a small dual-build `Phases` probe (zero-sized when the feature
  is off) threads recording into `prepare_leaf`/`prepare_file`/
  `preserve_file`/`conform_retained_executable`.

`mirror_diagnosed` / `mirror_in_pool_diagnosed` attach the recorder through
a `RunScope` channel before any run-time root observation and enter the
same `run`/`run_in_pool` implementations as ordinary mirror — no
diagnostic-only walk. The comparator seam is the additive
`compare_with_phases` default method with the `&M` forwarding impl, built-in
overrides timing each *reached* expression in the legacy short-circuit
order (size, then mtime with source extraction before target and source
error skipping target, then mode), dispatched from both `shared.rs` and
`declared.rs`, with count-only denominators at both dispatch decisions.
Feature-off code keeps the same algorithm with the recorder absent from the
dependency graph entirely (`cargo tree` shows `measure-phases` only under
the features).

Initial public reach is exactly the selection: diagnosed mirror
constructors plus internal dispatch coverage; cursor/listed/seed/clear
entrypoints construct plain scopes through the same path and are named as
uncovered by the emitted coverage profile (`mirror-primitives-v1`), so
unsupported entrypoints cannot masquerade as a complete zero table.

## Emission and harness

`perf/operation` emits schema 2 with `measurement`: timing builds emit
`phase_counters: null` under the previous identity contract; diagnosed
builds allocate and calibrate one fresh recorder per destination before the
API timer, snapshot/merge/validate after it, and self-report
`calibration_ns`, `snapshot_merge_ns`, `counter_validation_ns`, the
excluded-phase list, shard configuration, clock-pair distribution, serial
and caller-pool calibration with signed per-event estimates, and a nullable
heuristic `estimated_recording_cost_ns` that is never subtracted. Rows carry
all supported classes with explicit zero counters, an `inactive_classes`
list separating `reserved` from `platform-opaque`, denominators and
validity. Emission is gated on recorder validity, class arithmetic,
dispatch-denominator bounds, short-circuit bounds, clean zero-effect phases
and checked per-destination merges. The runner accepts schema 1 under its
legacy contract and schema 2 under the new one, re-checks counter
arithmetic without trusting the child's validity bit, checks measurement
kind against artifact provenance (phase-enabled campaigns require
diagnostic rows; diagnostic rows cannot enter timing campaigns), and
retains the raw row in `Sample.details` before any sample error.

## Verification (exactly what ran)

All green, run with cargo nextest 0.9.122 / cargo 1.101.0-nightly:

- **Recorder crate:** 14 tests default, 16 with `phase-histograms` — fake
  times 0/1/2/3/4 ns, every power-of-two bucket boundary through `u64::MAX`
  (`bucket_of` edges included), outcome accounting on success/error/unwind,
  backwards-clock anomaly, duration and count overflow latching, domain
  mismatch flagging, merge-order independence, incompatible/overflow merge
  refusal, histogram-sum == count including failed events, configuration
  bounds, concurrent independent recorders on shared shards, non-worker
  shard 0 fallback with `1 + hint % P` selection.
- **Predicate sequence (15 tests, `tree/inspect` phase features):** size
  false skips both `modified()` extractions and mode; mtime false skips
  mode; check selection (size-only, mode-only, mtime+mode via
  `StatComparator`) gates enabled classes; symlink pairs record
  literal-link events (true and false) with readlink acquisitions;
  diagnostics on/off selection and comparison equivalence; structural
  conclusions versus dispatch lanes; omitted comparisons counted without
  predicate events; root binding attributed through `new_diagnosed`.
- **Acquisition (in the same file):** cached source listing reuse never
  re-records (target re-enumeration accounted); epoch route hits are not
  recounted while a fresh epoch re-stats the whole ancestry; two lanes
  share one donor acquisition (list count 3, dispatches 2); unrequested
  facts record nothing.
- **Effects (10 tests, `transfer/sync` phase features):** first-fill /
  delta / clean event tables (clone or fallback depending on host reflink
  capability, publish/create/remove/mtime/permissions counts, clean
  all-effect-zero); Progress and policy parity with and without recording;
  clone failure → truncate+copy fallback on `/dev/shm` tmpfs with error
  outcome retained; clone success then publish failure keeps both attempts;
  private cleanup failures measured; postcheck metadata separate from
  writes; a later run never updates the previous recorder; early policy
  refusal records only executed work with valid arithmetic.
- **Parallel attribution:** recorder-level thread tests in the crate; pool
  mirror and two concurrent one-pool runs compared against serial reference
  counts for identical fixtures (`parallel` + phases), including the ≥64
  entry `indexed_map` path.
- **Row/parser (runner, 20 tests):** schema-one legacy acceptance, schema-
  two timing contract, phase-campaign requirements, mislabeling both
  directions, corrupted arithmetic (count/outcomes, zero-count duration,
  histogram sum, total merge, validity flag, table version, denominators,
  destination order) and identity fields; a fake-instrument campaign run
  retains the invalid row in `details.observation` and produces no pairs.
- **Instrument gates and smoke:** the operation's own emission-gate unit
  tests (clean rejects injected effect work; empty valid snapshot passes)
  and the bounded smoke campaign running the actual diagnosed binary over
  serial and pool clean/sparse cases verifying row shape, clean
  zero-effect phases, checked totals, and calibration presence.
- **Feature/build matrix:** workspace default (331), parallel-only libs
  (145), phases serial (inspect 69 / sync 136), phases+parallel (143),
  phases+histograms+parallel-diagnostics (191) — all passing; clippy clean
  for every combination and for the leaf crate with all features; the three
  separate artifact builds succeed with distinct hashes.

**Skipped, with reasons:** the clone-fallback effect test self-skips (with
a printed notice) on hosts whose `/dev/shm` is absent or reflink-capable;
the mtime *source error skips target* ordering is preserved by construction
(the phased expression is token-identical to the unphased one) but has no
behavioral test because `std::fs::Metadata` cannot fabricate `modified()`
errors and the design permits a test-only accessor hook only "if
necessary"; loop-rig privileged mount bodies remain skipped on this host as
before; the smoke campaign covers clean/sparse × serial/pool — Init/Subtree
row identities are exercised by the existing scenario suite and their
effect tables by the library-level first-fill/delta tests; no timing
evidence was produced or paired from instrumented rows.

## Forks resolved beyond the design and selections

1. **Per-worker shard hints cover the comparator path; acquisition and
   effect events record on the base context's shard.** The generic
   `&impl Acquire` plumbing and the epoch-carried kernel channel cannot
   carry per-closure hints without duplicating every internal signature
   behind `cfg` (function parameters cannot be feature-gated). The design's
   stated contention concern is cheap parallel comparisons, which the
   hinted `compare_with_phases` dispatch addresses; the design explicitly
   allows nested pools and collisions to share shards, and attribution is
   unaffected.
2. **`tree/observe` declares `phase-diagnostics`/`phase-histograms` as
   inert forwards.** The layer records nothing itself (the `Physical`
   decorator in `tree/inspect` is the recording boundary after cache
   decisions), but the declarations keep the feature spelling uniform
   across the workspace as the design's forward chain describes.
3. **Applier-construction-time binding is unattributed.** `EffectBinding`'s
   `paths::root` observations happen before any recorder can exist for a
   diagnosed run (the recorder is attached at `mirror_diagnosed` on an
   already-constructed `Applier`). Run-time root observations — `whole_root`'s
   target stat and the walk's `PairedRoots::new_diagnosed` binding — are
   attributed. The coverage profile names the construction-time binding as
   outside the table.
4. **Private-cleanup enumeration is unclassified.** `remove_private`'s
   `read_dir`/`symlink_metadata` are not in the class table's enumerated
   `observe.metadata` sites, so its removal and permission primitives are
   recorded while its enumeration is not — stated here rather than silently
   stretched.
5. **Versioning (selection 4): coordinated pre-1.0 minor bump.** The repo
   pins exact internal versions (`=0.9.0`) and is pre-1.0 with additive
   public surface (new crate, forwarding features, trait method,
   constructors, schema 2 wire), so all participating library crates —
   `tree/observe`, `tree/inspect`, `tree/compare`, `tree/api`,
   `transfer/sync`, `app/cli` — moved to `0.10.0` together with
   `diff-dirs-measure-phases` starting at `0.10.0`; `perf/*` remain
   `0.0.0` and `support/filesystem` remains `0.1.0` (no interface change).
6. **Runner test serialization.** The host lock is non-blocking by design,
   so the campaign-running unit tests gained a shared bounded retry helper
   (test-only) matching both spellings of the lock-busy error; production
   `host_lock` behavior is unchanged.

## Relation to prior work

The [parent proposal](phase-counters-parent0.glm53max.md) seeded the class
vocabulary and emission shape; where the two documents differed (shard
strategy, class names, wrap granularity, coverage of observation/effect
primitives) the Sol design governed, as commissioned. The
[kernel-accounting map](kernel-accounting0.glm53max.md#userspace-instrumentation-is-not-kernel-accounting)
remains the complementary evidence layer for kernel attribution; these
userspace spans never claim it. No FIEMAP or dedupe work is authorized or
implemented by the reserved names.
