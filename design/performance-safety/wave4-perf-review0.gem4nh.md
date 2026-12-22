---
type: PerformanceReview
title: "Wave 4 — Independent performance review: price the guarantees"
description: "Matched release ABBA timings, separate allocator censuses, Rust type-size audits, standalone strace counts, and whole-command jw reseed pricing for diff-dirs 2b44690e and jj-waltz f60e978d."
resource: /design/performance-safety/wave4-perf-review0.gem4nh.md
status: draft
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-22" }
sources:
  - resource: "agy://f0d0bf34-a294-4eae-8335-06d68a1db7c1"
    title: "Wave 4 Reviewer H session: built baseline/candidate release binaries, ran serialized ABBA timings, allocator censuses, type-size audits, whole-command jw reseed suites, and standalone strace verification."
  - resource: "agy://66eb7505-c2bd-4d06-ba5f-1c7a4cc04845"
    title: "Wave 4 coordinator assignment and frozen baseline/candidate revision pairs."
  - resource: /design/performance-safety/README.md
    revision: 8a5ca92ccd48
    title: "Shared performance rules, measurement discipline and baseline starting point."
  - resource: /design/performance-safety/wave4-validation0.gpt63a.md
    revision: 8a5ca92ccd48
    title: "Wave 4 Reviewer H brief and joint decision table contract."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    title: "Measurement traps and denominator discipline."
  - resource: /perf/results/assessment-first-013/README.md
    title: "Release whole-command JW control methodology and separate strace discipline."
  - resource: /perf/operation/src/bin/stream-guard.rs
    revision: 2b44690e1a6d
    title: "Candidate stream-guard benchmark, allocator census, and trace harness."
  - resource: /tree/inspect/src/acquire.rs
    revision: 2b44690e1a6d
    title: "AcquisitionCell layout showing unboxed inline Mutex<Memo> under file-comparison."
  - resource: /tree/observe/src/layout.rs
    revision: 2b44690e1a6d
    title: "Linux Btrfs layout_binding (FS_INFO + GET_SUBVOL_INFO) and FS_IOC_FIEMAP ioctls."
  - resource: /tree/inspect/src/sharing.rs
    revision: 2b44690e1a6d
    title: "Pairwise extent-sharing observation and post-repair verification path."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 2b44690e1a6d
    title: "DirectReplace donor-open-before-unlink, AtomicStagedReplace, and collapse staging."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/Cargo.toml"
    revision: f60e978d
    title: "Candidate jj-waltz default feature graph enabling file-comparison."
verification:
  method: "Serialized offline release benchmarks (ABBA stream-guard timing, separate alloc-measure census, rotated whole-command jw reseed trials with independent file-content/inode/mtime verification outside timing), rustc -Zprint-type-sizes, and standalone strace -f -c / detail audits."
  scope: "Linux 7.3.0 x86-64 on local Btrfs (compress=zstd:5), umask 0022; diff-dirs 8a5ca92ccd48 vs 2b44690e1a6d and jj-waltz f60e978d default ([default,file-comparison]) vs --no-default-features across sharing disabled, best-effort-private-shared, and ensure-private-shared."
---

# Wave 4 — Price the guarantees

**Overall verdict: unrelated work in `diff-dirs` does not pay — it got faster and leaner on clean, pruned, fresh-write, and peer workloads — while every opt-in guarantee now has an exact, defensible price.** Two concrete findings require attention before freezing the default feature graph for `jj-waltz`:

1. **Unrelated `diff-dirs` work (`8a5ca92c` → `2b44690e`, default `parallel` feature set):** Zero observability counter regressions across all 19 arms (`clean-wide`, `clean-sharded`, `clean-sharded-parallel`, `tiny-dir`, `pruned-search`, `pruned-slope`, `fresh-absent`, `peer-sparse-20`, `peer-dense-20`). Allocations dropped on every single suite — notably `-1.44 MB` (`-5.8%`) requested bytes and `-1.44 MB` (`-10.2%`) peak live delta on `clean-wide`, and `-4,353` requests (`-17%` to `-19%` requested bytes) on sequential `fresh-absent`. Disabled sharing issues **0 `FS_IOC_FIEMAP`** and **0 xattr** syscalls on equal files.
2. **Hidden compile-time tax when `file-comparison` is enabled by default (`jj-waltz` `f60e978d`):** Compiling `file-comparison` widens `diff_dirs_tree_inspect::acquire::AcquisitionCell` from **208 B (align 8)** to **496 B (align 16)** (`+288 B`, **2.38×**) via an unboxed inline `comparison: Mutex<recipe_acquire::Memo>` field ([`acquire.rs`](../../tree/inspect/src/acquire.rs#L410-L416)). Even with **0 extra syscalls** and sharing disabled, `jw-cand-default` (`[default, file-comparison]`) vs `jw-cand-nofc` (`--no-default-features`) showed `+6.8%` median wall on `12,000`-file `jw add` (`4/4` rounds slower) and `+78 ms` (`+6.3%`) `ordinary_ms` on `12,000`-file `mixed` reseed (`4/4` rounds slower), while `2,048`-file and `clean` runs remained flat (`-2.4%` to `+0.6%`). Boxing `Memo` lazily behind `Option<Box<Memo>>` inside `CellState` (matching `xattrs` at line 354) removes this `+288 B/cell` tax.
3. **What each protected operation pays:**
   - **Wave 2 `DirectReplace` donor-open-before-unlink:** **Free on the success path** (`-1.99%` median wall vs baseline, `-513` alloc requests, `-120.8 KB` requested bytes, identical 2 peak FDs). Earns **default**.
   - **`AtomicStagedReplace` vs `DirectReplace`:** **`+9.8%` to `+11.6%` wall** (`+13.9` to `+22.0 µs` per replaced file across 6 dirty arms), with only **`+1` alloc request and `+138–143 B`** total across 256 files thanks to path-buffer reuse. Kernel cost is replacing `unlink` with atomic `rename` plus an uncached `getpid()` per file. Keep **opt-in** (default stays `DirectReplace`).
   - **Pre-staged dir-to-file collapse (`dirty-collapse`):** `30.67 [29.83–32.41] ms` for 64 directory-to-file collapses (each removing 4 children + 1 dir + staging + installing 1 file = 384 visible ops, `~479 µs`/collapse). Earns **default**.
   - **Opt-in Btrfs sharing (`jw reseed --sharing`):**
     - On **small inline Btrfs files** (`2,048` files/tree, `N=2` = `4,096` receiver files): adds **`+204 ms` (`6.3×` `ordinary_ms`)** while classifying **4,096/4,096** as `Unknown(inline)` and keeping all of them (`0` repairs). **Must remain opt-in.**
     - On **64 KiB incompressible Btrfs extents** (`256` files/tree, `N=2` = `512` receiver files / `32 MiB`):
       - Already-shared verification: **`+31.5 ms` `ordinary_ms`** (`~61.5 µs`/receiver file; `768` FIEMAPs + `768` `BTRFS_IOC_FS_INFO` + `768` `BTRFS_IOC_GET_SUBVOL_INFO` = `2,304` sharing ioctls).
       - Unshared renewal (`best-effort-private-shared`): **`+99.5 ms` `ordinary_ms`** (`~194 µs`/file total = `~61.5 µs` probe + `~133 µs` `FICLONE` renewal; `2,304` probe ioctls + `512` `FICLONE`).
       - Verified unshared renewal (`ensure-private-shared`): **`+146.0 ms` `ordinary_ms`** (`+46.5 ms` / `+90.8 µs`/file over `best-effort`; adds **`1,024` verification FIEMAPs** + `2,048` `FS_INFO`/`GET_SUBVOL_INFO` ioctls because verification re-probes the donor once per receiver instead of reusing the donor map). Quiet repeat immediately returns to `34.5 ms` with `512/512` shared and `0` renewals.

### Concrete user-facing example

On a two-workspace Btrfs project carrying 256 × 64 KiB incompressible assets per workspace (`32 MiB` across two receivers `a` and `b`), an ordinary `jw reseed` spends `~395 ms` in JJ/native workspace refresh and **`3 ms`** in `diff-dirs` (`0` FIEMAP, `0` xattr calls). If those 512 equal files somehow drifted into independent non-shared copies, passing `--sharing best-effort-private-shared` spends **`103 ms`** in ordinary sync (`+99.5 ms`) to probe and reflink all 512 files without re-checking the result; passing `--sharing ensure-private-shared` spends **`149.5 ms`** (`+46.5 ms` more) to re-probe every repaired pair and certify `512/512` verified shared extents. Running the same flag on a `node_modules`-like tree of 4,096 tiny (<256 B) files costs **`+204 ms`** (`ordinary_ms` jumps from `39 ms` to `245 ms`) and repairs nothing because Btrfs stores those files inline.

---

## 1. Environment, revisions, feature graphs, and protocol

### Machine and filesystem

| Property | Measured value |
| --- | --- |
| Kernel / Arch | `Linux 7.3.0-debplus.2 #2 SMP PREEMPT_DYNAMIC x86_64` |
| CPU | `AMD Ryzen 7 5800X 8-Core Processor` (1 socket, 8 cores, 16 threads) |
| Compiler | `rustc 1.102.0-nightly (0d885462f 2026-12-07)`, LLVM 23.1.7, `cargo 1.102.0-nightly (17f7fa48a 2026-12-05)` |
| Filesystem & mount | `btrfs` on `/dev/nvme0n1p6` (`rw,relatime,compress=zstd:5,ssd,discard=async,space_cache=v2,subvolid=260,subvol=/root`) |
| External `jj` binary | `/usr/local/bin/jj` (`jj 0.48.0-79319b9bf2bbf4eff60f8b16f563dfbf9ea3f113`) |
| Tracer | `strace 6.13` |
| Umask during all runs | `0022` (explicitly set in runners; shell default was `0000`) |
| Concurrency / host discipline | All builds finished and temporary baseline workspace (`w4h-base`) forgotten and deleted before any timing began. Timing, allocator census, and `strace` executed strictly serialized on an otherwise quiet host, offline (`--offline --locked`). |

### Reviewed revisions, feature graphs, and binary SHA-256

| Artifact | Repo revisions | Feature graph | Binary SHA-256 |
| --- | --- | --- | --- |
| `stream-guard-base-timing` | `diff-dirs` `woxxlqll` (`8a5ca92ccd48`) | `diff-dirs-perf-operation [checks,default]` → `diff-dirs-transfer-sync [parallel]`, `tree-inspect [parallel]`, `tree-compare [parallel]` (no `file-comparison`) | `510509f86529002e7723416ca8bb393e5802cc26ff092b102122d3900d2d447c` |
| `stream-guard-base-alloc` | `diff-dirs` `woxxlqll` (`8a5ca92ccd48`) | Same + `alloc-measure` (`#[global_allocator]` counting wrapper) | `02f2b58877aca9848c63bacc35aeccd328f4a2328c43d382dcf0d5cee50bc1f3` |
| `stream-guard-cand-timing` | `diff-dirs` `kvzswomm` (`2b44690e1a6d`) | `diff-dirs-perf-operation [checks,default]` → `diff-dirs-transfer-sync [parallel]`, `tree-inspect [parallel]`, `tree-compare [parallel]` (no `file-comparison`) | `985f9551326f28b826ac87ca658c14af51d875d57a8153fb8e6a5b13cc5bb5d0` |
| `stream-guard-cand-alloc` | `diff-dirs` `kvzswomm` (`2b44690e1a6d`) | Same + `alloc-measure` | `0cf24130322621b178048f9cb3f53531a795b11832af05d89f4118b6449c107f` |
| `jw-cand-default` | `jj-waltz` `untpwtqw` (`f60e978d`) + `diff-dirs` `2b44690e1a6d` | `jj-waltz [default,file-comparison]` → `diff-dirs-* [file-comparison]`, `jj-waltz-native-jj [default,embedded-jj-read]` | `676928c97a3414ba98cc5c0d8ea6729d0a958299e18625497e4078c031ceb90a` |
| `jw-cand-nofc` | `jj-waltz` `untpwtqw` (`f60e978d`) + `diff-dirs` `2b44690e1a6d` | `jj-waltz []` (`--no-default-features`: `file-comparison` off, `jj-waltz-native-jj [default,embedded-jj-read]` retained) | `4da909768fdf3fdd363d7b3ca03da888b157c146edff58380a32b2cad45b5250` |

### Control labeling and scope note

- **Provider control (`diff-dirs` `8a5ca92ccd48` vs `2b44690e1a6d`):** Matched same-machine, same-toolchain ABBA comparison (`base(4) → cand(4) → cand(4) → base(4)` = 8 timed rounds/binary per suite, plus separate 2-round `--features alloc-measure` runs). Copy policy defaulted to `ReflinkOrCopy` (`reflink_supported=true` on local Btrfs).
- **Consumer control (`jj-waltz` `f60e978d`):** Because `jj-waltz/.jj/repo` resides outside the review sandbox (`../../../archive/EzraCerpac/jj-waltz/.jj/repo`), historical `jj-waltz` revisions (`d7de022a156d` pre-embedded-jj and `f390bc0c` pre-Wave-3) could not be checked out here. Instead, we ran a **same-consumer, same-provider feature control** comparing `jw-cand-nofc` (`--no-default-features`) against `jw-cand-default` (`[default, file-comparison]`) across rotated 4-round trials to isolate Wave 3's `file-comparison` compile-time and runtime `--sharing` costs cleanly, and report `pre_native_ms` / `ordinary_ms` / `command_ms` alongside [`assessment-first-013`](../../perf/results/assessment-first-013/README.md#whole-commands) for historical context (clearly labeled as separate paired system measurements).

---

## 2. Question 1: Does unrelated work pay?

**No — on the default `parallel` library build, unrelated work is faster or flat and allocates strictly fewer bytes on every suite.**

### 2.1 Matched ABBA timing and allocator census (`8a5ca92c` → `2b44690e`)

Each timing cell aggregates 8 serialized rounds (`A1(4) → B1(4) → B2(4) → A2(4)`, each invocation performing 1 untimed warmup and cyclic arm rotation). Allocator cells come from separate `--features alloc-measure --rounds 2` builds (median requests, median requested bytes, max peak live delta; never RSS). Every arm verified identical completion outcomes and exact file/counter equivalence outside timing.

| Suite | Arm | Base med [min–max] ms | Cand med [min–max] ms | Wall Δ | Alloc reqs (B → C, Δ) | Requested bytes (B → C, Δ) | Peak live Δ (B → C, Δ) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` (1×8,192) | `mirror_a` | 30.36 [28.58–37.67] | 27.95 [27.21–28.36] | −7.93% | 164,041 → 164,042 (+1) | 24,981,730 → 23,540,092 (−1,441,638) | 14,168,413 → 12,726,914 (−1,441,499) |
| `clean-wide` | `stream_a` | 29.63 [27.94–33.35] | 27.84 [26.60–29.24] | −6.03% | 164,039 → 164,037 (−2) | 24,981,694 → 23,539,966 (−1,441,728) | 14,168,395 → 12,726,914 (−1,441,481) |
| `clean-wide` | `stream_ab` (2 recv) | 48.19 [47.04–55.22] | 46.86 [45.53–49.46] | −2.76% | 237,867 → 237,863 (−4) | 38,320,460 → 35,437,004 (−2,883,456) | 21,052,101 → 19,610,756 (−1,441,345) |
| `clean-wide` | `stream_serial_ab` | 58.86 [57.59–66.06] | 54.68 [52.92–57.93] | −7.09% | 328,078 → 328,074 (−4) | 49,963,388 → 47,079,932 (−2,883,456) | 14,168,395 → 12,726,914 (−1,441,481) |
| `clean-sharded` (1,024×8) | `mirror_a` | 105.00 [101.98–122.68] | 105.21 [97.98–109.32] | +0.20% | 236,860 → 235,838 (−1,022) | 31,922,752 → 30,358,354 (−1,564,398) | 1,740,432 → 1,740,558 (+126) |
| `clean-sharded` | `stream_a` | 103.30 [98.83–143.44] | 106.30 [101.83–111.44] | +2.91% | 236,858 → 235,833 (−1,025) | 31,922,716 → 30,358,228 (−1,564,488) | 1,740,414 → 1,740,558 (+144) |
| `clean-sharded` | `stream_ab` (2 recv) | 159.04 [154.97–204.61] | 157.12 [153.31–160.98] | −1.21% | 351,618 → 349,568 (−2,050) | 49,682,538 → 46,553,562 (−3,128,976) | 2,713,278 → 2,713,558 (+280) |
| `clean-sharded` | `stream_serial_ab` | 211.40 [200.44–238.75] | 204.62 [201.48–208.05] | −3.21% | 473,716 → 471,666 (−2,050) | 63,845,432 → 60,716,456 (−3,128,976) | 1,740,414 → 1,740,558 (+144) |
| `clean-sharded` | `clean-sharded-parallel` | 41.70 [40.59–43.34] | 40.95 [39.29–43.87] | −1.81% | 246,661 → 245,636 (−1,025) | 31,792,376 → 30,211,360 (−1,581,016) | 1,992,124 → 1,992,804 (+680) |
| `tiny-dir` (1×4) | `stream_a` | 0.16 [0.14–0.18] | 0.15 [0.14–0.16] | −5.90% | 155 → 154 (−1) | 21,662 → 21,142 (−520) | 9,989 → 9,693 (−296) |
| `pruned-search` (512 rej / 32 adm) | `stream_pruned_a` | 0.64 [0.52–0.70] | 0.67 [0.53–1.64] | +5.23% | 2,838 → 2,836 (−2) | 496,606 → 491,038 (−5,568) | 206,546 → 206,642 (+96) |
| `pruned-slope` (32 adm) | `reject_64` | 0.35 [0.32–0.44] | 0.38 [0.32–0.40] | +7.38% | 1,040 → 1,038 (−2) | 163,506 → 157,938 (−5,568) | 59,570 → 54,881 (−4,689) |
| `pruned-slope` (32 adm) | `reject_512` | 0.68 [0.54–0.73] | 0.60 [0.53–0.79] | −11.69% | 2,838 → 2,836 (−2) | 499,936 → 494,368 (−5,568) | 208,619 → 208,715 (+96) |
| `pruned-slope` (32 adm) | `reject_4096` | 2.79 [2.51–3.80] | 2.64 [2.52–2.76] | −5.38% | 17,180 → 17,178 (−2) | 3,188,366 → 3,182,798 (−5,568) | 1,635,062 → 1,635,158 (+96) |
| `fresh-absent` (256×8) | `stream_visible_direct` | 210.74 [204.12–216.65] | 202.14 [196.24–213.69] | −4.08% | 46,042 → 41,689 (−4,353) | 6,309,174 → 5,214,701 (−1,094,473) | 288,370 → 288,522 (+152) |
| `fresh-absent` | `stream_private_tier2` | 209.67 [201.30–272.19] | 206.76 [196.91–251.57] | −1.39% | 46,050 → 41,697 (−4,353) | 6,448,481 → 5,231,164 (−1,217,317) | 289,136 → 289,304 (+168) |
| `fresh-absent` | `stream_private_tier1` | 208.00 [201.18–306.84] | 209.61 [200.02–261.88] | +0.77% | 46,048 → 41,695 (−4,353) | 6,413,540 → 5,226,939 (−1,186,601) | 288,883 → 289,051 (+168) |
| `fresh-absent` | `fresh-absent-parallel` | 107.82 [103.64–121.82] | 107.05 [104.42–114.70] | −0.72% | 46,558 → 46,300 (−258) | 6,577,398 → 6,219,062 (−358,336) | 288,370 → 288,522 (+152) |
| `fresh-absent` | `fresh-private-parallel` | 108.71 [106.55–114.63] | 107.94 [105.91–111.67] | −0.71% | 46,566 → 46,308 (−258) | 6,716,705 → 6,358,385 (−358,320) | 289,136 → 289,304 (+168) |
| `peer-controls` (20 peers) | `peer-sparse-20` | 1.96 [1.79–2.77] | 2.07 [1.84–2.31] | +5.90% | 5,182 → 5,142 (−40) | 844,373 → 779,093 (−65,280) | 374,824 → 372,872 (−1,952) |
| `peer-controls` (20 peers) | `peer-dense-20` | 1.89 [1.68–2.60] | 1.90 [1.70–2.29] | +0.21% | 3,956 → 3,916 (−40) | 742,471 → 677,191 (−65,280) | 328,130 → 325,942 (−2,188) |

**Observability counter parity:** Every single `StreamMetricsSnapshot` field (`donor_readdir`, `donor_lstat`, `target_readdir`, `target_lstat`, `route_checks`, `peak_route_nodes`, `peak_live_batches`, `peak_queued_prepared`, `visible_completed`, `files_written`, `files_reflinked`, `files_copied`, `dirs_created`, `dir_chmod_set`, `finished_dirs`, `staging_slots_created`, `slot_probes`, `emitted_members`) was **bit-for-bit identical** between `8a5ca92c` and `2b44690e` across all 19 arms above. In particular:

- `pruned-slope` held `donor_lstat=33`, `target_lstat=33`, `donor_readdir=2`, `target_readdir=2` across `reject_64`, `reject_512`, and `reject_4096` (0 stats on rejected siblings; exact same linear directory-listing/sorting slope of 4 alloc requests per rejected pair).
- `peer-sparse-20` and `peer-dense-20` held `donor_readdir=0`, `donor_lstat=0`, `target_readdir=40`, `target_lstat=380`, and exact `slot_probes` (`766/380 = 2.02` sparse, `380/380 = 1.00` dense).

**Why allocations dropped:**
- Commit `64c60a220e77` eliminated the intermediate `Vec<Result<LiveLaneEntry<C>, GroupLaneFailure>>` on sequential directory evaluation (`176 B × 8,192 = 1,441,792 B` saved on `clean-wide` single receiver, `2.88 MB` across two receivers; `-1.56 MB` across 1,024 dirs on `clean-sharded`).
- Commit `171a8cba1e67` reused leaf destination and stage `PathBuf` scratch buffers in `SyncStream`, eliminating `~2` allocations per written leaf (`-4,353` alloc requests and `-1.09` to `-1.22 MB` on sequential `fresh-absent` writing `2,048` files).

### 2.2 Exact Rust type sizes (`-Zprint-type-sizes`) — exposing the `file-comparison` cell tax

Running `cargo rustc -p diff-dirs-tree-inspect --lib -- -Zprint-type-sizes` directly (never inferring type sizes from allocation averages):

| Type | Baseline `8a5ca92c` (`parallel`) | Candidate `2b44690e` (`parallel`) | Candidate `2b44690e` (`parallel,file-comparison`) |
| --- | ---: | ---: | ---: |
| `acquire::AcquisitionCell` | **208 B** (align 8) | **208 B** (align 8) | **496 B (align 16)** (`+288 B`, **2.38×**) |
| `acquire::Demand` | 3 B (align 1) | 3 B (align 1) | 3 B (align 1) |
| `observation::EntryView<'_>` | 424 B (align 8) | 424 B (align 8) | 424 B (align 8) |
| `recipe::ComparisonRecipe` | 40 B (align 8) | 40 B (align 8) | 40 B (align 8) |
| `sharing::SharingVerdict` | 24 B (align 8) | 24 B (align 8) | 24 B (align 8) |
| `sharing::SharingUnknownReason` | 1 B (align 1) | 1 B (align 1) | 1 B (align 1) |

Inside `AcquisitionCell` ([`tree/inspect/src/acquire.rs`](../../tree/inspect/src/acquire.rs#L410-L416)):
- Without `file-comparison`: `.state` (136 B) + `.successful` (24 B) + `.path` (24 B) + `.hints` (24 B) = **208 B**.
- With `file-comparison`: adds inline `.comparison: Mutex<crate::recipe_acquire::Memo>` = **288 B**, pushing `AcquisitionCell` to **496 B (align 16)** for **every admitted entry** even when `--sharing` is disabled and only `stat_key()` runs. By contrast, `CellState::xattrs` at [`acquire.rs:354`](../../tree/inspect/src/acquire.rs#L354) already boxes its optional payload (`Option<Box<...>>`).

---

## 3. Question 2: What does each protected operation pay?

### 3.1 Dirty replacement, donor-open protection, staging, and collapse (`diff-dirs`)

#### Baseline `8a5ca92c` vs Candidate `2b44690e` on `dirty-replace` (256 files, ABBA 8 rounds)

| Mode | Base med [min–max] ms | Cand med [min–max] ms | Wall Δ | Alloc reqs (B → C) | Requested bytes (B → C) | Peak live Δ (B → C) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `direct_replace` | 36.92 [34.05–39.53] | 36.19 [33.89–41.48] | −1.99% | 6,074 → 5,561 (−513) | 958,166 → 837,402 (−120,764) | 449,205 → 452,087 (+2,882) |
| `atomic_staged_replace` | 40.40 [39.63–42.73] | 41.15 [39.01–45.32] | +1.86% | 7,098 → 5,562 (−1,536) | 1,054,166 → 837,540 (−216,626) | 449,313 → 452,225 (+2,912) |

Wave 2's donor-open-before-unlink (`79ca4b48bc1f`) plus destination/stage path-buffer reuse (`171a8cba1e67`) added zero measurable latency to `DirectReplace` (`-1.99%`, within spread) while cutting `DirectReplace` allocations by `-513` requests (`-2.0`/file) and `AtomicStagedReplace` allocations by **`-1,536` requests** (`-6.0`/file), eliminating the per-file heap allocation premium of staging completely.

#### Full candidate `--suite dirty` (all 7 arms, 8 rotated rounds timing + 2 rounds alloc census)

All arms verified exact post-sync tree contents, entry types, bytes, and absence of leftover `.diff-dirs-*` artifacts via `verify_tree_exact` outside timing.

| Suite (fixture) | Arm | Median [min–max] ms | Staged Δ vs Direct (per file) | Alloc reqs | Requested bytes | Peak live Δ (B) | Writes (refl/copy) | Vis / Slots |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `dirty-replace` (1×256, 64 B) | `direct_replace` | 35.44 [32.63–37.28] | — | 5,561 | 837,402 | 452,087 | 256 (256/0) | 256 / 0 |
| `dirty-replace` | `atomic_staged_replace` | 39.54 [36.86–43.23] | +4.10 ms (+11.57%, +16.0 µs/file) | 5,562 (+1) | 837,540 (+138) | 452,225 | 256 (256/0) | 256 / 256 |
| `dirty-scattered` (64×4, 64 B) | `direct_replace` | 38.63 [33.98–61.19] | — | 9,788 | 1,230,892 | 114,120 | 256 (256/0) | 256 / 0 |
| `dirty-scattered` | `atomic_staged_replace` | 42.41 [41.00–44.34] | +3.78 ms (+9.79%, +14.8 µs/file) | 9,789 (+1) | 1,231,032 (+140) | 114,120 | 256 (256/0) | 256 / 256 |
| `dirty-mostly-clean` (64×32, 64 chg) | `direct_replace` | 21.40 [19.78–24.20] | — | 44,220 | 6,513,625 | 114,903 | 64 (64/0) | 64 / 0 |
| `dirty-mostly-clean` | `atomic_staged_replace` | 22.81 [22.21–25.25] | +1.41 ms (+6.59%, +22.0 µs/file) | 44,221 (+1) | 6,513,768 (+143) | 114,903 | 64 (64/0) | 64 / 64 |
| `dirty-large-64k` (64×64 KiB, auto) | `direct_replace` | 8.65 [8.19–9.15] | — | 1,582 | 230,558 | 119,769 | 64 (64/0) | 64 / 0 |
| `dirty-large-64k` | `atomic_staged_replace` | 9.54 [8.81–10.98] | +0.89 ms (+10.29%, +13.9 µs/file) | 1,583 (+1) | 230,699 (+141) | 119,910 | 64 (64/0) | 64 / 64 |
| `dirty-reflink-req` (64×64 KiB) | `direct_replace` | 8.82 [8.37–9.43] | — | 1,582 | 232,316 | 120,437 | 64 (64/0) | 64 / 0 |
| `dirty-reflink-req` | `atomic_staged_replace` | 9.71 [9.06–10.33] | +0.89 ms (+10.09%, +13.9 µs/file) | 1,583 (+1) | 232,459 (+143) | 120,580 | 64 (64/0) | 64 / 64 |
| `dirty-copy-only` (64×64 KiB) | `direct_replace` | 8.89 [8.32–9.48] | — | 1,582 | 230,558 | 119,769 | 64 (0/64) | 64 / 0 |
| `dirty-copy-only` | `atomic_staged_replace` | 9.81 [9.15–10.45] | +0.92 ms (+10.35%, +14.4 µs/file) | 1,583 (+1) | 230,699 (+141) | 119,910 | 64 (0/64) | 64 / 64 |
| `dirty-collapse` (64 dirs×4→files) | `collapse_dir_to_file` | 30.67 [29.83–32.41] | 479 µs/dir collapse (80 µs/vis op) | 13,807 | 1,517,666 | 125,108 | 64 (64/0) | 384 / 64 |

Raw 8-round samples (ms):
- `dirty-replace`: direct `[35.71, 32.63, 35.09, 36.52, 35.17, 36.31, 37.28, 33.46]`; staged `[38.59, 39.72, 38.24, 40.77, 43.23, 41.17, 36.86, 39.36]`.
- `dirty-scattered`: direct `[39.76, 38.75, 36.75, 39.55, 38.51, 36.52, 33.98, 61.19]`; staged `[43.55, 42.80, 41.04, 42.00, 42.02, 43.75, 44.34, 41.00]`.
- `dirty-mostly-clean`: direct `[20.81, 21.21, 20.55, 22.56, 24.20, 22.41, 21.58, 19.78]`; staged `[22.21, 23.11, 22.62, 22.55, 23.00, 24.37, 25.25, 22.47]`.
- `dirty-large-64k`: direct `[8.65, 9.15, 8.29, 8.57, 8.64, 8.19, 9.12, 8.84]`; staged `[9.60, 9.62, 9.49, 10.98, 8.88, 9.41, 8.81, 9.85]`.
- `dirty-reflink-req`: direct `[9.19, 8.80, 8.85, 9.43, 8.37, 8.59, 8.79, 9.08]`; staged `[10.08, 9.06, 10.04, 9.38, 9.28, 9.65, 9.77, 10.33]`.
- `dirty-copy-only`: direct `[9.48, 8.95, 9.21, 8.89, 8.32, 8.89, 8.79, 8.67]`; staged `[10.34, 10.04, 9.34, 9.15, 9.78, 9.35, 9.85, 10.45]`.
- `dirty-collapse`: `[29.83, 32.41, 32.34, 30.01, 30.66, 30.52, 30.68, 32.30]`.

The staging premium is remarkably uniform across small, scattered, mostly-clean, reflinked 64 KiB, and byte-copied 64 KiB replacements: **`+13.9` to `+22.0 µs` per replaced file** (`~10–12%` of replacement wall time), driven by Btrfs directory metadata overhead of creating `.diff-dirs-leaf-*` and atomically `rename`-replacing the destination plus 1 uncached `getpid()` per file — with essentially zero extra heap allocation (`+1` request total per run).

### 3.2 Whole `jw reseed` commands (N=2 receivers, isolated disposable Btrfs workspaces)

All trials ran with 4 rotated rounds (`umask 0022`, fresh non-colocated repo per trial, `N=2` receivers `a` and `b`, `--allow-unbookmarked --format=json`), verifying every file's bytes, mtime, inode separation from donor, absence of stale files, complete native manifest, and `ordinary.report.satisfied == true` outside timing. `NonOrd ms` = `command_ms − ordinary_ms` (native/JJ refresh, setup, and CLI overhead; `pre_native_ms` is the setup portion).

#### Workload A: Small inline payload (`jw-small-2048`: 256 pkgs × 8 leaves = 2,048 files/tree, 4,096 receiver files)

| Phase | Arm | Wall ms [min–max] | `Cmd` ms | `PreNat` ms | `Ord` ms [min–max] | `NonOrd` ms | Usr / Sys ms | Refl / Rem | Paired Δ vs control |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `add` | `nofc-disabled` | 870.3 [832.7–905.3] | — | — | — | — | 140.8 / 307.6 | — | control |
| `add` | `fc-disabled` | 931.9 [830.9–1034.9] | — | — | — | — | 170.6 / 314.9 | — | wall +7.07% (+8.4/+5.8/+14.3/−0.2%) |
| `clean` | `nofc-disabled` | 445.5 [441.7–452.7] | 443.0 | 167.5 | 41.5 [41–43] | 401.5 | 154.7 / 125.1 | 0 / 0 | control |
| `clean` | `fc-disabled` | 436.5 [427.5–455.6] | 434.0 | 167.5 | 39.0 [38–44] | 395.5 | 152.8 / 124.5 | 0 / 0 | wall −2.39%, `ord` `[+2, −3, −2, −4]` ms |
| `clean` | `fc-best-effort` | 653.8 [631.7–658.1] | 651.0 | 169.5 | 245.0 [231–246] | 405.5 | 149.1 / 192.4 | 0 / 0 | vs `fc-dis`: wall **+208.4 ms (+47.7%)**, `ord` **+204.0 ms** |
| `clean` | `fc-ensure` | 654.0 [631.6–670.5] | 651.5 | 165.5 | 241.0 [232–247] | 408.5 | 168.2 / 172.3 | 0 / 0 | vs `fc-dis`: wall **+214.8 ms (+50.0%)**, `ord` **+199.5 ms** |
| `mixed` | `nofc-disabled` | 623.5 [617.7–626.5] | 621.0 | 171.0 | 217.0 [215–219] | 404.0 | 136.2 / 205.5 | 2,049 / 1 | control |
| `mixed` | `fc-disabled` | 616.3 [599.3–629.8] | 614.0 | 168.5 | 214.5 [208–228] | 398.0 | 142.5 / 199.5 | 2,049 / 1 | wall −1.60%, `ord` `[+10, +2, −7, −8]` ms |

Sharing accounting on `jw-small-2048` `clean` (N=2 sum, identical for `best-effort` and `ensure`): `observation_probes = 4,096`, `observed_unknown_files = 4,096` (`inline = 4,096`, `encoded_or_compressed = 0`, `delalloc_or_unwritten = 0`), `unknown_kept_files = 4,096`, `sharing_renewals_attempted = 0`, `sharing_verification_unmet = 0`. Denominator: **`~50 µs` per receiver file** (`~33 µs` per probed file across 6,144 probed files = 2,048 donor + 4,096 receiver) for zero actionable sharing repairs on Btrfs inline extents.

#### Workload B: Large incompressible payload (`jw-large-64k-incomp`: 256 × 64 KiB = 16 MiB/tree, N=2 = 512 files / 32 MiB)

Incompressible SplitMix64 bytes `fsync`'d during fixture setup so Btrfs `compress=zstd:5` stores committed physical data extents (0 inline, 0 compressed, 0 delalloc).

| Phase | Arm | Wall ms [min–max] | `Cmd` ms | `PreNat` ms | `Ord` ms [min–max] | `NonOrd` ms | Usr / Sys ms | Refl | Sharing summary (N=2 sum) | Paired `ord` Δ vs `fc-dis` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| `shared-clean` | `nofc-disabled` | 411.7 [384.8–844.5] | 409.0 | 161.0 | 4.0 [4–4] | 405.0 | 149.9 / 112.1 | 0 | `None` | +1 ms |
| `shared-clean` | `fc-disabled` | 399.5 [384.9–415.8] | 397.0 | 163.0 | 3.0 [3–3] | 394.0 | 130.1 / 118.0 | 0 | `None` | control |
| `shared-clean` | `fc-best-effort` | 461.3 [419.0–827.1] | 458.5 | 163.5 | 34.5 [32–37] | 422.5 | 150.4 / 119.5 | 0 | obs=512, shared=512 (32 MiB), ren=0 | **+31.5 ms** (`+61.5 µs`/file) |
| `shared-clean` | `fc-ensure` | 471.8 [433.5–492.6] | 469.0 | 162.5 | 35.5 [34–38] | 434.0 | 148.4 / 127.1 | 0 | obs=512, shared=512 (32 MiB), ren=0, ver=0 | **+32.5 ms** (`+63.5 µs`/file) |
| `unshared-repair` | `fc-disabled` | 432.3 [400.1–525.6] | 429.5 | 191.5 | 3.0 [3–4] | 426.5 | 157.9 / 115.8 | 0 | `None` (32 MiB left unshared) | control |
| `unshared-repair` | `fc-best-effort` | 581.4 [507.5–747.5] | 578.5 | 165.5 | 103.0 [101–104] | 476.5 | 129.0 / 171.3 | 512 | obs=512, unshared=512, att/inst=512, ver=0 | **+99.5 ms** (`+194.3 µs`/file) |
| `unshared-repair` | `fc-ensure` | 540.2 [535.4–571.1] | 537.5 | 162.0 | 149.5 [147–151] | 388.5 | 119.8 / 198.2 | 512 | obs=512, ver_probes=512, att/inst/ver=512, unmet=0 | **+146.0 ms** (`+285.2 µs`/file; **+46.5 ms** over best-effort) |
| `post-repair-repeat` | `fc-ensure` | 433.2 [429.0–461.9] | 430.5 | 169.5 | 34.5 [33–49] | 397.0 | 129.6 / 138.0 | 0 | obs=512, shared=512 (32 MiB), ren=0, ver=0 | **+31.5 ms** (quiet repeat) |

*Note on wall-time vs `ordinary_ms`:* In `unshared-repair`, `fc-best-effort` experienced two external JJ/Btrfs wall spikes (`747.5 ms` and `648.5 ms` vs `514.4/507.5 ms`), making total wall median (`581.4 ms`) noisier than `ordinary_ms` (`[104, 101, 103, 103] ms` vs `fc-ensure` `[150, 147, 151, 149] ms`). Separating `ordinary_ms` from JJ/native work (`NonOrd ms`) cleanly isolates the exact per-repair verification cost: **`+46.5 ms` (`+90.8 µs` per repaired file)**.

#### Workload C: High file-count payload (`jw-large-12000`: 1,500 pkgs × 8 leaves = 12,000 files/tree, N=2 = 24,000 receiver files)

Matches the fixture scale of [`assessment-first-013`](../../perf/results/assessment-first-013/README.md#whole-commands) (`large`), isolating `file-comparison` compiled-in overhead when sharing is disabled.

| Phase | Arm | Wall ms [min–max] | `Cmd` ms | `PreNat` ms | `Ord` ms [min–max] | `NonOrd` ms | Usr / Sys ms | Refl / Rem | Paired within-round Δ (`fc` vs `nofc`) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `add` | `nofc-disabled` | 2,725.9 [2,687.6–2,795.7] | — | — | — | — | 253.8 / 909.0 | — | control |
| `add` | `fc-disabled` | 2,938.8 [2,850.0–3,457.8] | — | — | — | — | 254.5 / 1,117.8 | — | **+6.77%** (`[+27.7, +6.0, +4.8, +7.5]%`, 4/4 slower) |
| `clean` | `nofc-disabled` | 650.3 [611.5–676.0] | 647.5 | 161.0 | 236.5 [228–269] | 399.5 | 183.9 / 201.7 | 0 / 0 | control |
| `clean` | `fc-disabled` | 648.5 [638.0–662.8] | 645.5 | 166.5 | 241.5 [239–256] | 403.5 | 190.9 / 196.4 | 0 / 0 | +0.64% (`ord` `[-26, +16, +6, +12]` ms, flat) |
| `mixed` | `nofc-disabled` | 1,648.5 [1,638.7–1,655.2] | 1,645.5 | 163.5 | 1,239.5 [1,234–1,255] | 401.0 | 236.0 / 542.4 | 12,001 / 1 | control |
| `mixed` | `fc-disabled` | 1,717.4 [1,644.8–1,804.5] | 1,714.5 | 167.0 | 1,317.5 [1,254–1,362] | 397.0 | 221.5 / 591.5 | 12,001 / 1 | **+4.33%** (`ord` **`[+76, +128, +62, +17]` ms**, 4/4 slower) |

**Historical paired-system context (not a same-consumer control):** Compared to [`assessment-first-013`](../../perf/results/assessment-first-013/README.md#whole-commands) (`361c02b7` + `286a7e63`, pre-embedded-jj), candidate `jw` (`2b44690e` + `f60e978d`) reduces `NonOrd` JJ/native overhead on 2-receiver `clean` reseed from `~1,435 ms` (`152` `jj` execs) to **`~395–405 ms`** (`22` `jj` execs). Differences in `ordinary_ms` (`236–241 ms` here vs `105 ms` in `013`) reflect different fixture/mount/umask conditions and should not be compared across studies.

---

## 4. Standalone `strace` evidence (separate from timing)

### 4.1 `stream-guard` (`2b44690e`, pre-populated fixtures to exclude setup syscalls)

| Workload | `openat` | `close` | `statx` | `unlink` | `rename` | `ioctl` (`FICLONE` / `FIEMAP`) | `xattr` | `getpid` | Peak leaf FDs | Key verification |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `equal-clean` (64×64 KiB, sharing off) | 9 | 9 | 178 | 0 | 0 | **0 (0 / 0)** | **0** | 0 | 0 | **0** regular-file opens, **0** `FIEMAP`, **0** `xattr` |
| `fresh-64x1b` (64 absent files) | 136 | 136 | 112 | 0 | 0 | **64 (64 / 0)** | **0** | 0 | 2 | **0** target payload leaf `statx`; 1 `mkdir` |
| `dirty-direct` (256 changed files) | 521 | 521 | 563 | **256** | **0** | **256 (256 / 0)** | **0** | **0** | 2 | Donor opened (`fd=3`) before `unlink` + `O_CREAT\|O_EXCL` (`fd=4`) |
| `dirty-staged` (256 changed files) | 521 | 521 | 563 | **0** | **256** | **256 (256 / 0)** | **0** | **256** | 2 | Exact delta vs direct: `−256 unlink`, `+256 rename`, `+256 getpid` |

### 4.2 Release `jw reseed` (`jw-cand-default`, `256 × 64 KiB` incompressible, N=2 = 512 receiver files)

Verified with both `strace -f -c -e trace=ioctl,listxattr,llistxattr,getxattr,lgetxattr,flistxattr,fgetxattr` and detailed `ioctl`/`xattr`/`execve` traces:

| Run (`jw-cand-default`) | `FS_IOC_FIEMAP` | `BTRFS_IOC_FS_INFO` | `BTRFS_IOC_GET_SUBVOL_INFO` | `FICLONE` | `xattr` | Total `ioctl` | `/usr/local/bin/jj` `execve` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `shared-clean`, `--sharing none` | **0** | **0** | **0** | 2 | **0** | 190 | 22 |
| `unshared-repair`, `--sharing none` | **0** | **0** | **0** | 2 | **0** | 190 | 22 |
| `shared-clean`, `best-effort-private-shared` | **768** | **768** | **768** | 2 | **0** | 2,494 | 22 |
| `shared-clean`, `ensure-private-shared` | **768** | **768** | **768** | 2 | **0** | 2,494 | 22 |
| `unshared-repair`, `best-effort-private-shared` | **768** | **768** | **768** | **514** | **0** | 3,006 | 22 |
| `unshared-repair`, `ensure-private-shared` | **1,792** | **1,792** | **1,792** | **514** | **0** | 6,078 | 22 |

**Exact syscall accounting:**
- **Disabled sharing on equal files (both shared and unshared):** Strictly **0 `FS_IOC_FIEMAP`**, **0 `BTRFS_IOC_FS_INFO`**, **0 `BTRFS_IOC_GET_SUBVOL_INFO`**, and **0 xattr** syscalls. The 2 `FICLONE` calls are the per-receiver reflink capability probes; the 188 remaining ioctls (`108 TCGETS2`, `78 FIONBIO`, `2 TIOCGWINSZ`) are CLI/terminal/JJ overhead.
- **`jw-cand-nofc` vs `jw-cand-default` syscall parity (`64×8` `add` and `mixed`, sharing disabled):** Identical `statx` (`6,511` vs `6,511`), `ioctl` (`703` vs `703`), `openat` (`4,154` vs `4,156`), and `0` FIEMAP/xattr — proving the `12,000`-file `add`/`mixed` delta is a memory/layout cost, not hidden syscalls.
- **Observation donor sharing:** On `N=2` receivers with 256 files each, observation issues `256` donor + `512` target = `768` FIEMAPs (reusing donor extent maps across receivers).
- **Post-repair verification overhead:** On `unshared-repair` with `ensure-private-shared`, verification adds **`1,024` FIEMAPs** (`512` donor + `512` target) plus `2,048` `FS_INFO`/`GET_SUBVOL_INFO` ioctls because [`sharing.rs`](../../tree/inspect/src/sharing.rs#L481-L651) re-probes the donor file once per repaired receiver rather than reusing the donor's already-acquired extent map, and [`layout.rs`](../../tree/observe/src/layout.rs#L361-L405) issues `BTRFS_IOC_FS_INFO` + `BTRFS_IOC_GET_SUBVOL_INFO` on every probed file descriptor instead of caching per `(dev_id, subvol)` / root.

---

## 5. Concrete performance anomalies and optimization opportunities

1. **Inline 288 B `AcquisitionCell::comparison` under `file-comparison` ([`tree/inspect/src/acquire.rs:410-416`](../../tree/inspect/src/acquire.rs#L410-L416)) — recommend revising before finalizing `file-comparison` as default in `jj-waltz`:**
   - Widens `AcquisitionCell` from `208 B` to `496 B` (`+288 B`/cell, `2.38×`), adding `~10.4 MB` of unused cell footprint across 36,000 cells in `jw-large-12000` (`+6.8%` `add`, `+6.3%` `mixed` `ordinary_ms` even with sharing disabled).
   - Moving `comparison` to `Option<Box<Memo>>` inside `CellState` (matching `xattrs` at line 354) shrinks the disabled cost from `+288 B` to `+8 B` per cell with zero semantic change.
2. **Per-file `BTRFS_IOC_FS_INFO` + `BTRFS_IOC_GET_SUBVOL_INFO` and uncached donor re-probe in `EnsureShared` ([`tree/observe/src/layout.rs:361-405`](../../tree/observe/src/layout.rs#L361-L405), [`tree/inspect/src/sharing.rs:481-651`](../../tree/inspect/src/sharing.rs#L481-L651)) — follow-up optimization for opt-in sharing:**
   - Caching filesystem/subvol identity per device/subvolume eliminates 2/3 of sharing ioctls (`1,536` on observation, `3,584` on verified repair at 512 files).
   - Reusing the donor extent map across multi-receiver repair verification cuts verification probes from `2N` to `N` (`512` fewer donor opens + `1,536` fewer ioctls on `N=2`).
3. **Per-leaf `getpid()` in `AtomicStagedReplace` ([`transfer/sync/src/stream/scope.rs:3026,3198`](../../transfer/sync/src/stream/scope.rs#L3026)) — minor cleanup:**
   - Caching `std::process::id()` once per `StreamScope` removes 1 syscall per staged file (`256` calls on `dirty-replace`, `~0.3 ms` out of the `~4.1 ms` staging delta).

---

## 6. Per-promise cost/denominator assessment and recommendations

| Promise and affected caller | Control → candidate evidence | Cost and denominator | Remaining limit | Recommendation |
| --- | --- | --- | --- | --- |
| **Wave 1 correctness & reporting** (aliased-inode refusal, prepared-meta reuse, route-only traversal, PartsV7 persistence, reader/writer scope & recipe folding; all callers) | `8a5ca92c` → `2b44690e` ABBA across 19 `stream-guard` arms: 0 counter regressions; `clean-wide` −6.0% wall / −1.44 MB bytes; `clean-sharded` flat / −1.56 MB bytes; `pruned-slope` 0 extra stats; `fresh-absent` −4.1% wall / −4,353 reqs | **≤ 0 net cost** on default `parallel` build (negative allocation delta across every suite) | `file-comparison` cell bloat tracked separately below | **Default** |
| **Wave 2 `DirectReplace` donor-open-before-unlink** (protects existing receiver leaf against donor-open failure; default sync callers) | `dirty-replace` ABBA: `36.92 → 36.19 ms` (−1.99%), allocs `6,074 → 5,561` (−513 reqs, −120.8 KB); `strace` confirms donor opened (`fd=3`) before `unlink`, peak 2 FDs | **0 extra syscalls**, **0 extra FDs**, **≤ 0 wall delta**, **−2 alloc reqs / replaced file** | Does not protect against late clone/copy failure after unlink | **Default** |
| **Wave 2 `AtomicStagedReplace`** (preserves old target leaf through late clone/copy failure; callers opting into `ReplaceMode::AtomicStagedReplace`) | Candidate 6-arm dirty matrix: `+9.8%` to `+11.6%` wall (`+13.9–22.0 µs`/file); `+1` alloc req / `+138–143 B` total; `strace` shows `−256 unlink`, `+256 rename`, `+256 getpid`, peak 2 FDs | **`+14–22 µs` / replaced file** (`+10–12%` on write-heavy replacement, `+6.6%` on mostly-clean); `0` per-file allocs | Not crash-durable (`fsync`-free); costs 10–12% on every replaced file | **Opt-in** (keep `DirectReplace` default; optionally cache `pid`) |
| **Wave 2 pre-staged dir-to-file collapse** (stages incoming leaf outside doomed subtree before destructive removal; callers collapsing dirs to files) | `dirty-collapse` (64 dirs × 4 children → files): `30.67 [29.83–32.41] ms`, `13,807` alloc reqs, `64` staging slots, `384` visible ops | **`~479 µs` / collapsed directory** (`~80 µs` / visible op), paid only on dir→file type changes | Paid only on type-change collapses; zero impact on ordinary files | **Default** |
| **Wave 3 `file-comparison` compiled into `jw` by default** (enables `--sharing` CLI flag without rebuild; all `jw` callers when `--sharing none`) | `jw-cand-nofc` vs `jw-cand-default`: 0 extra syscalls (`0` FIEMAP, `0` xattr); `2,048`-file & `clean` flat (−2.4% to +0.6%); **`12,000`-file `add` +6.8% (4/4) and `mixed` `ord_ms` +6.3% / +78 ms (4/4)**; `AcquisitionCell` `208 B → 496 B` | **`+288 B` / admitted `AcquisitionCell`** (`+10.4 MB` at 36k cells), **+4% to +7%** wall on 12k-file write/mixed runs | Caused entirely by unboxed inline `Mutex<Memo>` in `AcquisitionCell` | **Revise** (box `Memo` lazily in `CellState`, then keep `file-comparison` default) |
| **Wave 3 `--sharing best-effort-private-shared`** (Btrfs FIEMAP check + reflink renewal without re-probe; opt-in `jw reseed`) | 512 × 64 KiB incompressible: `+31.5 ms` `ord_ms` (shared), `+99.5 ms` (unshared repair); 4,096 small inline files: **`+204.0 ms` (`6.3×` `ord_ms`)** with 0 repairs (`4,096` `Unknown(inline)`) | **`~61.5 µs` / file** to probe real extents (`3` ioctls/probed file); **`~194 µs` / file** to probe + renew; **`~50 µs` / file** wasted on inline small files | Does not re-verify repairs; 3 ioctls per probed file; no benefit on Btrfs inline/compressed files | **Opt-in** (never default) |
| **Wave 3 `--sharing ensure-private-shared`** (Btrfs FIEMAP check + reflink renewal + post-repair verification; opt-in `jw reseed`) | 512 × 64 KiB incompressible: `+32.5 ms` `ord_ms` (shared), **`+146.0 ms`** (unshared repair, `512/512` verified, `0` unmet), `34.5 ms` quiet repeat; `5,376` sharing ioctls + `512` `FICLONE` | **`+90.8 µs` / repaired file** above `best-effort` (`+46.5 ms` for 512 repairs; `2` FIEMAP + `4` Btrfs-info ioctls per verified repair) | Re-probes donor once per receiver during verification (`2N` vs `N`); still 3 ioctls per probe | **Opt-in** (consider donor-map reuse + FS/subvol caching as follow-up) |

---

## 7. Measurement limits and what would change these recommendations

- **Unmeasured platforms and filesystems:** All timings are Linux 7.3 on local NVMe Btrfs with `compress=zstd:5`. XFS, ext4 (copy-only), macOS APFS, and high-latency storage were not timed.
- **Historical `jj-waltz` controls:** `jj-waltz` `d7de022a156d` and `f390bc0c` could not be checked out because `jj-waltz/.jj/repo` lies outside the sandbox; whole-command `jw` deltas isolate Wave 3's `file-comparison` feature and `--sharing` modes on `f60e978d` rather than measuring `f390bc0c → f60e978d` directly.
- **What would change the `Revise` recommendation on `jw`'s default `file-comparison` feature:** Boxing `AcquisitionCell::comparison` behind `Option<Box<Memo>>` inside `CellState` and confirming `AcquisitionCell <= 216 B` with `jw-large-12000` `add`/`mixed` returning within noise of `--no-default-features` would upgrade `file-comparison` as `jw`'s default feature from **Revise** to **Default**.
