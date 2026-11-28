---
type: ImplementationPlan
title: Measuring changes with Criterion, Linux perf and Tracy
description: A working before/after baseline and a proposed sequence for attributing comparison costs to code and execution phases.
resource: /design/performance/profiling0.gpt62a.md
status: historical
generated: { by: "model:openai/gpt-6.2-astra#xhigh", at: 2026-11-27 }
updated: { by: "model:openai/gpt-6.2-sol#xhigh", at: 2026-11-28 }
sources:
  - { resource: "opencode://ses_dde5907f3ffeNK4ZRxkVESSO8L", title: "Verified the final Tracy controls and the local timing and capture entrypoints" }
  - { resource: "opencode://ses_dde632ec0ffeZ8JQ0Fw5sZ2M7o", title: "Implemented and smoke-tested opt-in Tracy capture with the protocol 83 client" }
  - { resource: "opencode://ses_dde6e0ec2ffeLLlO6DuVwZhv08", title: "Implemented verified replay and selected a fixture that exercises Rayon" }
  - { resource: "opencode://ses_dde77f5e1ffeUP84YJIVaQGO7T", title: "Implemented and exercised the Criterion and Linux perf parts of the plan" }
  - { resource: "opencode://ses_de0e9af2dffeFhYbjIRK3pon7I", title: "Saved kernel and real-file Criterion baselines, sampled the kernel with perf and checked Tracy protocol compatibility" }
  - { resource: /perf/comparison/benches/comparison.rs, title: "Existing comparison benchmarks, setup, capability skips and timing-build guard" }
  - { resource: /perf/comparison/src/sample.rs, title: "Independent verification, optional warmup and measured operation boundaries" }
  - { resource: /tree/inspect/src/shared.rs, title: "Group inspection and actual Rayon admission threshold" }
  - { resource: /measure/phases/README.md, title: "Existing primitive work counters and summed service times" }
  - { resource: "file:///home/rektide/src/zxcide/doc/profiling/README.md", title: "Local precedent for profiling a Criterion case and matching the Rust Tracy client to capture tools" }
---

# Measuring changes with Criterion, Linux perf and Tracy

**Delivery addendum (2026-11-28).** The comparison workflow below is implemented;
use the [maintained guide](../../perf/comparison/README.md#criterion) for current
commands. The receipts cover [symbolized Linux perf](profiling-perf0.sol62xh.md),
[shared verified replay](profiling-replay0.sol62h.md) and
[final Tracy capture, controls and local deployment](profiling-tracy0.sol62xh.md).
Use `profile-wide-1701`, not the scaling fixture originally proposed in §3,
for the worker overlap case. Capture is explicitly opt-in; use the ordinary
bench profile, without trace features, for before/after estimates. §4 unit D
is a workflow for a future production change, not an optimization made here.

**Recommendation:** save a Criterion baseline for the case a change is meant to improve. When it moves, sample the same work with Linux `perf` to find where CPU cycles went. Use Tracy when the question is about elapsed time: which stage ran, on which thread, and what overlapped? Confirm the change with the original uninstrumented benchmark. Each step can land and be useful independently.

Start with read-only comparisons. They already have a [Criterion target](../../perf/comparison/benches/comparison.rs), [seeded fixtures and predicate oracles](../../perf/comparison/README.md), and a [native campaign runner](../../perf/runner/README.md). Sync/application costs need a different control: an `apply` against an already-synchronized target measures different work on iteration two. Add those cases through `perf/operation` with its private per-attempt resets when an effects change needs them.

## 1. The iteration loop works today

Use the existing `diff-dirs-perf-comparison` bench (`harness = false`, Criterion 0.8.2). Pick **one primary case** and a nearby control before editing:

| Change under investigation | Primary case | Useful control or limit |
| --- | --- | --- |
| Layout normalization/encoding | `kernels/production-layout-cursor-encoder-xxh3/split-shared-128/1048576` | `equal-coalesced` at the same logical coverage. Synthetic pages exercise the production cursor/encoder; neither case calls FIEMAP. |
| Prefix rejection or full hash | `warm-file-exact-name-inspector/content-sampled-16k/early` | `equal-long` must reach the full check; also run `content-full` on the same selected files. This includes fresh inspection and file reads. |
| Acquiring facts once for several destinations | `inspector/fresh-immediate-session/stat/1` and `/4` on the scaling fixture | Compare each width **to itself** across revisions. Check source reuse with a separate diagnostic run. Immediate inspection covers one directory, not a recursive walk. |

Example from the workspace root (shell). Use a **new** output directory per series, on the same host. Keep this `CRITERION_HOME` across checkouts; if the candidate uses a separate workspace, set it to the same absolute path there.

```sh
series="$PWD/.test-agent/layout-iteration-01"
mkdir -p "$PWD/.test-agent" && mkdir "$series" || exit 1
export CRITERION_HOME="$series/criterion"
unset DIFF_DIRS_BENCH_FIXTURE               # kernel needs no filesystem fixture
case_id=kernels/production-layout-cursor-encoder-xxh3/split-shared-128/1048576
base=before-layout-change
bench() { cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- "$case_id" "$@"; }
bench --save-baseline "$base" --noplot >"$series/before.log" 2>&1
# Repeat once before changing code (A/A); then edit and rebuild (A/B).
bench --baseline "$base" --noplot >"$series/repeat.log" 2>&1
# After the edit; use a fresh log name for each candidate.
bench --baseline "$base" --noplot >"$series/candidate-01.log" 2>&1
```

Use `cargo bench`, not `cargo criterion`, for Criterion's named baseline flags. `--baseline` keeps the reference; reusing `--save-baseline` overwrites it. Keep the output log **and** copy the `new/` and `change/` estimates/samples you intend to cite before the next comparison replaces them. For real-file cases set `DIFF_DIRS_BENCH_FIXTURE` to the same immutable Ready root on both runs; the [scaling fixture recipe](../../perf/comparison/README.md#seeded-substantial-fixtures-and-matrices) creates one on a required-reflink filesystem. Keep fixture verification, declarations, oracle and pool setup outside timed iterations; keep fresh sessions and consumption of their outputs inside. Calibration warms the input. Check that the requested ID actually produced estimates: an unmatched filter or a capability skip can exit successfully.

**First control, executed here.** On the unmodified benchmark/core inputs from `40bb5dc6`, the split-128 case above gave 2.427 µs on the first run and 2.538 µs on the second (Criterion point estimates, 100 samples each). Criterion reported a **+5.77%** change, 95% interval **[+4.88%, +6.59%]**, on the **same executable** (`8df4f6558f00…`, rustc `bdf712ee8`, Ryzen 7 5800X, shared host). A significant within-run estimate does not exclude between-run drift. The reusable reference here is `before-40bb5dc6` under `.test-agent/profile-baseline-40bb5dc6/criterion`; `base.log` and `repeat.log` retain the executable and build identities. These machine-local files are ignored; use the recipe for a fresh checkout.

The same executable also saved a baseline for the real-file `early` case: **313.32 µs** [310.72, 316.23], 100 samples. The selected `d0` file retained its 94,268-byte size; the independent oracle locates the edit at byte 16,260, inside the 16 KiB prefix. That estimate is for the entire exact-name inspector case, including route and file acquisition. To compare your next edit on **this checkout**:

```sh
out="$PWD/.test-agent/profile-baseline-40bb5dc6"
CRITERION_HOME="$out/criterion" DIFF_DIRS_BENCH_FIXTURE="$out/fixture" \
  cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- \
  warm-file-exact-name-inspector/content-sampled-16k/early --baseline before-40bb5dc6
```

For review, give the case ID, baseline/candidate revisions and hashes, compiler/flags, fixture and selected case identities (`CRITERION_BUILD`, `CRITERION_FIXTURE`, `CRITERION_CASES`), estimates with intervals, and the same-build spread. Match host, filesystem/mount, cache regime, pool width and background load. Re-run a suspected change in alternating before/after order with preserved binaries. A repeated material delta **and** matching outcomes are grounds for investigating a regression; a shared CI runner's single percentage is not a merge gate.

## 2. Linux perf: attribute CPU cost without changing production code

**Deliverable:** a release-derived root `[profile.profiling]` with line tables and stripping disabled, plus a recipe in `perf/comparison/README.md`. Keep the ordinary bench profile for elapsed-time comparisons. Start with the external Linux tool: it can sample existing Rust code and Rayon workers without adding a per-event measurement dependency to the benchmark.

Build **before** capture. With the proposed profile, select the benchmark executable from `cargo bench --locked --profile profiling -p diff-dirs-perf-comparison --bench comparison --no-run --message-format=json` (the `compiler-artifact` for bench target `comparison`, field `executable`). `BENCH` below is that absolute path; `OUT` is a fresh directory. Do not run `perf record cargo bench`: that samples build and report generation too.

```sh
perf stat -e cycles:u,instructions:u -- true                 # permission/PMU probe
perf stat -o "$OUT/stat.txt" -e cycles:u,instructions:u -- \
  "$BENCH" --bench "$case_id" --profile-time 5
perf record -o "$OUT/perf.data" -e cycles:u -F 99 --call-graph dwarf -- \
  "$BENCH" --bench "$case_id" --profile-time 5
perf report -i "$OUT/perf.data" --stdio --no-children > "$OUT/self.txt"
perf report -i "$OUT/perf.data" --stdio > "$OUT/callers.txt"
```

`--bench` matters when launching Criterion's executable directly; `--profile-time` repeats the case without producing timing estimates. These are **process-wide user-space** counts and sample stacks, including startup, validation and teardown. Check the sample count, lost events, unresolved frames and whether the selected loop dominates. For a real fixture, preparation/oracle reads can dominate even with a case filter. In that case use the bounded replay below, increase the number of validated iterations, and retain the setup cost label. User-cycle samples cannot explain time asleep in filesystem calls. Use the [phase work counts](../../measure/phases/README.md) and timeline to distinguish that from CPU work; do not infer I/O bytes from logical coverage.

**Pass:** a nonempty `perf.data` and readable production stack for the chosen operation, plus exact binary/build ID, input, arguments, kernel, `perf version`, event set and capture log. Preserve the binary with the data for symbolization. If PMU access is denied, record the reason; try `cpu-clock:u` only if available and label it as a different event. No privilege changes or system-wide sampling required.

**Executed here:** `perf 7.3.4` counted the user-space events and recorded **473 `cycles:u` samples** on the existing optimized split-128 bench (`--profile-time 5`). Self samples resolved to both production `LayoutEncoder::push` and `LayoutCursor::next`; the synthetic `comparison::encode` driver was also prominent. This establishes symbol-level attribution, not a claim about whole-tree cost. The binary, `perf.data`, log and text report are under `.test-agent/profile-baseline-40bb5dc6/perf-smoke/`.

## 3. Tracy: put a timeline around one verified comparison

**Deliverable:** a bounded read-only `profile` subcommand in `perf/comparison`, a `tracy` Cargo feature on that instrument, and optional static `tracing` zones in the owners of the measured operations. Prefer `tracing-tracy` in the executable: libraries emit spans but an embedder keeps control of its subscriber. Direct `tracy-client` zones would also work, but would couple production owners to Tracy's native client for a timeline that can be expressed with ordinary synchronous spans.

1. **One workload for both tools.** Have `profile` take the existing Ready root and strict `RunSpec`, a bounded repeat count, and an output directory. Reuse `Prepared::inputs` / `run_with_inputs`, the host lock, warmup regime, per-iteration fresh sessions and the existing pre/post checks in [sample](../../perf/comparison/src/sample.rs). Validate every iteration against the same oracle, including layout stability when applicable. Drop outcomes between repeats. First replay the existing `early` benchmark's exact case selection and declared path. For worker overlap use the scaling fixture, `content-sampled-16k`, enumerated, `d0,d1`, at zero and four threads; register each `RunSpec` as its own Criterion ID before drawing timing conclusions. Both `perf` and Tracy can profile that spec. Emit a **profile receipt**, including outcome digest and repetitions, outside the campaign timing schema.
2. **Feature and ownership.** Proposed `profile-zones` on `tree/inspect` and, only for its own spans, `tree/compare`; forward these from `perf/comparison:tracy`. Put `tracing-subscriber` and `tracing-tracy` behind the instrument's optional feature. Default builds compile out the span call sites and field evaluation. The profile process alone installs the subscriber, before starting its own named Rayon pool, so worker spans are visible. No thread-local subscriber scoped only to the caller. Keep Tracy independent of `phase-diagnostics`; the existing recorder remains the authority for primitive counts and summed service spans.
3. **Zone map.** Use fixed names such as `comparison.prepare`, `comparison.warmup`, `comparison.run`, `comparison.verify` in the instrument. Place `coordinated.group` around a joined group and `inspect.list` / `inspect.acquire` around directory or batch work in [shared inspection](../../tree/inspect/src/shared.rs). Put worker zones around work actually executing on that worker; close each guard on the thread that opened it. Start coarse: no zone per entry, read, extent or hasher update; no path names or file contents as labels. Do not change task batching just to produce a trace. Check a sufficiently wide group: `indexed_map` currently takes the parallel path only at ≥64 items. A four-thread pool is not evidence that four workers did useful work. Nested/overlapping durations are not additive.
4. **Attach and finish.** The locked `tracing-tracy 0.12.0` + `tracy-client 0.19.1` + `tracy-client-sys 0.31.0` embeds **Tracy 0.15.0, protocol 83**, matching the installed tools; the earlier 0.30.1 system crate used protocol 82. Build with a C++ compiler, `default-features = false`, `enable`, `ondemand`, `only-localhost` and manual lifetime in the bridge. In explicit capture mode the driver starts `tracy-capture` on IPv4 loopback and waits with a deadline **before** replay. Bound capture size/repeats; on timeout, mismatch or disconnect retain an incomplete receipt. Open the completed trace in the matching viewer or export it with `tracy-csvexport` and verify operation/worker zones. Process success or a nonempty file alone is insufficient.

**Pass:** default core/facade dependency trees contain no native client or subscriber, and disabled zones add no clocks/formatting/threads. With the trace feature enabled but no collector, ordinary library calls still terminate normally. With a collector, serial and parallel profiles return the same validated outcomes as the uninstrumented run. Compare feature-off, feature-on/disconnected and feature-on/connected under the same profiling build settings and case; report observer overhead and trace size. Reduce zone density if it changes the workload materially. Never subtract that overhead from timings.

## 4. Review and rollout

| Review unit | Evidence to request before moving on |
| --- | --- |
| **A. Adopt the baseline loop** (usable now) | One named reference, A/A repeat, affected real-file case where applicable. A PR can already link its logs + estimates. Add a new Criterion group only for missing workload coverage; validate its output outside the timed loop. |
| **B. Land the perf recipe and profiling build** | One kernel capture with symbols; one representative inspector/replay capture where setup can be distinguished. Retain `stat.txt`, reports and manifest in a fresh ignored run directory. Unsupported hosts can still run the Criterion kernels. |
| **C. Land replay and minimal Tracy zones** | Review owner/feature diff and trace protocol first. Exercise a valid capture, attach timeout, wrong protocol, rejected fixture and oracle mismatch. Reject a Tracy-enabled artifact from Criterion timing and native timing campaigns even when disconnected. The current `config::measurement()` only distinguishes phase diagnostics from timing; enforce this guard at the bench/build/sample boundaries and record actual features in `build.rs`. Retained profiling outputs must never be pairable as native timing rows. |
| **D. Use it on one change** | Show the clean before/after case, one profile explaining a specific cost, unchanged correctness/coverage, and the confirmatory clean rerun. Run kernel `--test` smoke and feature/build checks in ordinary CI; reserve calibrated baselines, reflink fixtures, PMU and live Tracy capture for suitable hosts. Retain failures/skips alongside run manifests; only share traces captured on owned fixtures. |

**Decision requested:** start with the existing comparison controls and the perf recipe (A/B); use C for the first question about worker overlap or time outside CPU execution. Expand to pair-walker frontier or transfer effects only with a named consumer workload and a baseline for it. This keeps every instrumentation change answerable to a measurement the reviewer can repeat.
