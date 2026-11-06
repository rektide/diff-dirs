---
type: Benchmark
title: Extent-same ioctl hyperfine baseline
description: Reproducible hyperfine measurement of FIDEDUPERANGE (file-extent-same) per-call cost on the host btrfs — the dedupe side of the CoW/reflink family the ReflinkRequired transfer path clones from — with per-scenario pools, RT-pinned timing and retained raw results.
resource: /perf/extent-same-bench/README.md
status: verified-bounded-experiment
generated: { by: "model:zai-coding-plan/glm-5.3#high", at: 2026-11-02 }
updated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-03 }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies that deduplication was a misunderstanding in the comparison effort
  - resource: "opencode://ses_e61e1251cffe0mFqTdBC7PlEHc"
    title: Commissioned "hyperfine baseline for file_Extend_same ioctl" in bolderfs; built the fixture, debugged pool accounting and timing noise, executed the baseline and checked it in
  - resource: /perf/extent-same-bench/results/summary.txt
    title: "Derived per-call cost table from the 2026-11-02 run"
  - resource: /perf/extent-same-bench/results/results.json
    title: "Raw hyperfine export (medians, mins, all times)"
  - resource: file:///home/rektide/src/bolderfs/design/architecture/architecture0.gpt6a.md
    title: "Original commission grounding: deduplicate receives named a Bolderfs responsibility at the Akri boundary"
  - resource: /transfer/sync/README.md
    title: "ReflinkRequired whole-file FICLONE policy — the transfer-side sibling in the same CoW/reflink family"
  - resource: /perf/README.md
    title: "This repository's measurement domain: the directory-walk and frontier harness"
  - resource: "opencode://ses_e609ebc98ffepMwp7DlO9B4DZ1"
    title: Relocated the bench from bolderfs experiments into diff-dirs perf as its primary home and adapted this README without touching the measured artifacts
verification:
  run: "2026-11-02: 9 scenarios x 20 runs (5 warmup), exit-clean; drift check -0.02 ms; fresh/shared merge verified by fiemap shared-extent flags"
  scope: "One Linux 7.1.0-debplus.1 host, root btrfs (compress=zstd:3, ssd, discard=async, ~99% full), loadavg ~50 with SCHED_FIFO-pinned hyperfine; single destination per call; 4 MiB whole-extent pair shape"
  relocation: "2026-11-03: esame.c compiles clean (cc -O2 -Wall -Wextra); rekon rkt check --okf passes at the new path; esame.c, bench.sh, summarize.py and results/ byte-identical to the bolderfs original"
---

# Extent-same ioctl hyperfine baseline

> **Comparison-effort scope correction, 2026-11-06:** There is no intent to
> perform deduplication in the comparison work; `FIDEDUPERANGE` was introduced
> there by misunderstanding. This independently commissioned historical benchmark
> and its measurements remain as evidence, not a plan for comparison features.

Measures the userspace cost of `FIDEDUPERANGE` — the file-extent-same ioctl
(`FILE_EXTENT_SAME` historically on btrfs, modern generic uapi). Housed in
diff-dirs because it measures the **dedupe side of the same btrfs CoW/reflink
family** as this repository's transfer path: the
[`ReflinkRequired` copy policy](/transfer/sync/README.md#mirror) makes
reconciled payloads whole-file `FICLONE` clones, while `FIDEDUPERANGE` merges
already-written identical extents after the fact. If a consumer ever dedupes
already-copied targets instead of — or after — reflink-copying them, per-call
cost bounds how granular those calls can be. The library's own
[measured sync campaigns](/design/performance/sync0.sol61x.md) compare Copy vs
Required-reflink end to end; this bench isolates the kernel mechanism beneath
both.

Commissioned as "build a hyperfine baseline to test the cost of
file_Extend_same ioctl"; `file_Extend_same` read as `FILE_EXTENT_SAME` /
`FIDEDUPERANGE`.

## Relocation provenance

Originally commissioned, built, and measured in bolderfs to ground the
["deduplicate receives"](file:///home/rektide/src/bolderfs/design/architecture/architecture0.gpt6a.md)
responsibility from that architecture guide (§7, Akri boundary: choosing a
Btrfs parent / deduplicating receives is Bolderfs's job). Relocated to
`perf/extent-same-bench/` on 2026-11-03 as its **primary home**:
mechanism-level reflink-family research belongs with the reflink library. The
[bolderfs original](file:///home/rektide/src/bolderfs/experiments/extent-same-bench/)
and its history remain untouched at their revision; `esame.c`, `bench.sh`,
`summarize.py` and every file under `results/` are byte-identical copies.
Cross-reference updates in bolderfs happen separately after a fit review.

## Kernel/ABI note

Kernel `7.1.0-debplus.1`. Its uapi
(`/usr/src/linux-headers-7.1.0-debplus.1`, matching `/usr/include/linux/fs.h`)
has **no `src_fd` field** in `struct file_dedupe_range`: the ioctl fd *is*
the source; the single destination arrives as `info[0].dest_fd`. `esame.c`
follows that layout.

## Files

| File | Role |
| --- | --- |
| [`esame.c`](esame.c) | helper: `setup` (pools), `run` (timed consumer), `fiemap` (sharing proof) |
| [`bench.sh`](bench.sh) | builds pools, smoke-tests, drives hyperfine, summarizes, schedules cleanup |
| [`summarize.py`](summarize.py) | median-based per-call table from `results/results.json` |
| [`results/`](results) | `results.json`, `results.md` (hyperfine exports), `summary.txt` |

Run: `sh bench.sh` (or `sh bench.sh /path/on/btrfs`). Pool data must live on
btrfs (`FIDEDUPERANGE` is btrfs-backed here); `/tmp` on this host is tmpfs,
so the default data root is `/var/tmp/extent-same-bench` (~4 GiB, rebuilt
every run, single-use). Needs `cc`, `hyperfine`, `python3`; passwordless
`sudo` is optional — when present the whole hyperfine run is wrapped in
`chrt -f 50 taskset -c 14` so children inherit SCHED_FIFO (this host idles
at loadavg ≫ nproc).

## Cleanup

Per the [experiments cleanup convention inherited from
bolderfs](file:///home/rektide/src/bolderfs/experiments/README.md#cleanup),
`bench.sh` schedules a transient user timer (`esame-cleanup-<escaped-root>.timer`,
6 h `OnUnitActiveSec`) that removes the data root. A rerun within 6 h keeps
the existing timer; roots outside `/var/tmp` or `/tmp/opencode` are never
auto-removed. Manual equivalent: `rm -rf /var/tmp/extent-same-bench`.

## Scenarios

Files are 4 MiB (1024×4 KiB blocks); ioctl scenarios consume 2 pairs per
invocation, so every k-series scenario moves the same 8 MiB and the series
isolates the fixed per-call overhead:

- `fresh` — identical, unshared extents: real merge work (extent split +
  backref update per call)
- `shared` — pre-deduped by a setup-time whole-file call: repeat-scan cost
- `differ` — every dest block differs: compare-and-refuse path
- `open` / `open-final` — process + open/close only (baseline / drift check)

## Results (2026-11-02, medians of 20 runs)

| scenario | median ms | calls | µs/call | net MiB/s |
| --- | ---: | ---: | ---: | ---: |
| open (no ioctl) | 0.48 | — | 0.0 | 0.0 |
| fresh k=1 (2048×4KiB) | 37.38 | 2048 | 18.0 | 216.8 |
| fresh k=16 (128×64KiB) | 4.72 | 128 | 33.1 | 1888.1 |
| fresh k=128 (16×512KiB) | 3.03 | 16 | 159.1 | 3143.5 |
| fresh all (2×4MiB) | 2.52 | 2 | 1021.5 | 3915.7 |
| shared k=1 (2048×4KiB) | 39.17 | 2048 | 18.9 | 206.8 |
| shared all (2×4MiB) | 2.40 | 2 | 959.2 | 4170.0 |
| differ k=1 (2048×4KiB) | 3.81 | 2048 | 1.6 | 2400.4 |
| differ all (2×4MiB) | 0.55 | 2 | 35.7 | n/a\* |
| open-final (drift check) | 0.46 | — | 0.0 | 0.0 |

\* refusal does (almost) no data work; a bytes/s figure is meaningless.

Drift check: open-final − open = −0.02 ms (stable floor).

**Reading:**

- **~1.6 µs/call refusal floor (hot cache).** Mismatch is detected by
  `vfs_dedupe_file_range_compare` — a folio `memcmp` of both ranges
  through the page cache (`fs/remap_range.c`), not a checksum fast path;
  the floor is low because the bench kept pages cache-hot, so a cold
  wrong-pair probe pays real reads. Bounds and receipts (1 GiB
  per-request clamp, btrfs 16 MiB internal chunking, per-destination
  continuation, `bytes_deduped` interpretation) are resolved against the
  local 7.3 tree in
  [fact-execution0-syn0](/design/observation/fact-execution0-syn0.glm53max.md);
  the original "checksum rejection, no data read" reading here was wrong
  and is corrected on relocation.
- **~17–19 µs fixed cost per merging call.** Deduping 4 KiB ranges one call
  at a time runs at only ~217 MiB/s; the same bytes as one whole-file call
  sustain ~3.9 GiB/s. Cost model: `t ≈ 18 µs × calls + 0.26 ms/MiB`
  (k=1 vs whole-file derivation: 17.0 µs/call fixed; 4 MiB whole-file
  merge ≈ 1.0 ms).
- **Repeat dedupe is not free.** Re-deduping already-shared extents costs
  the same ~19 µs/call as the first merge (btrfs still walks/splits and
  rewrites backrefs), so idempotent re-runs over the same range pay full
  price at 4 KiB granularity.
- **Sizing guidance:** batch per-call ranges as large as identical runs
  allow; per-call fixed cost dominates below ~256 KiB ranges.

## Caveats

- Shared workstation (loadavg ≈ 50 on 16 CPUs): hyperfine ran RT-pinned;
  medians reported. Min columns in `results/summary.txt` show the clean
  floor is close to the medians.
- Root btrfs is `compress=zstd:3`, `ssd`, `discard=async`, ~99 % full;
  pool data is PRNG (incompressible) so extents stay uncompressed.
- No fsync in the timed path: merges commit async, matching how a
  receive-side dedupe pass would issue calls (flush cost lands later).
- Single destination per call (`dest_count=1`); one file pair shape
  (whole-file single extent per side at 4 MiB).
