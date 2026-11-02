---
type: Synthesis
title: Pool-occupancy wave comparison and integrated recommendation
description: Common findings, tensions and distinctive contributions across the three independent occupancy designs, with a selected first-slice shape and the forks left to the human.
resource: /design/performance/pool-occupancy0-syn0.glm53max.md
status: proposed-synthesis
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61db1e41ffe6iC2LUKA5tNSqr"
    title: Parent compares the three occupancy waves and selects the integrated first slice
  - resource: /design/performance/pool-occupancy0.gpt61tm.md
    title: Terra-medium wave — boundaries, two windows, histogram contract, campaign-kind fork
  - resource: /design/performance/pool-occupancy0.gpt6am.md
    title: Astra-medium wave — R/S/E/A/I/C/X vocabulary, nesting union, temporal bands, JSON schema
  - resource: /design/performance/pool-occupancy0.glm53max.md
    title: GLM-max wave — registry ground truth, exact occupancy integral, steal split, 1-2-5 schema
  - resource: /design/performance/phase-counters0.sol61h.md
    title: Sibling counters design whose zero-log2-ns-v1 histogram layout this synthesis aligns with
  - resource: /perf/README.md
    title: Instrumented-build separation and existing diagnose semantics
verification:
  method: Comparison of the three committed wave documents; no code, measurements or kernel verification
  scope: Synthesis and parent selection only; implementation remains uncommissioned
---

# Agreement (all three waves, independently)

1. **Rayon 1.12.0 / rayon-core 1.13.0 has no per-job hook** — verified by all
   three waves directly in the pinned registry sources. Per-job data must wrap
   **our** dispatch closures; luckily every frontier job already funnels through
   one `dispatch`/`reserve`/`start`/`complete` seam. `spawn_handler` is rejected
   by all three; `current_thread_has_pending_tasks` is a racy boolean, not a
   queue depth.
2. **The occupancy integral is exact, not sampled.** Every mutation of
   `active`/`outstanding` happens under the frontier mutex, so integrating
   elapsed time into duration-weighted bins at each transition yields exact
   distributions of occupancy — the generalization of the existing
   `active_job_nanoseconds`, whose first moment must reproduce that counter
   (GLM's built-in consistency check).
3. **Time-weighted histograms are the primary plot**: `active → ns`,
   `outstanding − active → ns` (reserved-not-started: frontier backlog, never
   "Rayon queue depth"), plus job wait/run latency histograms.
4. **`t_submit` must be captured before `scope.spawn`** — a thief can enter the
   closure before `spawn` returns (Terra and Astra both). Submission-to-entry is
   a scheduling proxy, never exact queue residence.
5. **Per-worker views with nesting discipline**: union overlapping intervals via
   refcounts, include zero-job workers, charge across depth 0↔1 transitions;
   plain summed spans double-count nested jobs.
6. **Merge only identically versioned schemas/units/configurations**; quantiles
   are bucket ranges, never averaged; `start_handler` gives a cheap index→TID
   adjunct for the [kernel accounting](kernel-accounting0.glm53max.md) layer.
7. **Sampler thread demoted** to optional, off-by-default cross-check — it cannot
   see Rayon internals, perturbs small-P runs, and aliases short jobs.
8. **Diagnostics never enter the timing matrix.** All three flag that the
   runner's `pairs()` timing spreads must explicitly exclude instrumented runs;
   today's `diagnose` emits CSV + debug text, so a versioned JSON output mode is
   a prerequisite.
9. **Honesty limits (shared §)**: occupancy is not CPU utilization, not syscall
   overlap, not scheduler internals; active ≠ progress (D-state IO); worker
   fraction is an attribution envelope.

# Tensions and resolution

| Tension | Positions | Parent selection |
| --- | --- | --- |
| Bucket schema | GLM: 1-2-5 decades (24 buckets, dashboard-familiar); Terra/Astra: zero + `[2^k, 2^(k+1))` | **Zero-log2-ns-v1 (pow2)** — identical to the phase-counter layout, so both instruments share one layout registry, merge rules and tooling; add a named 1-2-5 layout later if dashboards demand it, never mix |
| Feature gate | GLM/Astra: extend `parallel-diagnostics`; Terra: alongside | **Extend `parallel-diagnostics`** — one instrumented build, existing seam threading |
| Boundary vocabulary | Terra: reserve/submit/entry/start/complete/drain; Astra: R,S,E,A,I,C,X + per-`next` install brackets + per-epoch drain with stop reason | **Astra's set as canonical** (finer: separates inspection envelope from completion-publication wait and the pump/dispatch tail), with Terra's two windows — per-epoch union window primary, whole-walk secondary, denominators always explicit |
| Raw per-job records | GLM: capped side file; Astra/Terra: aggregates first | **Aggregates only in the first slice**; the side file is a later fork once re-bucketing demand is real |
| Campaign transport | first-class diagnostic sample kind vs companion artifact | **Companion artifact / namespaced `details` key + explicit `measurement` kind** (mirrors the counters design's schema-2 `measurement` field); teach the validator to keep diagnostic rows out of timing pairs — do not touch `pairs()` semantics |
| Worker fraction | GLM per-worker span first-start→last-complete; Astra union of epoch windows | **Astra's union windows**, with GLM's inter-epoch caller-gap timestamps captured in the perf example loop (outside the library, free) |

# Distinctive contributions to keep

- **Terra**: the two-window discipline with labeled denominators; checked/wide
  counters with explicit overflow bins; the fake-clock validation scenario list
  (P1, J1, K0, nested, early-stop, merge incompatibility); "never convert
  budget-stall events into stalled nanoseconds".
- **Astra**: the complete R/S/E/A/I/C/X boundary table incl. completion-publication
  wait and closure tail; nesting-union and zero-job-worker bias correction;
  fixed-window temporal busy-fraction bands (5-point, duration-weighted) as the
  sustained-imbalance view; the unknown-size row in the size×duration matrix;
  outstanding-at-admission (event-weighted) to show whether K-pressure persists
  or blips.
- **GLM**: file:line registry grounding (incl. `sleep/counters.rs` privacy and
  the `use_current_thread` index-0 handler caveat); wait_ns split by
  spawner==executor vs mismatch as the steal/injection lower bound; the
  integral-equals-`active_job_nanoseconds` consistency check; epoch
  time-to-first-start; the two-channel `diagnose` output (JSON stdout, human
  summary stderr).

# Selected first slice

1. Extend `parallel-diagnostics`; add timestamps/fields at `reserve`, before
   `scope.spawn`, closure entry, `start`, after `inspect`, `complete`; records
   live in existing arena nodes (GLM's costing: two clock reads outside locks).
2. Occupancy integrals at **every** transition (including `pump` admissions),
   with the active-integral consistency check.
3. Histograms via the shared zero-log2-ns-v1 layout; occupancy count domains as
   exact integer bins, duration-weighted; versioned schema id in every document.
4. Versioned JSON on stdout for `diagnose` (`kind: "parallel-occupancy"`,
   instrumented flag, P/J/K, windows, histograms, workers, completeness), human
   line on stderr; campaign adapter validates and stores under a namespaced
   `details` key; runner validator excludes diagnostic-kind rows from timing
   pairs.
5. Per-worker counts + union busy fractions including zero-job workers;
   index→TID map via `start_handler` at the perf example's pool construction.
6. Wait_ns split by spawner==executor; per-epoch drain histogram with stop
   reason; time-to-first-start.

**Deferred:** sampler thread, fixed-window temporal plots, raw per-job side
file, cross-walk shared-pool observer, per-frame/serial backend parity.

**Validation before acceptance** (union of the three lists): fake-clock
deterministic traces; bin-sum = window duration; active integral = legacy
counter; every admitted job completes at join; P1/J1/K0; wide shape (occupancy
pins near 1, wait near zero) vs dense/skewed; parity with uninstrumented
traversal; overhead self-report (clock-read counts, matched overhead
experiment) — never substituted for timing.

# Forks left to the human

1. Final say on the pow2-vs-1-2-5 layout registry choice (my selection: pow2).
2. Whether a diagnostic campaign kind becomes first-class in the runner later.
3. Whether whole-pool attribution (shared observer across concurrent walks and
   other application work) is a goal — needs caller adoption, out of scope now.
4. Whether the inter-epoch caller-gap capture belongs in the example loop now.

The three wave documents remain the evidence; this synthesis selects, it does
not supersede them. Implementation is uncommissioned pending these selections.
