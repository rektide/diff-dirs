---
type: Reference
title: Capturing kernel-side accounting for diff-dirs measurements
description: Which layer of the Linux accounting stack answers which timing question, from wait4 rusage and procfs through strace, perf and BPF, with unprivileged page-cache shaping via posix_fadvise.
resource: /design/performance/kernel-accounting0.glm53max.md
status: draft
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61db1e41ffe6iC2LUKA5tNSqr"
    title: Parent surveys accounting layers while grounding the dedupe/FIEMAP questions and commissions the measurement waves
  - resource: /perf/README.md
    title: Existing syscall-audit recipes, traced-runs-are-not-timing rule and campaign discipline
  - resource: "https://man7.org/linux/man-pages/man2/ioctl_fideduperange.2.html"
    title: FIDEDUPERANGE contract, alignment and silent length clamps
  - resource: "https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/remap_range.c"
    title: vfs_dedupe_file_range_one and the generic folio memcmp compare path, consulted November 2
  - resource: "https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/btrfs/reflink.c"
    title: btrfs_remap_file_range prep writeback, extent-same chunking and the clone machinery
verification:
  method: Kernel-source and manual reading plus existing harness code; no privileged tooling was run for this document
  scope: Reference for future campaigns; every tool below is named with its privilege needs and honesty limits
---

# Purpose

The harness already separates setup, operation and verification timing and keeps
[descriptive paired spreads](/perf/README.md). This map answers the next question:
when a number moves, **what did the kernel spend time on** — and which tool can say
so without poisoning the measurement. Rules that apply to every layer: never overlap
measurements with builds; state page-cache warmth; retain raw rows; a traced run is
never timing evidence.

## Layer map

| Layer | Tools | Tells us | Cannot tell us | Privileges |
| --- | --- | --- | --- | --- |
| Process | `wait4` rusage, `/proc/<pid>/io`, `/proc/pressure/io`, `/proc/vmstat`, `iostat -x` | child CPU, true storage bytes (vs page cache), IO pressure, faults, device saturation | attribution inside the process | none |
| Per-thread | `/proc/self/task/<tid>/stat` sampled before/after | per-worker user/system ticks, faults (rayon index→tid captured at pool build) | sub-tick work; ticks are coarse (~4–10 ms) | none |
| Syscall | `strace -c`, `strace -yy -e`, `perf trace` | per-syscall call/error counts; fd-level open/read/ioctl truth | honest durations (ptrace skews) | none for attach-to-child |
| Sampling | `perf stat`, `perf record -g` | context switches, fault/block events, statistical CPU flamegraphs | per-filesystem-op truth | `perf_event_paranoid` |
| Tracing | `bpftrace` kprobes/tracepoints, BCC `biolatency`/`bitesize`, `funclatency` | latency histograms on `btrfs_clone`, `btrfs_remap_file_range`, fiemap paths; block IO distributions | unprivileged use | root |
| Cache shaping | `posix_fadvise(POSIX_FADV_DONTNEED)` + `mincore()` verify | unprivileged warm→cold transitions for read-cost questions | dropping *all* caches; still advisory | none |

## Question-to-tool recipes

- **"Is the dedupe compare IO-bound?"** — `/proc/<pid>/io` `read_bytes` deltas plus
  `iostat -x` on a warm run vs an `fadvise`-evicted cold run of the same fixture.
  The v7.1 compare path is a plain folio `memcmp` with no already-shared shortcut
  ([remap_range.c](https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/remap_range.c)),
  so cold cost is real reads of both sides.
- **"Is FICLONE/dedupe paying writeback?"** — the shared prep flushes the source
  inode and waits ordered extents on both files
  ([reflink.c](https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/btrfs/reflink.c)).
  `funclatency`-style kprobe histograms on `btrfs_fdatawrite_range` /
  `filemap_write_and_wait_range` separate flush time from remap time; without root,
  compare dirty-file vs clean-file fixture pairs in the campaign instead.
- **"How much walk time is metadata syscalls?"** — `strace -c` for counts (the
  [README audit](/perf/README.md) pattern), counts × per-class phase-counter
  durations for time; never strace's own time column.
- **"Are workers actually busy?"** — per-thread `/proc` tick deltas over the run,
  plus the pool-occupancy waves' own instrumented job accounting.

## Page-cache shaping without root

`posix_fadvise(fd, POSIX_FADV_DONTNEED)` on both sides after fixture setup evicts
clean pages; `sync` the file first, then verify with `mincore()` or a
`/proc/meminfo` `Cached` delta and re-issue if needed. Label such runs **cold-ish**,
not cold: they are not `drop_caches`. The harness today makes no cold claims, and
these runs must stay outside the ordinary paired timing matrix.

## Userspace instrumentation is not kernel accounting

`tracing`/`tracing-chrome` output (or any phase-counter emission) describes
userspace spans only; it is a view of our own code, not the kernel's side of a
syscall. Kernel-side truth comes from the layers above. Keep measurement builds and
traced builds separate binaries, as the harness already does for diagnostics.

## Machines and mounts

Record `uname -r` and `findmnt -T <root>` options with every campaign. Current
ground: kernel `7.1.0-debplus.1`; the checkout filesystem is btrfs with
`compress=zstd:3` (compression changes FIEMAP soundness and read costs);
`/mnt/alchemical` is an uncompressed btrfs mount deliberately kept compression-free
for microbench comparability. Loop-mounted fixtures (a separate test-rig effort) are
for correctness tests, not microbenchmarks.
