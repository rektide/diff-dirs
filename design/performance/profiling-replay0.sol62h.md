---
type: ImplementationReceipt
title: Verified comparison replay for external profilers
description: Stage 2 exercises the unchanged exact-name case and a wide shared Criterion/replay workload with actual Rayon work.
resource: /design/performance/profiling-replay0.sol62h.md
status: implemented-and-verified
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-11-28" }
sources:
  - { resource: "opencode://ses_dde6e0ec2ffeLLlO6DuVwZhv08", title: "Implemented and exercised bounded comparison replay" }
  - { resource: /design/performance/profiling0.gpt62a.md, title: "Profiling plan, including the replay contract and later Tracy work" }
  - { resource: /design/performance/profiling-perf0.sol62xh.md, title: "Stage 1 control builds and captures" }
  - { resource: /perf/comparison/README.md, title: "Maintained usage guide" }
---

# Verified comparison replay for external profilers

`c81e0f51` adds `profile FIXTURE OUTPUT (--case ID | --run FILE) --repeats N`
after the symbolized build in `f4ea5e6d`. Neither production code nor the
campaign timing schema changed. Existing fixtures, Criterion selectors and
`sample --run` descriptors still work. The [guide](../../perf/comparison/README.md#replay-one-verified-workload)
describes preparation, warmup, fresh sessions, per-operation oracle/layout
checks and the distinct incomplete/error/complete receipt protocol.

## Executed on this checkout

All local artifacts are under `.test-agent/profiling-stage2/` (`exercise.sh`,
`exercise.log`, receipts, Criterion logs, ELF hashes, environment, `perf.data`
and symbolized reports). The feature-off `replay-elf` has SHA-256 `aac09fb48b4128090758989fa4afba48b9b47ec940c47e4953987b163518a417`,
ELF build ID `879c59e261bd08e473d59c500501738625a39c94`. Host: Btrfs, Linux
`7.1.0-debplus.1`, `perf 7.3.4`, rustc `bdf712ee8`.

| Shared Criterion ID | Ready root | Verified warm-repeat run |
| --- | --- | --- |
| `warm-file-exact-name-inspector/content-sampled-16k/early` | `.test-agent/profile-baseline-40bb5dc6/fixture` | 100 repeats; Criterion `CRITERION_CASES` and replay selected exactly the same `d0` coordinate, size 94,268, byte 16,260, Different; 7 declared outcomes, one selected |
| `inspector/fresh-enumerated-session/content-sampled-16k/serial` | `.test-agent/profiling-stage2/wide-fixture` | 100 repeats, joined `d0,d1`, 256 selected outcomes |
| `inspector/fresh-enumerated-session/content-sampled-16k/width-4` | same wide fixture | 100 repeats, matching serial outcome SHA-256 `1200a422feaaef4e0b39ae0fa55a4702666bfecc2c643f0627feaaa99305593f` |

Each Criterion ID executed with `--test` on the normal bench artifact; both
enumerated `run_id`s matched `CRITERION_ENUMERATED_CASE`. No Criterion estimate
or native timing pair was produced. The wide fixture is a separate realization
of [`profile-wide-1701.json`](../../perf/comparison/specs/profile-wide-1701.json):
128 paired regular files at the root in each lane. The scaling fixture has at
most 19 immediate entries in a directory; replay rejected it for `width-4` and
retained the failed qualification receipt. `--run` using the resolved width-four
descriptor also completed (2 repeats, no warmup). A deliberately terminated
process retained `request.json`, with no completed `receipt.json`.

`perf record -e cycles:u -F 99 --call-graph dwarf -- ... profile ...` retained
199 samples on `early` (2,000 repeats) and 684 on `width-4` (800 repeats), no
reported loss. The wide capture resolves production content XXH3 work on
**all four** named workers, not just thread startup. These are process-wide
user-cycle samples, not elapsed overlap or a speedup result. Fixture verification
SHA-256/rendering is still visible in `early`; keep setup and replay validation
separate from the core operation when adding timeline zones.

## Starting point for Tracy

Use new output directories; the existing fixtures need not be regenerated:

```sh
cargo build --locked --profile profiling -p diff-dirs-perf-comparison
out="$PWD/.test-agent/profiling-stage2"
bin="$PWD/target/profiling/diff-dirs-perf-comparison"
group=inspector/fresh-enumerated-session/content-sampled-16k
"$bin" profile "$out/wide-fixture" "$out/recheck-width4-NEW" --case "$group/width-4" --repeats 100 --regime warm-repeat
```

[`profile.rs`](../../perf/comparison/src/profile.rs) owns the request and host
lock, immutable preparation, a caller-owned named Rayon pool, the warmup and
bounded loop, per-operation verification and the final receipt. It is the seam
for later capture lifecycle and separating operation spans from validation.
[Plan §3](profiling0.gpt62a.md#3-tracy-put-a-timeline-around-one-verified-comparison)
still owns feature gating, protocol verification, attach/disconnect behavior,
trace checks and exclusion of tracing-enabled artifacts from timing. None of
that is installed in this stage.
