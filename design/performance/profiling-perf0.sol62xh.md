---
type: ImplementationReceipt
title: Symbolized Criterion profiles with Linux perf
description: Verification of the release-derived profile and named timing reference, with kernel and real-file CPU captures and their limits.
resource: /design/performance/profiling-perf0.sol62xh.md
status: implemented-and-verified
generated: { by: "model:openai/gpt-6.2-sol#xhigh", at: "2026-11-28" }
sources:
  - { resource: "opencode://ses_dde77f5e1ffeUP84YJIVaQGO7T", title: "Executed the Linux perf guide verbatim and checked ordinary Criterion references and failure handling" }
  - { resource: /design/performance/profiling0.gpt62a.md, title: "Profiling plan, original control and fixture" }
  - { resource: /perf/comparison/README.md, title: "Maintained Criterion and Linux perf instructions" }
---

# Symbolized Criterion profiles with Linux perf

The workspace `profiling` profile inherits `release`, adds line tables and
keeps symbols. The [guide](../../perf/comparison/README.md#attribute-cpu-cost-with-linux-perf)
uses Cargo's artifact JSON rather than guessing a hash-suffixed filename.
Linux tools suffice for discovery, capture and evidence, so no new Rust
helper, dependencies or workload code are needed. Keep ordinary `cargo bench`
for named timing references.

## Captures

Shared Ryzen 7 5800X host, Linux `7.1.0-debplus.1`, perf `7.3.4`, rustc
`bdf712ee8`. The two captures used the same feature-off ELF: SHA-256
`3fe48bcec60337823d32c39c92e72eca6cc0fc186b7e1f4e51a8ed0e32dade46`, build ID
`e2a84f56878e0b3a83550fe6741c799a9a002fb8`. Cargo artifact JSON reports opt-level
3 and `line-tables-only`; `readelf` confirms `.debug_line` and `.symtab`. Both
capture directories below are local, ignored children of `.test-agent/` with
the original ELF, commands, IDs, input and host manifest, `stat.txt`,
`perf.data`, reports and stdout/stderr. The compiled-input hashes bind the
then-current guide too; its later reporting notes did not change the tested
Bash block or build settings.

| Exact case | `--profile-time` | `cycles:u` samples (lost) | `perf stat` cycles / instructions | Directory |
| --- | ---: | ---: | ---: | --- |
| `kernels/production-layout-cursor-encoder-xxh3/split-shared-128/1048576` | 5 s | 539 (0) | 18,955,740,372 / 58,105,279,752 | `comparison-perf.rUFv0AKL` |
| `warm-file-exact-name-inspector/content-sampled-16k/early` | 15 s | 1,581 (0) | 38,820,218,026 / 94,575,720,182 | `comparison-perf.e0bE2TEt` |

The kernel is fixture-free: `comparison::encode` (40.37% self), production
`LayoutEncoder::push` (20.01%) and `LayoutCursor::next` (14.99%) resolve.
This is synthetic extent normalization/encoding, not FIEMAP or whole-tree cost.

The inspector used the existing required-reflink scaling fixture on Btrfs at
`.test-agent/profile-baseline-40bb5dc6/fixture`, Ready identity
`f4588a5e894a337a3fca3f40c80057b351fb626eae8d62f33e533f60894fbea8`.
The logs confirm `d0`, 94,268 bytes per side, difference at byte 16,260,
same exact-name case and serial execution as the control. The initial
`--time 0%-4%` slice (`setup-window-self.txt`) shows fixture payload rendering
and oracle traversal; the `25%-75%` slice (`loop-middle-callers.txt`, 733
samples) has production `Prepared::run_inner` → `inspect_declared_group` →
`declared::inspect_using`. The middle slice's self report also shows path
hashes and `InspectionEpoch::directory`. Those are distinct costs from
preparation; the slices are not exact phase intervals or per-operation counts.

Some hardware samples on this host resolve only to addresses in or around
syscalls even with `exclude_kernel=1` (consistent with PMU skid); unresolved
self rows account for about 23.5% of event weight in the whole inspector report.
Do not assign those cycles to a production Rust function. The separate
software `cpu-clock:u` inspector run (`comparison-perf.5WrxWkZQ`, 400 samples,
zero lost) also finds `InspectionEpoch::directory`. Software-clock samples are
not interchangeable with hardware cycles. Neither event explains elapsed waits.

## Timing and skips

Local `.test-agent/profiling-stage1-40bb5dc6/` retains the exact extracted Bash
block, run-directory pointers, checksum checks and ordinary Criterion logs.
An unmatched ID and a real-file case with no fixture each stopped at the
completion check after `perf stat`; neither produced `perf.data`. The
fixture-free kernel's unrelated real-file skip did not mask its valid result.
The software clock probe and kernel capture also completed (136 samples).

The original controls under `.test-agent/profile-baseline-40bb5dc6/` were used
read-only. Named comparisons used a separate copy of `criterion/` and checked
the original files and copied `before-40bb5dc6` reference by SHA-256. The
fixture was verified in the existing Criterion pre/post checks. Timing runs
used the ordinary benchmark artifact, not the symbol-rich profile.
The bounded fresh kernel save and repeat used the same executable
(`4135225aeddd…`) and yielded 2.797 and 2.555 µs respectively (20 samples).
The first comparison against the older kernel reference was noisy (point
estimate 5.983 µs with a 4.666–7.631 µs interval); those estimates are retained,
not evidence of a regression from this profile-only change.

## Next stage

The benchmark filter does not remove fixture and case preparation, and this
single-path inspector cannot answer worker overlap. Keep this external CPU
profile independent of replay and Tracy. Replay should match the existing
`early` case's selection, declared inspection and verdict first, then add a
wide workload that actually reaches the Rayon admission threshold. Verify
Tracy client/collector protocol and timing-build exclusion separately; no
trace features or replay commands were added here.
