---
type: PerformanceEvidence
title: fclones-inspired scheduling probe — current diff-dirs topology crossover
description: Archived Rust probe and all 128 clean read-only paired/coordinated observations on two small owned metadata fixtures.
resource: /perf/results/fclones/README.md
status: measured-bounded-clean-only
generated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e5090f909ffeUTatZnRBEq6byh"
    title: Builds and runs one same-artifact topology probe after inspecting fclones and current diff-dirs scheduling
  - resource: /design/performance/fclones0.gpt6ax.md
    title: Interpretation and ranked follow-through
  - resource: /perf/results/fclones/probe.rs
    title: Exact setup, timing, control ordering and result assertions used
  - resource: /perf/results/fclones/samples.csv
    title: All 128 timed observations without exclusions
verification:
  method: Release build, new owned fixture, one warmup per control/configuration, balanced cyclic/reverse control order, clean summary parity on every call
  scope: Standard observer and full-visitor stat comparison; wall time only, no fclones execution or production change
---

# Scope and result

This runs **diff-dirs only**. fclones source motivated the scheduling question;
there is no measured fclones/directories throughput comparison. See the
[assessment](/design/performance/fclones0.gpt6ax.md) for interpretation.

One new fixture contains two shapes, each with a source and four distinct target
trees. Each tree has **4,096 empty regular files** at the same fixed exact mtime
(`1700000000` seconds + `123456789` nanoseconds since the epoch). Flat has no child
directories; sharded has 256 children containing 16 files each. Across both shapes
and all five roots: 40,960 files, no symlinks, no content payload. Setup is outside
measurement and refuses existing roots. Expected directory comparisons per lane
are **1** and **257** respectively. N1 uses the first target; N4 uses all four.

Controls, all in **one executable**:

- `pairs-serial`: run N sequential `walk` calls one after another.
- `pairs-frontier-p4`: run N borrowed-pool walks one after another, each P4/J4/K256.
  This is not N concurrent walkers or N separate pools.
- `coordinated-serial`: one N-lane `Coordinated` walk, sequential execution.
- `coordinated-p4`: one N-lane `Coordinated` walk installed in the same P4 pool,
  `Execution::Parallel`. J/K does not apply to this scheduler.

All use `NoVisitor`/full compatibility semantics and `StatKey`, default source
retention and Standard enumeration. This is not JW's contextual policy, declared
inspection, native-dirent or synchronization. Pool construction and immutable
binding/policy configuration precede timing. Runtime construction, root binding,
whole traversal, returned group disposal and summary extraction are timed.
Immediate unexpected differences/errors abort inside consumption; full summary
equality and cleanliness assertions are outside timing. These different APIs
carry different output/continuation overhead, so this is an API comparison,
not an isolated estimate of scheduler overhead.

For each shape/N, each control warms once. Eight rounds give every control each
of four positions twice: four cyclic forward orders followed by four cyclic
reverse orders. All **128 timed samples**, plus warmups, completed with clean,
equal summaries and the expected directory counts. There were no discarded
samples, retries or post-result tuning. Configurations run in fixed order
flat/N1, flat/N4, sharded/N1, sharded/N4; cross-configuration drift is uncontrolled.

## Observed wall time

Milliseconds: median **[min–max]**, n=8 per cell. These are raw per-control
distributions, not paired ratio estimates or confidence intervals.

| Shape / N | Independent serial | Independent frontier P4 | Coordinated serial | Coordinated P4 |
| --- | ---: | ---: | ---: | ---: |
| Flat / 1 | 25.643 [20.557–47.313] | 25.122 [21.394–29.447] | 23.435 [21.236–30.181] | 18.065 [14.692–44.610] |
| Flat / 4 | 83.006 [72.481–132.561] | 102.747 [84.150–147.988] | 74.716 [52.754–107.497] | 44.612 [32.811–84.272] |
| Sharded / 1 | 31.184 [28.744–35.050] | 13.932 [11.067–18.416] | 38.117 [31.457–40.801] | 35.057 [31.544–37.784] |
| Sharded / 4 | 133.810 [118.194–279.117] | 61.387 [48.592–179.384] | 106.411 [93.130–153.036] | 106.165 [84.894–183.338] |

The source predicts the crossover: flat has no independent directory jobs for
the paired frontier; coordinated flat work can use its inner parallel map. Each
sharded leaf is below the 64-name threshold and coordinated inter-group traversal
is sequential, whereas the paired frontier has independent child jobs. The
sharded root still has 256 entries and can use inner parallel work, so it would
be incorrect to say that *no* coordinated parallel work occurs.

Shared source work remains useful (see coordinated versus serial pairs), but does
not guarantee lowest wall time. No proposed hybrid scheduler was implemented.
The observations warrant that experiment; they do not predict its speedup.

## Identity and conditions

- Provider: `d49e2c0b6012b45deed3df17aa29f8e909fbd07e`, package version 0.11.0.
  Only research documentation was committed while the run was active; Rust sources
  were unchanged. The pre-existing `.beads/issues.jsonl` change was unrelated.
- Compiler: `rustc 1.101.0-nightly (822182db4 2026-10-13)`, full compiler commit
  `822182db4c4a1827256881d8c7aa685f0bcf2b11`, LLVM 23.1.3, x86_64 Linux.
- Default Cargo release profile; `parallel` feature only, no phase/occupancy
  diagnostics. The standalone lock resolves Rayon 1.12.0, rayon-core 1.13.0,
  crossbeam-utils 0.8.23, crossbeam-epoch 0.9.21, crossbeam-deque 0.8.8 and either
  1.19.0. This is its own preserved lock, not an assertion that the workspace
  lock was used. Every compared control uses those same dependencies.
- Host: Ryzen 7 5800X, 8 cores / 16 logical CPUs; Linux `7.1.0-debplus.1`.
  Fixture on `/dev/nvme0n1p6`, Btrfs root subvolume, `compress=zstd:7,ssd,relatime`.
- Warm repeated namespace access; no cache dropping, CPU affinity or host
  exclusivity. No contemporaneous load trace, CPU-time, RSS, allocator, source
  acquisition or syscall measurements. Ranges expose substantial noise. The
  host/compiler details were read around the run, not sampled continuously.
- Measured binary SHA-256:
  `c854b86dd16c6dbac375133b9742dc443c0fb397184cfe9ac7f0cbad9b3b9201`.
- Archived lock SHA-256:
  `5031408d248fafed775881a61120295b882047de35b0307ed7db08ec3cd7a5b2`.
- Raw CSV SHA-256:
  `4b9b9d6899169010eb89df9f08714b4c27dba83b2f1ce34e5b9129e6912b70de`.

## Reproduce

Archived [probe source](probe.rs), [manifest](probe.Cargo.toml),
[lock](probe.Cargo.lock) and [raw observations](samples.csv) are copies of the
actual scratch inputs/output. The manifest's relative library path assumes the
following original layout; restore these into a new scratch checkout of the
provider revision above (or explicitly record a changed provider). Do not reset
an occupied checkout to reproduce a benchmark.

```sh
mkdir -p .test-agent/fclones/probe/src
cp perf/results/fclones/probe.rs .test-agent/fclones/probe/src/main.rs
cp perf/results/fclones/probe.Cargo.toml .test-agent/fclones/probe/Cargo.toml
cp perf/results/fclones/probe.Cargo.lock .test-agent/fclones/probe/Cargo.lock
cargo build --locked --release --manifest-path .test-agent/fclones/probe/Cargo.toml
.test-agent/fclones/probe/target/release/fclones-schedule-probe setup .test-agent/fclones/fixture-NEW
.test-agent/fclones/probe/target/release/fclones-schedule-probe run .test-agent/fclones/fixture-NEW > .test-agent/fclones/samples-NEW.csv
```

The original build omitted `--locked` and generated the archived lock once;
reproduction pins it. Binary hashes can differ with checkout paths/toolchain.
The fixture and scratch artifacts are left available; cleanup is deliberate.
