---
type: ImplementationReceipt
title: Verified Tracy replay and local timing controls
description: Final serial and width-four traces, balanced capture overhead, ordinary Criterion references, and separately installed entrypoints.
resource: /design/performance/profiling-tracy0.sol62xh.md
status: implemented-and-verified
generated: { by: "model:openai/gpt-6.2-sol#xhigh", at: "2026-11-28" }
sources:
  - { resource: "opencode://ses_dde5907f3ffeNK4ZRxkVESSO8L", title: "Rebuilt bf80dad4, ran the final paired observer controls and timing references, and deployed locally" }
  - { resource: "opencode://ses_dde632ec0ffeZ8JQ0Fw5sZ2M7o", title: "Implemented the bounded opt-in Tracy capture and initial protocol and worker smoke" }
  - { resource: /perf/comparison/README.md, title: "Maintained timing, perf, replay, and Tracy commands" }
  - { resource: /perf/comparison/src/profile.rs, title: "Verified replay and operation versus verification boundaries" }
  - { resource: /perf/comparison/src/profile/tracy.rs, title: "Local collector lifecycle and capture evidence" }
  - { resource: /design/performance/profiling-replay0.sol62h.md, title: "Exact-name and wide-case parity with Criterion, and external perf evidence" }
---

# Verified Tracy replay and local timing controls

`bf80dad4` adds explicit Linux loopback capture with Tracy 0.15.0 (protocol 83;
`tracing-tracy` 0.12.0, `tracy-client` 0.19.1, `tracy-client-sys` 0.31.0).
Only the capture driver starts the subscriber and native client. Both operation
owners compile their static spans out by default; the checked default facade
and feature-off comparison dependency trees contain no Tracy client or tracing
subscriber. This verification stage changes documentation, not production
comparison behavior. See the [runnable guide](../../perf/comparison/README.md#capture-a-tracy-timeline-on-linux)
and the earlier [Linux perf receipt](profiling-perf0.sol62xh.md) for CPU attribution.

## Matched replays

Host: shared Ryzen 7 5800X, Linux `7.1.0-debplus.1`, Btrfs, rustc `bdf712ee8`.
Built both ELFs from `bf80dad4` with `--locked --profile profiling`, same source,
compiler and recorded flags; SHA-256 prefixes `168c96bc745b` (feature-off) and
`228323190f4a` (Tracy). The dormant and attached controls use the **same** Tracy
ELF, with and without explicit `--tracy-capture`. Within each width, fixture,
recipe, destination lanes, resolved workload and bounds matched across modes.
Across widths only the RunSpec's thread count differs. Each process used 32
repeats plus one verified `warm-repeat` warmup. Twelve triplets per width ran
sequentially; each of the six mode orders occurred twice, and width-first was
balanced. No other build or test from this session ran during the series.

All 72 attempts completed, including all 24 captures. Final Ready verification
passed every time. Each repeat agreed with the independent oracle, retaining
256 selected destination/path outcomes; the serial and width-four digests
were identical: `1200a422feaaef4e0b39ae0fa55a4702666bfecc2c643f0627feaaa99305593f`.

**End-to-end process wall ms** (median [first–third quartile], 12 per cell):

| Width | Feature-off | Compiled, unattached | Attached | Paired attached minus unattached |
| --- | ---: | ---: | ---: | ---: |
| Serial | 417 [407–427] | 459 [408–499] | 785 [779–883] | +371 [305–435] |
| Four | 251 [232–300] | 247 [235–286] | 639 [584–709] | +361 [337–433] |

Paired dormant minus off: serial **+24.6 ms** [−20.8, +80.8], width-four
**+3.3 ms** [−3.3, +5.5]. Both interquartile ranges cross zero. Attached was
slower than dormant in all 24 pairs, but outliers reached 2.63 s. These are
descriptive spreads, not margins or a per-operation overhead estimate. The
parent's monotonic clock runs from immediately before spawning through blocking
wait for child exit. It includes startup, hashing the executable (35.5 vs
42.3 MB), lock, fixture checks, setup, warmup, all work and validation, and in
attached mode collector startup, transport and saving. It excludes CSV export.
The initial series used Python's timeout polling and quantized wall time; its
files are preserved but **not used** for this table. The reported series uses a
blocking wait with a separate signal deadline.

**Timeline.** All exports had exactly 32 `comparison.run` zones, one separate
warmup, one preparation, and 33 per-operation verification zones. Serial had
serial acquisition and no worker batches. Each width-four export contained
actual `inspect.worker.batch` intervals on four distinct worker threads inside
the joined groups. Of 384 measured operations, 380 reached four overlapping
worker zones and four reached three. This is elapsed overlap, not simultaneous
CPU execution or utilization. Trace sizes: **4,536–4,990 bytes** serial and
**23,953–24,612 bytes** width-four. Median attached `comparison.run` duration
was 8.51 ms serial and 3.06 ms width-four, with ranges 7.13–39.42 and
2.33–48.71 ms. The span includes recorder construction, the prepared operation
(including pool handoff), and the return bookkeeping. Native `api_ns` is the
narrower clock inside `run_with_inputs`, from just before dispatch through fresh
session binding, acquisition, exhaustion/reductions and the compact results;
it stops before diagnostics conversion. Replay does not publish it. Neither
clock includes the individual operation's oracle/digest validation, and the
full Ready pre/postchecks are outside the capture. Nested durations are not
additive. Do not subtract the end-to-end cost from zones or use them as timing
rows. This is one warm content workload, not layout, cold-cache, sync, or a
general performance guarantee.

## Ordinary Criterion reference

On `warm-file-exact-name-inspector/content-sampled-16k/early`, the ordinary
feature-off bench reused the original Ready root, `d0` coordinate, 94,268-byte
size and difference at byte 16,260. The old named reference `before-40bb5dc6`
was copied unchanged into a separate `CRITERION_HOME`. Each run used 100 samples.

| Run | Criterion time estimate [interval] | Criterion change estimate [interval] |
| --- | ---: | ---: |
| Original `before-40bb5dc6` | 313.32 µs [310.72–316.23] | — |
| Final vs. `before-40bb5dc6` | 320.41 µs [314.97–326.89] | +3.68% [+1.47%, +6.18%] |
| Final `--save-baseline before-bf80dad4` | 325.40 µs [319.36–332.77] | — |
| Final vs. `before-bf80dad4`, same ELF | 307.49 µs [303.15–313.12] | −4.95% [−6.86%, −3.00%] |

All three final runs used ELF `c110075f5720…`; both named references stayed
byte-identical across comparisons. The A/A swing is larger than the observed
old-to-final change, so this is verification of the loop, not a regression or
speedup finding. Criterion times the prepared inspector call with fresh
sessions, including recorder setup and result drop, not the outer fixture and
oracle work. The final installed feature-off replay also selected and verified
the same exact `early` case.

## Run it here

Deployed on PATH to `/usr/local/bin`: `diff-dirs-perf-comparison` is the
feature-off `target/release` build; `diff-dirs-perf-comparison-tracy` is the
trace-enabled `target/profiling` build. `diff-dirs-perf-fixture` is the release
fixture CLI. Installed hashes match the preserved ELFs; verification invoked
the names on PATH for Ready verification, an actual `sample` timing row,
`early` replay, and a live width-four capture with worker export. The sample
matched the wide replay digest. Build and deploy paths are in the logs below.

From this checkout, after a candidate edit, compare it to the saved **ordinary**
reference. Use a fresh log for each candidate and keep its `new/` and `change/`
files before the next run:

```sh
evidence="$PWD/.test-agent/profiling-final-bf80dad4"
CRITERION_HOME="$evidence/criterion" \
DIFF_DIRS_BENCH_FIXTURE="$PWD/.test-agent/profile-baseline-40bb5dc6/fixture" \
  cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- \
  warm-file-exact-name-inspector/content-sampled-16k/early --exact --noplot \
  --baseline before-bf80dad4 >"$evidence/candidate-01.log" 2>&1
```

For a new trace, use the installed `diff-dirs-perf-comparison-tracy` in the
[capture recipe](../../perf/comparison/README.md#capture-a-tracy-timeline-on-linux),
with `.test-agent/profiling-stage2/wide-fixture` as the Ready root and a fresh
output directory. Open the trace already captured via the installed command:

```sh
trace="$PWD/.test-agent/profiling-final-bf80dad4/install-width-4/comparison.tracy"
tracy-profiler "$trace"       # from a desktop session
tracy-csvexport -u "$trace"   # verified headlessly, no desktop needed
```

## Retained evidence and exclusions

Local ignored `.test-agent/profiling-final-bf80dad4/` has build commands/Cargo
artifact JSON, hashes, ELFs, install results, Criterion logs and sample/estimate
snapshots. `blocked-wait/` contains the schedule, chronological `attempts.jsonl`,
all request/terminal/collector records, traces, CSVs and summaries. The earlier
Stage 3 smoke and protocol failure are unchanged under `.test-agent/profiling-stage3/`.
Final `negative/` preserves protocol-82 rejection, attach timeout, missing Ready
root (no collector started), explicit capture on a feature-off build, and a
real attached outcome-bound failure with a successful logical fixture postcheck.
`negative/oracle-mismatch/` has a separate attached fault injection: after
oracle preparation, GDB flipped one byte on a private fixture's previously
equal target. It retained both the repeat-one oracle mismatch and the final
exact-byte verification failure, with zero verified repeats and an incomplete
receipt even though the collector wrote a trace file.
The dormant Tracy CLI refused `sample`, timing `build`, and `campaign`; an
ordinary-profile bench compiled with Tracy rejected Criterion before timing.
No privileged changes, viewer GUI verification, full-suite rerun, or production
optimization is claimed.
