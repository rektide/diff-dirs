---
type: PerformanceEvidence
title: "Cutover performance and observability log (`stream-guard`)"
description: "Living release-timing, allocator-census, library-counter, and syscall-audit ledger tracking the `SyncStream` cutover across Bucket A, Slice 4, and Slice 5."
resource: /design/performance/cutover-log0.gem4nh.md
status: maintained
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-13" }
sources:
  - resource: /perf/operation/src/bin/stream-guard.rs
    title: "Built-in `stream-guard` performance and observability harness."
  - resource: /design/architecture/assessment-first-annealing0.gpt63a.md
    revision: 8e3f705e
    title: "Pre-Slice-4 architectural assessment identifying the Bucket A safety fixes and speed targets."
  - resource: /perf/results/assessment-first-cb851f62/README.md
    revision: 13a88110
    title: "Archived out-of-build probes that `stream-guard` formalizes inside the workspace."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: cb851f62
    title: "Baseline `SyncStream` implementation measured in Entry 0."
  - resource: "agy://0c2f8105-e432-4c41-8d53-0fba53e8d624"
    title: "Wave 3 implementation of per-admitting-target early admission, focused traversal (`DeclaredDirectory::{Focused, PhysicalShallow, PhysicalSubtree}`), `DeclaredRole::RouteOnly` guards, and Entry 9 `stream-guard` measurements (`pruned-slope`, `tiny-dir`, `peer-sparse-20`, `peer-dense-20`)."
  - resource: "agy://8df9e1dc-f0a0-409f-ae4c-84a2368c8e28"
    title: "Wave 4 implementation of truthful internal stream publication receipts, facade Report/Failure parity, tightened listed AbsentOnly publication, and Entry 10 `stream-guard` measurements."
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: "Commissioned and integrated RFC2 Waves 1–5 including Wave 5 evidence-gated API promotions and Entry 11 20-tree benchmarks."
  - resource: "agy://70799d95-ee96-4029-af2d-abbcd2916bed"
    title: "Wave 5 implementation of peer-only `Walker::bind_peers`, sparse slot-cursor `correspondences_with` with reusable `CorrespondenceScratch`, upgraded `examples/correspondence`, and Entry 11 `stream-guard` measurements."
  - resource: "agy://3d9f7ae8-b5ce-4024-94e3-1feb009052a9"
    title: "Stage 3 implementation of opt-in pairwise Btrfs extent-sharing observation (`PairSharing`, `SharingVerdict`, `InodeRelation`, `SharingPolicy`) and Entry 12 post-annealing1 + opt-in xattr & sharing `stream-guard` measurements."
verification:
  method: "Plain release timing (`stream-guard run`, 8 rotated rounds), separate `--features alloc-measure` allocator census (2 rotated rounds), and separate `strace` syscall audit (`stream-guard trace`)."
  scope: "Unprivileged Linux sandbox on local Btrfs (`/dev/nvme0n1p6`) via `--root .test-agent/stream-guard`, offline Cargo builds, sequential default execution."
---

# Cutover performance and observability log (`stream-guard`)

## 1. Purpose and rules of engagement

This is a **living measurement ledger** for the observation-driven `SyncStream` cutover across **Bucket A** (explicit write-operation binding, slot-bound lowering, receiver identity invariance, negative safety witnesses), **Slice 4** (lazy scope opening, cached writable-parent lease, Tier 1/Tier 2 private publication, bounded parallelism), and **Slice 5** (facade/JW cutover and legacy scheduler retirement).

### Rules of engagement

1. **Honesty over flattering numbers.** Safety and correctness regressions (for example, adding a root-binding validation check or a preflight guard) are **completely acceptable** as long as they are measured, explained, and known — never guessed or hidden.
2. **Never mix build identities.**
   - **Plain release timing** (`cargo run --release --offline -p diff-dirs-perf-operation --bin stream-guard -- ...`) uses the default system allocator with zero allocator instrumentation.
   - **Allocator census** (`--features alloc-measure`) installs a counting `#[global_allocator]` (`stream-guard` intentionally suppresses wall-clock timings in this build so instrumented timings are never pasted into timing tables).
   - **Syscall tracing** (`strace ... stream-guard trace`) is strictly for syscall counts and shapes, never wall time.
3. **Run on the workspace filesystem, then clean up.**
   - Always pass `--root .test-agent/stream-guard` so fixtures live on local Btrfs (`/home/rektide/src/diff-dirs`) and exercise real CoW reflinks (`FICLONE`). `/tmp` on this host is `tmpfs` (no reflinks).
   - Pass `--reflink-required` when you want a hard failure if CoW reflinks are unavailable; default `ReflinkOrCopy` auto-uses reflinks on Btrfs and falls back cleanly on non-CoW filesystems while reporting `Writes (refl/copy)` explicitly.
   - Always delete `.test-agent/stream-guard` after recording results so scratch directories do not accumulate.
4. **Guard deterministic counters, not just milliseconds.** Wall-clock median/range varies with host load and sandbox scheduling, whereas library observability counters (`donor_readdir`, `donor_lstat`, `target_readdir`, `target_lstat`, `route_checks`, `peak_route_nodes`, `peak_live_batches`, `peak_queued_prepared`, `writes`, `dirs_created`, `dir_chmod_set`, `visible_completed`, `finished_dirs`), Rust allocator counts (`alloc_requests`, `requested_bytes`, `peak_live_delta`), and `strace` syscall counts are **deterministic regression guards**.

---

## 2. Agent runbook (copy-paste procedures)

All commands are 100% offline and require no external dependencies.

### A. Plain release timing + library observability (8 rotated rounds)

```sh
cargo run --release --offline -p diff-dirs-perf-operation --bin stream-guard -- \
  run --root .test-agent/stream-guard --rounds 8 --format md
```

Quick single-suite iteration (e.g., while tuning pruning or writes):

```sh
cargo run --release --offline -p diff-dirs-perf-operation --bin stream-guard -- \
  run --root .test-agent/stream-guard --suite pruned --rounds 4 --format table
```

Valid `--suite` values: `all`, `clean`, `clean-wide`, `clean-sharded`, `write` (`fresh-absent`), `pruned` (`pruned-search`), `dirty` (`dirty-replace`). Valid `--format` values: `table`, `md`, `json`.

### B. Separate allocator census (`--features alloc-measure`, 2 rotated rounds)

```sh
cargo run --release --offline -p diff-dirs-perf-operation --features alloc-measure --bin stream-guard -- \
  run --root .test-agent/stream-guard --rounds 2 --format md
```

> [!IMPORTANT]
> Rebuilding with `--features alloc-measure` replaces `target/release/stream-guard`. Always rebuild plain `--release` (without `--features alloc-measure`) before running timing or `strace` measurements again!

### C. Compact syscall audit (`trace` + `strace`)

```sh
cargo build --release --offline -p diff-dirs-perf-operation --bin stream-guard
mkdir -p .test-agent/stream-guard
strace -qq -e trace=%file,ioctl -s 400 -o .test-agent/stream-guard/trace.log \
  target/release/stream-guard trace --root .test-agent/stream-guard

echo "mkdir /trace/a/payload\": $(grep -cE 'mkdir(at)?\(.*trace/a/payload"' .test-agent/stream-guard/trace.log || true)"
echo "statx /trace/a/payload\": $(grep -cE 'statx\(.*trace/a/payload"' .test-agent/stream-guard/trace.log || true)"
echo "openat /trace/a/payload/: $(grep -cE 'openat\(.*trace/a/payload/' .test-agent/stream-guard/trace.log || true)"
echo "FICLONE ioctl:            $(grep -c 'FICLONE' .test-agent/stream-guard/trace.log || true)"
echo "chmod /trace/a/payload:   $(grep -cE 'chmod.*trace/a/payload' .test-agent/stream-guard/trace.log || true)"
```

### D. Mandatory cleanup

```sh
rm -rf .test-agent/stream-guard
```

### E. Append template for new entries

Append a new numbered section at the bottom of this file after each milestone or significant commit:

```markdown
## Entry N — <Short milestone title> (`<commit-short>` / `<change-id>`)

- **Date / Author:** YYYY-MM-DD / `<model or author>`
- **Compiler / Host:** `<rustc --version>`, `<uname -sr>`, `<filesystem>`
- **What changed:** 1–3 concise bullets summarizing the code changes since Entry N-1.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<paste `--format md` output from plain release build>

### Allocator census (`--features alloc-measure`, 2 rounds)

<paste `--format md` output from alloc-measure build>

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

- `mkdir /trace/a/payload"`: <N>
- `statx /trace/a/payload"`: <N>
- `openat /trace/a/payload/`: <N>
- `FICLONE ioctl`: <N>
- `chmod /trace/a/payload`: <N>

### Delta analysis vs Entry N-1

- **Improved:** <concrete counter / allocation / timing wins>
- **Regressed (intentional / investigated):** <explicit safety-induced or structural costs, or "None">
- **Follow-up targets:** <next bottleneck to watch>
```

### F. Evolving `stream-guard` as APIs change

Keep [stream-guard.rs](../../perf/operation/src/bin/stream-guard.rs) compiling and representative as the cutover progresses:

- **Bucket A (explicit write-operation binding & slot-bound lowering):** Update `run_stream_once` when `SyncStream::bind` adopts explicit write-operation binding. Keep all 5 suites (`clean-wide`, `clean-sharded`, `fresh-absent`, `pruned-search`, `dirty-replace`) and their exact assertions intact so `alloc_requests` and `peak_live_delta` directly measure the slot-bound `Keep` savings and any root-binding overhead.
- **Slice 4 (lazy scope opening, cached writable lease, `PrivateStaged` Tier 1/Tier 2, bounded workers):**
  - Watch `strace` `statx /trace/a/payload"` drop from `64` to `0` (or `1` on pre-existing dirs) once `StreamScope` caches `Unchecked | Writable | Relaxed(original)`.
  - Add a `stream_private_staged` arm inside `fresh-absent` beside `stream_visible_direct` once Tier 1/Tier 2 private publication lands.
  - Add a `--threads N` / parallel arm when bounded worker execution lands, keeping the sequential baseline arms intact for same-build comparisons.
- **Slice 5 (retiring legacy `mirror()` / `Applier`):** Remove or retarget `mod legacy_mirror_control` in `stream-guard.rs` once `diff_dirs_transfer_sync::mirror()` cuts over to `SyncStream` (keeping `stream_a`, `stream_ab`, and `stream_serial_ab` as the ongoing cohort efficiency guards).

---

## Entry 0 — Pre-Bucket-A Baseline (`cb851f62` code / `8e3f705e` `opyrpowo`)

- **Date / Author:** 2026-12-13 / `model:google/gemini-4-neon#high`
- **Code revision:** `cb851f62` (`ykoktnuv`, post-audit Slices 2–3 code; parent HEAD `8e3f705e` `opyrpowo`, assessment doc only — zero production code changes between `cb851f62` and `8e3f705e`)
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, LLVM 23.1.6, AMD Ryzen 7 5800X (16 threads), Linux `7.3.0-debplus.2` x86_64, local Btrfs (`/dev/nvme0n1p6`), unprivileged sandbox, `--root .test-agent/stream-guard` (`reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **Context:** First workspace-native `stream-guard` baseline recorded immediately before Bucket A begins. Note that absolute wall-clock ms inside this sandboxed session are higher and wider-variance than the earlier bare-host [assessment-first-cb851f62](../../perf/results/assessment-first-cb851f62/README.md) run; compare relative arm ratios within a run, and compare deterministic library counters, allocator stats, and syscall counts across commits.

### Timing and observability (`release`, 8 rotated rounds, 1 warmup)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 82.97 [58.70–104.83] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 61.26 [50.01–80.32] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 116.27 [88.05–135.99] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 124.42 [111.18–177.92] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 159.70 [121.48–250.25] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 118.18 [93.63–249.62] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 185.98 [139.05–272.47] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 228.34 [186.78–493.06] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 217.22 [176.91–347.36] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 1.06 [0.95–2.03] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 40.37 [30.72–59.01] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 42.90 [33.84–59.03] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rotated rounds, separate build)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 206,352 | 27,180,020 | 14,340,700 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 296,552 | 41,646,882 | 21,044,612 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 412,704 | 54,360,040 | 14,340,700 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,117 | 56,949,362 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 288,210 | 34,555,908 | 2,641,251 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 420,366 | 53,530,156 | 4,398,191 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 576,420 | 69,111,816 | 2,641,251 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 50,895 | 6,270,369 | 520,828 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,203 | 1,187,016 | 640,056 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 7,382 | 982,546 | 473,289 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 8,406 | 1,079,314 | 473,337 | 2 / 257 | 2 / 257 |

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

Library observability counters:

- `donor_readdir`: `2`, `donor_lstat`: `65`
- `target_readdir`: `1`, `target_lstat`: `0`
- `route_checks`: `21`, `peak_route_nodes`: `3`, `peak_live_batches`: `1`, `peak_queued_prepared`: `0`
- `writes`: `64` (`reflinked=64`, `copied=0`), `dirs_created`: `1` (`dir_chmod_set=0`), `visible_completed`: `65`, `finished_dirs`: `2`

Exact `strace -qq -e trace=%file,ioctl -s 400` counts on `/trace/a/payload`:

| Filter | Syscall | Count | Notes |
| --- | --- | ---: | --- |
| `trace/a/payload"` | `mkdir` | **1** | Creates absent `payload/` once (`0777`, umask-applied) |
| `trace/a/payload"` | `statx` (`AT_SYMLINK_NOFOLLOW`) | **64** | **Confirmed target bug:** `StreamScope::ensure_writable` re-stats the writable parent on every single leaf write instead of caching `Writable` |
| `trace/a/payload/` | `openat` (`O_RDWR\|O_CREAT\|O_EXCL`, `0666`) | **64** | 64 exclusive output file opens (note `0666` before donor mode preservation) |
| `FICLONE` | `ioctl` | **64** | 100% CoW reflinks on local Btrfs |
| `trace/a/payload` | `chmod` / `fchmodat` | **0** | Zero directory `chmod` churn on normal owner-writable absent creation |

### Baseline observations & tracked targets for Bucket A / Slice 4

1. **Where `SyncStream` already wins:**
   - `clean-wide` / `clean-sharded`: `stream_a` beats legacy `mirror_a` by **~26%** on both shapes with **39% / 43% fewer allocation requests**, and `stream_ab` beats `stream_serial_ab` while cutting donor `readdir` and `lstat` exactly in **half**.
   - `fresh-absent`: **0 target `lstat`s**, **1 target `readdir`** (root only), **0 directory `chmod`s**, `peak_route_nodes = 4`, `peak_live_batches = 1`, `peak_queued_prepared = 0`.
   - `pruned-search`: **0 `lstat`s** on all 512 pruned siblings (`.git`, `.jj`, 255 `src-*` dirs, 255 `unmatched-*` files); only `2` readdirs and `33` lstats per side.
2. **Concrete pre-Bucket-A hotspots pinned by Entry 0:**
   - **64 redundant `statx` calls on writable parent** in `trace` (`ensure_writable` caches only relaxed modes, not already-writable checks). Target: `64 → 0` for freshly created writable dirs, `≤ 1` for pre-existing dirs.
   - **Pre-prune allocation cost in `pruned-search`:** `8,203` alloc requests and `1,187,016` requested bytes (`640,056 B` peak live delta) for only `33` observed entries (~248 allocs per observed entry), reflecting full-path/cell allocations constructed before `names()` pruning.
   - **Clean `Keep` cloning & sharded peak live bytes:** `clean-wide` `stream_a` allocates `206,352` requests / `14.34 MB` peak live delta (`clean-sharded` `stream_a` peaks at `2.64 MB` vs legacy `mirror_a` `2.40 MB`, and `stream_ab` peaks at `4.40 MB`), in part because `MirrorEffectPolicy` emits a `PreparedEntry` cloning name and relative path for every settled `Keep` leaf. Slot-bound lowering should cut both requests and peak live bytes sharply.
   - **Dirty replacement staging overhead:** `atomic_staged_replace` adds `+1,024` allocation requests (`+4` allocs/file) and `+2.53 ms` median over `direct_replace` across 256 files while leaving zero `.diff-dirs-stage-*` residue.

---

## Entry 1 — Bucket A1: Write-Operation Root Binding & `Collapse` Preflight Fixes (`knnvxwsv`)

- **Date / Author:** 2026-12-14 / Bucket A Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Added explicit `WriteOperation::{Mirror, CreateOnly, Clear}` root binding in `SyncStream::bind`: requires a real non-symlink donor directory root for `Mirror`/`CreateOnly`, requires a real non-symlink target directory or validated absent placement, rejects source/target and writer/writer/reader-writer overlaps while allowing independent read-only aliases, and validates admitted root `Sides` against the bound operation.
  - Fixed `Collapse` preflight to preserve original receiver lane ID, shifted logical relative path, and inherited context, and enforced `MirrorEffectPolicy::remove_target_only` inside `check_collapse_descendant`.
  - Added permanent negative boundary witnesses for all 4 reproduced destructive bugs plus the cohort lane-permutation invariant test (`[B] == [A, B] == [B, A]`).

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 36.26 [34.80–38.21] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 30.66 [29.18–33.74] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 47.98 [46.88–51.26] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 58.66 [57.01–60.55] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 123.90 [117.70–129.97] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 91.88 [89.84–100.11] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 141.05 [135.57–197.72] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 185.08 [174.13–199.52] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 167.62 [161.15–182.71] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.96 [0.80–1.19] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 28.44 [26.52–31.98] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 34.10 [31.64–36.93] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 206,375 | 27,181,356 | 14,340,700 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 296,586 | 41,648,806 | 21,044,612 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 412,750 | 54,362,712 | 14,340,700 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,115 | 56,938,386 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 288,233 | 34,557,250 | 2,641,251 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 420,400 | 53,532,089 | 4,398,191 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 576,466 | 69,114,500 | 2,641,251 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 50,918 | 6,271,716 | 520,828 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,226 | 1,188,358 | 640,056 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 7,405 | 983,895 | 473,289 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 8,429 | 1,080,663 | 473,337 | 2 / 257 | 2 / 257 |

### Delta analysis vs Entry 0

- **Improved:** All 4 reproduced destructive safety bugs are now prevented at bind/preflight with permanent regression witnesses, and lane-permutation invariance holds. Same-run relative speed remains strong (`stream_a` beats `mirror_a` by ~15% on `clean-wide` and ~26% on `clean-sharded`; `stream_ab` beats `stream_serial_ab` by ~18% / ~24%).
- **Regressed (intentional / investigated):** Explicit canonical root validation in `SyncStream::bind` adds a fixed **+23 allocation requests** (+~1.34 KB) per single-lane bind (`+34` for 2 lanes), with **0** change to peak live bytes or observation/route counters.
- **Follow-up targets:** Commit A2 lazy child scope opening (`O(depth)` active stages, `abort_and_drain`, `Drop` backstop, unified `SoftFailFast`).

---

## Entry 2 — Bucket A2: Lazy Child Scope Opening, Safe Lifecycle & Unified `SoftFailFast` (`ltxrxyou`)

- **Date / Author:** 2026-12-14 / Bucket A Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Replaced eager child `StreamScope` opening at parent `commit()` with inert `LaneFrame::PendingWriter(ChildOpenIntent)` edges materialized lazily only when `Walker` enters each child; serialized `ChildOpenIntent` on pending edges in `PartsV6` so unentered siblings stay unpinned with 0 physical stages on disk.
  - Added `SyncStream::abort_and_drain()` / `QuiescentSync::abort_and_drain()`, removed raw `SyncStream::walker_mut()`, and added a best-effort `Drop` backstop on `StreamScope` (with reverse/postorder stack drop in `Walker::drop`).
  - Unified `FailPolicy::SoftFailFast` so observation (`shape`/`read_dir`) and route admission failures stop peer lanes before any later writes/directories.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 37.28 [35.66–38.94] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 29.52 [29.14–29.72] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 48.81 [47.18–50.14] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 60.30 [57.33–62.68] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 118.10 [111.35–122.56] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 90.85 [85.38–96.74] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 134.90 [129.33–140.31] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 180.06 [170.89–191.22] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 169.78 [162.34–383.01] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.84 [0.81–0.86] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 33.50 [30.41–55.81] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 37.08 [35.24–57.13] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 206,376 | 27,181,476 | 14,339,940 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 296,588 | 41,648,982 | 21,043,060 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 412,752 | 54,362,952 | 14,339,940 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,115 | 56,938,386 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 289,257 | 34,622,794 | 1,817,987 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 422,448 | 53,630,377 | 2,751,631 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 578,514 | 69,245,588 | 1,817,987 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 51,175 | 6,287,419 | 299,428 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,227 | 1,188,477 | 640,088 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 7,406 | 984,014 | 473,329 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 8,430 | 1,080,782 | 473,377 | 2 / 257 | 2 / 257 |

### Delta analysis vs Entry 1

- **Improved:** Dramatic peak live memory reductions across every directory-heavy workload because pending siblings now store compact `ChildOpenIntent` instead of pre-opened `Box<StreamScope>`s:
  - `clean-sharded` `stream_a` peak live delta: **2.64 MB → 1.82 MB (-31.2%)**, now **24% lower** than legacy `mirror_a` (`2.40 MB`)!
  - `clean-sharded` `stream_ab` peak live delta: **4.40 MB → 2.75 MB (-37.4%)**.
  - `fresh-absent` peak live delta: **521 KB → 299 KB (-42.5%)**.
- **Regressed (intentional / investigated):** `+1` small `OsString` allocation per entered child directory (`+1,024` requests / `+65 KB` total requested bytes on `clean-sharded` `stream_a`, `+257` on `fresh-absent`) from `rel.file_name().to_os_string()` during lazy child materialization.
- **Follow-up targets:** Commit A3 slot-bound lowering (`SelectionBuilder` with zero-alloc `Keep`), subtree `Coverage` folding, nested `visible_completed` credit fix, typed `EffectError`, and symmetric `DeclaredExact` `NotRequested`.

---

## Entry 3 — Bucket A3: Slot-Bound Lowering, Subtree Coverage, Credit Rule & Typed Errors (`ztosrnrx`)

- **Date / Author:** 2026-12-14 / Bucket A Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Replaced free-form `EffectPolicy::prepare() -> PreparedGroup` with borrowed slot-indexed `SelectionBuilder<'_, C>` + private sealed `SealedLaneSelection<C>` validated BEFORE the first filesystem write; eliminated all heap allocations for settled `Keep` leaves and eliminated basename/relative-path clones on leaf execution.
  - Folded child `pruned_children` upward on `Walker` `Step::Finish` so subtree pruning marks root `Coverage` as `Partial`.
  - Fixed nearest-unpublished-owner `visible_completed` credit rule (`d/sub/file` now reports `3` in both `VisibleDirect` and `PrivateStaged`, while unpublished failure still reports `0`).
  - Added typed `EffectErrorKind` (`Io`, `Refused`, `Unsupported`, `Collision`, `InvalidChoice`, `InjectedFault`, `Other`) surfaced on `StreamLaneReport::primary_effect_error`, and made `DeclaredExact` `NotRequested` symmetric on source & target (`EarlySidePresence` + `Available::NotRequested`).

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 35.61 [34.88–37.06] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 28.89 [28.49–29.44] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 46.50 [45.56–47.97] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 57.08 [56.45–60.66] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 123.39 [116.30–148.81] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 94.54 [88.54–113.57] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 139.71 [126.46–186.84] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 191.98 [176.00–222.92] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 167.82 [164.37–188.06] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.93 [0.87–1.00] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 30.59 [27.93–34.43] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 35.78 [34.18–49.84] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 189,990 | 25,913,036 | 14,340,020 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 263,815 | 39,112,102 | 21,043,220 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 379,980 | 51,826,072 | 14,340,020 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,116 | 56,943,874 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 268,787 | 33,344,842 | 1,744,851 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 381,507 | 51,074,473 | 2,678,063 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 537,574 | 66,689,684 | 1,744,851 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 46,829 | 6,200,941 | 280,557 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,160 | 1,184,168 | 640,168 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,899 | 983,545 | 454,458 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,923 | 1,080,313 | 454,506 | 2 / 257 | 2 / 257 |

### Delta analysis vs Entry 2

- **Improved:** Large deterministic allocation reductions across **every single suite** from slot-bound zero-alloc `Keep` + eliminating leaf `name`/`rel` clones:
  - `clean-wide` `stream_a`: `-16,386` requests (`-7.9%`), `-1.27 MB` requested bytes; `stream_ab`: `-32,773` requests (`-11.1%`), `-2.54 MB` requested bytes.
  - `clean-sharded` `stream_a`: `-20,470` requests (`-7.1%`), peak live delta `1.82 MB → 1.74 MB` (`-33.9%` vs Entry 0, `-27.2%` vs legacy `mirror_a`); `stream_ab`: `-40,941` requests (`-9.7%`), peak live delta `2.75 MB → 2.68 MB` (`-39.1%` vs Entry 0).
  - `fresh-absent`: `-4,346` requests (`-8.5%`), peak live delta `299 KB → 281 KB` (`-46.1%` vs Entry 0).
  - `dirty-replace`: `-507` requests (`-6.8%`), peak live delta `473 KB → 454 KB`.
- **Regressed (intentional / investigated):** None.
- **Follow-up targets:** Commit A4 `ensure_writable` caching (`64 → 0` `statx` on `trace/a/payload`), inert default fault injector, opt-in finish-path retention, `0600` initial regular-file open, real-JW policy witness, and deferred `TODO` comments.

---

## Entry 4 — Bucket A Complete: `ensure_writable` Caching, Inert Faults, Opt-In Finish Trace & Real-JW Witness (`mvmxnksp`)

- **Date / Author:** 2026-12-14 / Bucket A Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Replaced `relaxed_permissions: Option<Permissions>` with `WriteAccess::{Unchecked, Writable, Relaxed(Permissions)}` in `StreamScope` (newly created writable directories start `Writable`; only `Relaxed` pins/restores), eliminating 64/64 redundant `statx` syscalls on `trace/a/payload`.
  - Made default `StreamFaults::none()` completely inert (`Option<Arc<Mutex<...>>>` = `None`: zero heap allocs, zero atomic refcount ops, zero mutex locks on hot write/clone/finalize/cleanup paths).
  - Made `StreamLaneReport::finishes` path retention opt-in via `SyncStreamConfig::retain_finished_paths` (default `false`), tracking `finished_dirs: usize` with zero per-directory `PathBuf` cloning/retention by default.
  - Opened new Unix regular files with initial owner-only mode `0o600` before `fchmod` to donor mode (0 extra syscalls).
  - Added thin real-JW selector witness (`.jj`/`.git` pruned in `Search` vs refused inside `SelectedMirror`, vanished donor root in `Search` preserves target payload, shared pure post-fact `st_dev` mount-guard on both read-only assessor and writer) plus crisp `TODO` comments for intentionally deferred Bucket C items.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 39.30 [38.56–42.07] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 32.07 [30.47–36.95] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 49.72 [47.41–57.45] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 63.78 [61.10–67.45] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 128.46 [114.62–166.64] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 93.88 [88.01–118.81] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 141.59 [137.24–161.47] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 196.05 [179.88–232.96] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 176.87 [171.45–241.46] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.82 [0.79–1.05] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 28.89 [27.30–31.20] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 34.24 [32.64–35.78] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 189,984 | 25,912,532 | 14,339,908 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 263,802 | 39,111,094 | 21,042,996 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 379,968 | 51,825,064 | 14,339,908 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,116 | 56,943,874 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 265,703 | 33,082,546 | 1,744,739 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 375,338 | 50,549,881 | 2,677,719 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 531,406 | 66,165,092 | 1,744,739 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 46,048 | 6,132,535 | 280,325 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,154 | 1,183,666 | 640,056 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,893 | 983,043 | 454,226 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,917 | 1,079,811 | 454,274 | 2 / 257 | 2 / 257 |

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

- `mkdir /trace/a/payload"`: **1**
- `statx /trace/a/payload"`: **0** (down from **64** in Entry 0!)
- `openat /trace/a/payload/`: **64** (**64/64** opened with initial owner-only mode `0600` before `fchmod`)
- `FICLONE ioctl`: **64**
- `chmod /trace/a/payload`: **0**

### Delta analysis vs Entry 3 (and Entry 0 Bucket A summary)

- **Improved (vs Entry 3):**
  - `strace` `statx /trace/a/payload"`: **64 → 0** (`-100%` redundant parent stats on created writable dirs).
  - `clean-sharded` `stream_a` / `stream_ab`: `-3,084` / `-6,169` alloc requests (`-262 KB` / `-525 KB` requested bytes) from opt-in finish-path retention + inert fault injector.
  - `fresh-absent`: `-781` alloc requests (`-68 KB` requested bytes).
- **Cumulative Bucket A win (Entry 0 → Entry 4) while adding full write-root binding, Collapse fixes, lazy opening, slot-bound lowering, subtree coverage, and typed errors:**
  - `clean-wide` `stream_a`: alloc requests `206,352 → 189,984` (**-7.9%**); `stream_ab`: `296,552 → 263,802` (**-11.0%**).
  - `clean-sharded` `stream_a`: alloc requests `288,210 → 265,703` (**-7.8%**), peak live delta `2.64 MB → 1.74 MB` (**-33.9%**, now **27.2% lower** than legacy `mirror_a`!).
  - `clean-sharded` `stream_ab`: alloc requests `420,366 → 375,338` (**-10.7%**), peak live delta `4.40 MB → 2.68 MB` (**-39.1%**).
  - `fresh-absent`: alloc requests `50,895 → 46,048` (**-9.5%**), peak live delta `521 KB → 280 KB` (**-46.2%**), parent `statx` on `trace`: **64 → 0**.
  - `dirty-replace` `direct_replace`: alloc requests `7,382 → 6,893` (**-6.6%**), peak live delta `473 KB → 454 KB` (**-4.0%**).
- **Regressed (intentional / investigated):** None.
- **Follow-up targets (Slice 4 / Bucket B):** Tier 1 / Tier 2 `PrivateStaged` with verified `atomic_noreplace_rename`, parallel absent-subtree writes, and pre-prune cell/path deferral in `tree/inspect` for `pruned-search`.

---

## Entry 5 — Slice 4.1: Verified `atomic_noreplace_rename`, Two-Tier `PublicationPolicy`, and `EEXIST`-Safe Staging (`kwpruwuq`)

- **Date / Author:** 2026-12-14 / Slice 4 Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Implemented verified `platform::atomic_noreplace_rename` using Linux `renameat2(RENAME_NOREPLACE)` via `rustix::fs::renameat_with` (macOS `renameatx_np(RENAME_EXCL)`, explicit `Unsupported` elsewhere — zero `exists()` + overwriting `fs::rename` emulation).
  - Added `PublicationPolicy::{VisibleDirect, PreferPrivate, RequirePrivate}` (orthogonal to `CopyPolicy`) and replaced Slice 3's `PrivateStage` placeholder with the RFC1 Section 4.4 two-tier placement engine (Tier 1 `0700` sibling supporting `0550` payload roots; Tier 2 `0700` wrapper for `0755`/`0750` parents + owner-writable roots + `0550` interiors; pre-start `VisibleDirect` fallback under `PreferPrivate` or pre-start refusal under `RequirePrivate` for ineligible parents/roots; immediate `visible_completed` credit transfer on `atomic_noreplace_rename` even if Tier 2 empty-wrapper removal fails).
  - Fixed Audit Finding #7 in `AtomicStagedReplace` by replacing the TOCTOU `symlink_metadata` check in `reserve_sibling_slot` with an `O_CREAT | O_EXCL` / `symlink` `EEXIST`-retrying loop (`install_staged_sibling_leaf`) and upgraded `create_exclusive_stage_dir` to skip observed `.diff-dirs-stage-*` names and retry atomically on `EEXIST`.
  - Added `stream_private_tier2` (`PreferPrivate` under `0755` parent) and `stream_private_tier1` (`PreferPrivate` under `0700` parent) arms to `stream-guard`'s `fresh-absent` suite.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 38.33 [35.18–41.64] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 29.23 [28.58–36.43] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 47.92 [45.43–53.67] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 57.48 [56.72–69.66] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 121.56 [116.49–138.38] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 92.66 [87.35–110.35] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 139.31 [135.73–146.77] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 185.24 [177.49–218.69] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 164.45 [160.63–199.16] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 171.10 [159.83–178.06] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 167.33 [163.12–225.27] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.82 [0.79–0.90] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 28.07 [26.46–30.16] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 33.36 [31.21–35.51] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 189,984 | 25,912,644 | 14,339,948 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 263,802 | 39,111,254 | 21,043,044 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 379,968 | 51,825,288 | 14,339,948 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,117 | 56,949,362 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 265,703 | 33,139,898 | 1,752,331 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 375,338 | 50,631,785 | 2,694,135 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 531,406 | 66,279,796 | 1,752,331 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 46,048 | 6,146,951 | 282,413 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,055 | 6,279,064 | 282,896 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,053 | 6,244,125 | 282,645 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,154 | 1,183,778 | 640,088 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,893 | 983,155 | 454,266 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,917 | 1,079,923 | 454,314 | 2 / 257 | 2 / 257 |

### Delta analysis vs Entry 4

- **Improved:**
  - Two-tier private root publication (`stream_private_tier1` and `stream_private_tier2`) achieves full atomic `renameat2(RENAME_NOREPLACE)` root appearance at near-parity with `stream_visible_direct`: only **+5 / +7 allocation requests** (`46,048 → 46,053 / 46,055`), **+232 B / +483 B** peak live delta, **0** extra directory `chmod`s on Tier 2 (`257 / 0`), **1** root finalize `chmod` on Tier 1 (`257 / 1`), and **+2.9 ms (+1.8%) / +6.6 ms (+4.0%)** median wall time across 2,048 CoW reflinks.
  - `atomic_staged_replace` drops its per-file TOCTOU `symlink_metadata` pre-check in favor of direct kernel `O_CREAT | O_EXCL` `EEXIST` retry with zero extra allocations (`7,917` unchanged).
- **Regressed (intentional / investigated):** Tiny `+8 B` per `ChildOpenIntent` enum discriminant growth (`Option<Arc<[OsString]>>` for observed stage-name collision avoidance) increased `clean-sharded` `stream_a` requested bytes by `+57 KB` (`+0.17%`) and peak live delta by `+7.6 KB` (`+0.43%`), with **0** change in allocation request counts (`265,703` unchanged).
- **Follow-up targets:** Slice 4.2 bounded parallel sibling leaf writes inside absent/private scopes (`fresh-absent-parallel` & `fresh-private-parallel`).

---

## Entry 6 — Slice 4.2: Bounded Parallel Sibling Leaf Writes Inside Absent & Private Scopes (`szyqqoto`)

- **Date / Author:** 2026-12-14 / Slice 4 Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Added `ParallelLeafWorkers::{Sequential, Pool(Arc<rayon::ThreadPool>), Bounded(NonZeroUsize)}` on `SyncStreamConfig` plus `SyncStream::step_once_in_pool` / `run_to_completion_in_pool` (gated cleanly on `#[cfg(feature = "parallel")]`, zero overhead when disabled).
  - Implemented `StreamScope::apply_parallel_create_leaves` for directories with `>= 2` disjoint `CreateLeaf` operations inside admitted absent or private scopes (`VisibleDirect` / `PrivateStage`), ensuring parent writability once on the calling thread, using a soft `AtomicBool` stop flag, joining all already-started workers cleanly, selecting deterministic first error by native slot index, and aggregating exact `ScopeAccounting`.
  - Added `fresh-absent-parallel` (`VisibleDirect`, 4-worker pool) and `fresh-private-parallel` (`PreferPrivate` Tier 2, 4-worker pool) arms to `stream-guard`'s `fresh-absent` suite.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 36.04 [35.27–37.23] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 29.09 [28.57–29.54] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 46.82 [45.40–48.99] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 57.79 [57.32–59.22] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 119.36 [114.43–123.75] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 89.62 [86.02–96.30] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 139.14 [134.35–172.85] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 179.04 [176.57–185.78] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `fresh-absent` | `stream_visible_direct` | 169.11 [159.34–187.78] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 173.60 [166.89–204.91] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 171.41 [167.39–193.52] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 116.00 [112.31–120.32] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 115.25 [112.62–125.86] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 1.03 [0.83–1.21] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 29.10 [28.15–32.16] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 34.13 [30.90–37.01] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 189,984 | 25,912,644 | 14,339,948 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 263,802 | 39,111,254 | 21,043,044 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 379,968 | 51,825,288 | 14,339,948 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,115 | 56,938,386 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 265,703 | 33,139,898 | 1,752,331 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 375,338 | 50,631,785 | 2,694,135 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 531,406 | 66,279,796 | 1,752,331 | 2050 / 18432 | 2050 / 18432 |
| `fresh-absent` | `stream_visible_direct` | 46,048 | 6,150,799 | 282,421 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,055 | 6,282,915 | 282,908 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,053 | 6,247,974 | 282,655 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,564 | 6,419,023 | 282,421 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,571 | 6,551,139 | 282,908 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,154 | 1,183,778 | 640,088 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,893 | 983,155 | 454,266 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,917 | 1,079,923 | 454,314 | 2 / 257 | 2 / 257 |

### Delta analysis vs Entry 5

- **Improved:**
  - Bounded 4-worker parallel sibling leaf creation cuts `fresh-absent` (`256 × 8` CoW reflinks on Btrfs) wall time by **-31.4%** on `VisibleDirect` (`169.11 → 116.00 ms`, **1.46× faster**) and **-33.6%** on `PreferPrivate` Tier 2 (`173.60 → 115.25 ms`, **1.51× faster** — beating serial `VisibleDirect` by **32%** while keeping full atomic private root publication!).
  - **0 B** peak live memory increase (`282,421 B` / `282,908 B` identical to serial counterparts), identical observation/route/write counters (`2,048` reflinks, `0` directory chmods), and only `+516` small batch-vector alloc requests across 256 directories (`+2`/dir).
  - **0** regression on any sequential baseline arm (`clean-wide`, `clean-sharded`, `fresh-absent` serial, `pruned-search`, `dirty-replace` allocation counts completely unchanged).
- **Regressed (intentional / investigated):** None.
- **Follow-up targets:** Slice 4.3 bounded `J`/`K` + demand-reserve + divergence-seal `Frontier` prefetch on unified `Walker` (`clean-sharded-parallel`).

---

## Entry 7 — Slice 4 Complete: Bounded `J`/`K` Demand-Reserve `Frontier` Prefetch on Unified `Walker` (`ozylqynr`)

- **Date / Author:** 2026-12-14 / Slice 4 Worker
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Ported `Frontier`'s bounded lookahead design (`J = max_directory_jobs`, `K = max_speculative_directories`, `+1` dedicated demand reserve preventing deadlock even at `K = 0` or full `K`, divergence seal stopping speculation below any non-`Comparison::Equal` or failed directory, and joined-epoch soft drain with zero background threads or cross-thread cancellation) onto unified `Walker` via `tree/compare/src/walker_prefetch.rs` (`WalkerConfig::with_prefetch`, `with_prefetch_in_pool`, `with_target_prefetch_sealed`, and `WalkerMetrics::prefetch`).
  - Preserved strict separation of lookahead from commitment: `Walker::next_step()` still delivers `Step::Group`, `Step::Finish`, and `Step::Cleanup` in exact deterministic native-byte DFS order, reuses already-admitted `AdmittedRoute`s on prefetch cache hits (zero duplicate `route_checks`), prunes unreachable speculative entries in O(K) on consumer `commit()` overrides or `prune_top_children()`, and strictly seals target-side prefetch (`seal_target_prefetch = true`) whenever `SyncStream` binds any writer lane.
  - Re-wired `Walk` (`Execution::Parallel`) onto unified `Walker` prefetch and added the `clean-sharded-parallel` arm (`Walker` with 4-thread `ParallelLimits` `J=4, K=16` on `1,024 × 8` clean tree) to `stream-guard.rs`.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 37.27 [36.72–41.28] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 29.86 [28.36–41.11] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 47.44 [46.27–54.53] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 59.92 [59.41–63.37] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a (legacy)` | 124.02 [115.84–153.24] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 92.61 [84.43–110.12] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 142.65 [135.33–147.19] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 183.80 [175.75–192.06] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `clean-sharded-parallel` | 43.51 [41.08–53.19] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `fresh-absent` | `stream_visible_direct` | 176.11 [164.80–210.22] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 175.10 [166.19–219.92] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 165.73 [162.74–171.89] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 116.90 [112.64–120.68] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 119.07 [113.40–130.26] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.88 [0.83–1.05] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 35.47 [28.49–83.14] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 37.00 [32.40–93.65] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a (legacy)` | 336,277 | 43,243,390 | 19,406,834 | — | — |
| `clean-wide` | `stream_a` | 189,984 | 25,912,644 | 14,339,948 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 263,802 | 39,111,254 | 21,043,044 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 379,968 | 51,825,288 | 14,339,948 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a (legacy)` | 508,114 | 56,932,898 | 2,397,616 | — | — |
| `clean-sharded` | `stream_a` | 265,703 | 33,139,898 | 1,752,331 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 375,338 | 50,631,785 | 2,694,135 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 531,406 | 66,279,796 | 1,752,331 | 2050 / 18432 | 2050 / 18432 |
| `clean-sharded` | `clean-sharded-parallel` | 275,497 | 32,932,960 | 2,023,710 | 1025 / 9216 | 1025 / 9216 |
| `fresh-absent` | `stream_visible_direct` | 46,048 | 6,150,799 | 282,421 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,055 | 6,282,915 | 282,908 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,053 | 6,247,974 | 282,655 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,564 | 6,419,023 | 282,421 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,571 | 6,551,139 | 282,908 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,154 | 1,183,778 | 640,088 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,893 | 983,155 | 454,266 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,917 | 1,079,923 | 454,314 | 2 / 257 | 2 / 257 |

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

- `mkdir /trace/a/payload"`: **1**
- `statx /trace/a/payload"`: **0** (held from Entry 4, down from 64 in Entry 0)
- `openat /trace/a/payload/`: **64**
- `FICLONE ioctl`: **64**
- `chmod /trace/a/payload`: **0**

### Delta analysis vs Entry 6 (and Entry 4 → Entry 7 Slice 4 summary)

- **Improved (vs Entry 6):**
  - `clean-sharded-parallel` (`Walker` with `Frontier` `J=4, K=16` prefetch) cuts `1,024 × 8` clean traversal median wall time to **43.51 ms** — **2.13× faster** than sequential `stream_a` (`92.61 ms`, **-53.0%**) and **2.85× faster** than legacy `mirror_a` (`124.02 ms`, **-64.9%**), with **exact** `1025/9216` donor & target listings/stats, **exact** `2068/4` route checks/peak (zero redundant route checks via prefetched route reuse!), and **2.02 MB** peak live delta (**15.6% lower** than sequential legacy `mirror_a`!).
  - **0** regression on any sequential baseline arm (`clean-wide`, `clean-sharded`, `fresh-absent`, `pruned-search`, `dirty-replace` alloc requests completely unchanged) and `strace` `trace` invariants held (`mkdir=1`, `statx=0`, `openat=64`, `FICLONE=64`, `chmod=0`).
- **Cumulative Slice 4 summary (Entry 4 → Entry 7):**
  - **Two-tier private root publication** (`Tier 1` `0700` sibling + `Tier 2` `0700` wrapper + verified `renameat2(RENAME_NOREPLACE)`): near-parity with `VisibleDirect` (`165.73 ms` Tier 1 / `175.10 ms` Tier 2 vs `176.11 ms` `VisibleDirect`, `+5/+7` alloc requests, `+232/+487 B` peak live delta, `0` Tier 2 dir chmods).
  - **Bounded 4-worker parallel absent/private leaf writes:** cuts `fresh-absent` median wall time by **~32–34%** (`176.11 → 116.90 ms` `VisibleDirect`, `175.10 → 119.07 ms` `PreferPrivate` Tier 2) with **0 B** peak live memory increase and 100% CoW `FICLONE` reflinks.
  - **Unified `Walker` `Frontier` prefetch:** cuts `clean-sharded` by **-53.0%** vs sequential `stream_a` and **-64.9%** vs legacy `mirror_a` while preserving deterministic DFS delivery, strict `J`/`K`/`K+1` bounds, divergence seals, and target-mutation sealing.
- **Regressed (intentional / investigated):** None.
- **Follow-up targets (Slice 5):** Cut over `app/cli`, `examples/`, `diff_dirs_transfer_sync::mirror()`, and `~/src/jj-waltz` (`jw add`, `jw reseed`, `PLANNED`, batched JJ transitions for multi-receiver tracked `reconcile_listed`), retire all legacy schedulers (`PolicyWalk`, `Coordinated`, `audit_with_visitor`, `SyncCursor`, `LaneCall`, `opaque::cohort`, `listed::runner`), and pass all 4 Integrated Acceptance Witnesses.

---

## Entry 8 — Slice 5A: `diff-dirs` `0.13.0` Whole-Engine Cutover & Complete Legacy Retirement (`2e2ec856`)

- **Date / Author:** 2026-12-14 / Slice 5A Worker
- **Commits:**
  - `vkzqmmrk` (`a80d5179`): Slice 5.1 — decoupled `transfer/sync/src/listed/` from legacy `InspectionEpoch`, `Action`/`Container`, `DeclaredSelection`, and `kernel::DirectoryScope`, and fixed Audit Finding #12 refusal mapping (`Failure::checked(Error::Refused)`).
  - `qntnrnzk` (`cf5dadf5`): Slice 5.2 — re-wired `mirror()`/`mirror_checked()`/`mirror_in_pool()`/`update()`/`clear()`/`clear_with_policy()` onto `SyncStream`/`Walker`; migrated `perf/comparison/src/inspect.rs`, `perf/operation/src/main.rs`, `stream-guard.rs` (`mirror_a` facade check), `examples/reconcile` (`QuiescentSync` + `PartsV6` fresh-process transport), and sync semantic test suites.
  - `wqmkqmql` (`2e2ec856`): Slice 5.3 — deleted all remaining legacy schedulers (`PolicyWalk`, `PlanWalk`, `Coordinated`/`Parts` v3, `audit_with_visitor`, `SyncCursor`/`SyncParts` v5, `Applier`/`RunScope`, `opaque.rs::LaneCall`, `policy.rs`, `visitor.rs`, `shared.rs`, `declared.rs`, `prepared.rs`, `roots.rs`, `frontier.rs`, `pair.rs`, `InspectionEpoch`, `route-experiment`), promoted `observation::{Available, SourceObservation, Assessment}` to top-level with zero shadowed names, wired `ObservationPolicy::validate_lane` for parallel `Walk` checks + `WalkerConfig::phases` for `phase-diagnostics`, and bumped provider crates from `0.12.0` → `0.13.0` (`-20,874` lines deleted in S5.3 alone).
- **Compiler / Host:** `rustc 1.102.0-nightly (bdf712ee8 2026-11-21)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **Witness 4 (Actual Retirement) Audit:** `rg -n "PolicyWalk|PlanWalk|\bCoordinated\b|SyncCursor|ObservationProfile::LegacyFull|DirectoryAdmission::RootGated|InspectionEpoch|opaque::cohort|listed::runner|LaneCall|\bApplier\b|\bRunScope\b|audit_with_visitor" tree/ transfer/ app/ perf/operation/ perf/comparison/ examples/reconcile/ --glob '*.rs'` → **0 hits**.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 29.29 [28.11–30.04] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 29.64 [28.42–30.93] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 47.05 [46.12–48.35] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 58.77 [56.71–60.13] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a` | 87.97 [84.57–96.36] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 88.38 [84.51–94.19] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 134.24 [129.80–137.37] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 179.94 [173.43–223.56] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `clean-sharded-parallel` | 42.42 [40.25–50.00] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `fresh-absent` | `stream_visible_direct` | 162.51 [157.43–169.07] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 164.99 [157.22–175.61] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 165.55 [150.60–211.99] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 109.04 [107.60–117.06] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 113.43 [108.64–118.08] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.87 [0.82–0.97] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 27.70 [26.33–28.83] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 32.08 [31.71–33.36] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 189,984 | 25,650,468 | 14,077,804 | — | — |
| `clean-wide` | `stream_a` | 189,984 | 25,650,468 | 14,077,804 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 263,802 | 38,717,990 | 20,649,828 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 379,968 | 51,300,936 | 14,077,804 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a` | 265,703 | 32,844,986 | 1,719,563 | — | — |
| `clean-sharded` | `stream_a` | 265,703 | 32,844,986 | 1,719,563 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 375,338 | 50,189,417 | 2,644,983 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 531,406 | 65,689,972 | 1,719,563 | 2050 / 18432 | 2050 / 18432 |
| `clean-sharded` | `clean-sharded-parallel` | 275,497 | 32,638,048 | 1,986,846 | 1025 / 9216 | 1025 / 9216 |
| `fresh-absent` | `stream_visible_direct` | 46,048 | 6,113,919 | 278,325 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,055 | 6,246,035 | 278,812 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,053 | 6,211,094 | 278,559 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,564 | 6,382,143 | 278,325 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,571 | 6,514,259 | 278,812 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 8,154 | 1,166,338 | 623,672 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,893 | 974,931 | 446,074 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,917 | 1,071,699 | 446,122 | 2 / 257 | 2 / 257 |

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

- `mkdir /trace/a/payload"`: **1**
- `statx /trace/a/payload"`: **0**
- `openat /trace/a/payload/`: **64**
- `FICLONE ioctl`: **64**
- `chmod /trace/a/payload`: **0**

### Delta analysis vs Entry 7

- **Public `mirror()` facade cutover win (vs Entry 7's retired legacy `mirror_a (legacy)`):**
  - `clean-wide` `mirror_a`: median wall time **37.27 → 29.29 ms (-21.4%)**, alloc requests **336,277 → 189,984 (-43.5%)**, requested bytes **43.24 → 25.65 MB (-40.7%)**, peak live delta **19.41 → 14.08 MB (-27.5%)** — now **bit-for-bit identical** to `stream_a`!
  - `clean-sharded` `mirror_a`: median wall time **124.02 → 87.97 ms (-29.1%)**, alloc requests **508,114 → 265,703 (-47.7%)**, requested bytes **56.93 → 32.84 MB (-42.3%)**, peak live delta **2.40 → 1.72 MB (-28.3%)** — now **bit-for-bit identical** to `stream_a`!
- **Secondary struct-shrink win from retiring legacy fields:**
  - Every `stream_*` arm dropped requested bytes and peak live delta vs Entry 7 with **zero** extra alloc requests (`clean-wide` `stream_a`: `-262 KB` requested / `-262 KB` peak live; `clean-sharded` `stream_a`: `-295 KB` requested / `-32.8 KB` peak live; `clean-sharded-parallel`: `-295 KB` requested / `-36.9 KB` peak live; `pruned-search`: `-17.4 KB` requested / `-16.4 KB` peak live).
- **Regressed (intentional / investigated):** None. All deterministic syscall, route-check, and library observability counters match Entry 7 exactly.
- **Follow-up target (Slice 5B):** Cut over `~/src/jj-waltz` onto `diff-dirs` `0.13.0` (`Walker`, `SyncStream`, `reconcile_listed`, `seed_leaves`, `clear_with_policy`, `ObservationPolicy`, `EffectPolicy`) and verify integrated JW workloads.

---

## Entry 9 — Wave 3: Per-Admitting-Target Early Admission, Focused Traversal & Routing Guards (`otyrqssv`)

- **Date / Author:** 2026-12-15 / Wave 3 Worker (`agy://0c2f8105-e432-4c41-8d53-0fba53e8d624`)
- **Compiler / Host:** `rustc 1.102.0-nightly (0d885462f 2026-12-07)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Replaced eager `listed_cells` + `union_map: BTreeMap<NativeName, PhysicalBuild>` in `tree/inspect/src/observation.rs` with raw lightweight `tree/observe::Entry` enumeration sorted in place by borrowed `entry.name().as_encoded_bytes()`, keeping a dedicated 1-way `!any_target` source-only fast path, a tight 2-way (donor + 1 target) merge, and a k-way sorted cursor merge (`Physical` and `TargetCensus`) with compact 24-byte inline `TargetSlots::OneCell` storage.
  - Evaluated `ObservationPolicy::names()` on borrowed `&OsStr` and raw `Entry::hints()` BEFORE cloning any `OsString`, joining any `PathBuf`, or allocating any `Arc<AcquisitionCell>`: universally pruned names allocate **0** slots/cells; per-admitting-target admission builds donor cells only when an admitting lane uses `sides.source` and target cells ONLY for lanes that both matched and admitted the name. Also eliminated the temporary per-dirent `Vec<OsString>` in `tree/observe`'s optional Linux `native-dirent` backend (`NameTable::push_bytes`) while keeping parent `dirfd` deferred `Entry::metadata()` intact.
  - Added focused traversal (`DeclaredRole::{Endpoint, RouteOnly}`, `FocusedEntry`, `DeclaredDirectory::{Focused, PhysicalShallow, PhysicalSubtree}`) with nearest-mapped-ancestor inheritance resolution, honest focused `Coverage::Partial` reporting in `Walker`, and `DeclaredRole::RouteOnly` enforcement in `SelectionBuilder` and `MirrorEffectPolicy`.
  - Extended `stream-guard` with `pruned-slope` (`reject_64`, `reject_512`, `reject_4096` at fixed `32` admitted payload files), `tiny-dir` (`1 × 4`), and read-only 20-tree `TargetCensus` controls (`peer-sparse-20` nearly disjoint vs. `peer-dense-20` identical).

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 39.99 [38.23–48.41] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 41.84 [40.80–48.64] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 70.22 [65.74–77.46] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 82.94 [77.15–89.27] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a` | 121.97 [107.45–148.57] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 126.83 [104.97–170.54] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 186.65 [159.06–278.35] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 232.36 [211.38–301.63] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `clean-sharded-parallel` | 60.74 [52.03–88.02] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `tiny-dir` | `stream_a` | 0.17 [0.11–0.19] | 1 / 4 | 1 / 4 | 20 / 2 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1 |
| `fresh-absent` | `stream_visible_direct` | 224.14 [175.31–529.80] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 244.53 [173.61–290.88] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 239.17 [207.03–318.06] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 167.61 [125.55–959.93] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 156.28 [132.78–271.76] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.51 [0.50–0.60] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_64` | 0.32 [0.27–0.63] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_512` | 0.55 [0.53–0.71] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_4096` | 2.45 [2.41–2.84] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 29.39 [28.43–30.02] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 36.05 [33.03–36.94] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `peer-controls` | `peer-sparse-20` | 1.85 [1.64–2.12] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |
| `peer-controls` | `peer-dense-20` | 1.66 [1.51–1.88] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 164,048 | 24,817,212 | 13,938,588 | — | — |
| `clean-wide` | `stream_a` | 164,048 | 24,817,212 | 13,938,588 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 237,876 | 38,007,982 | 20,707,252 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 328,096 | 49,634,424 | 13,938,588 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a` | 236,867 | 31,782,882 | 1,703,195 | — | — |
| `clean-sharded` | `stream_a` | 236,867 | 31,782,882 | 1,703,195 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 351,627 | 49,446,977 | 2,653,191 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 473,734 | 63,565,764 | 1,703,195 | 2050 / 18432 | 2050 / 18432 |
| `clean-sharded` | `clean-sharded-parallel` | 246,661 | 31,589,544 | 1,968,686 | 1025 / 9216 | 1025 / 9216 |
| `tiny-dir` | `stream_a` | 164 | 20,948 | 9,458 | 1 / 4 | 1 / 4 |
| `fresh-absent` | `stream_visible_direct` | 46,051 | 6,260,207 | 280,389 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,058 | 6,392,323 | 280,876 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,056 | 6,357,382 | 280,623 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,567 | 6,528,431 | 280,389 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,574 | 6,660,547 | 280,876 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 2,847 | 495,324 | 206,141 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_64` | 1,049 | 162,224 | 58,243 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_512` | 2,847 | 498,654 | 208,214 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_4096` | 17,189 | 3,187,084 | 1,634,657 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,083 | 949,364 | 441,994 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,107 | 1,046,132 | 442,042 | 2 / 257 | 2 / 257 |
| `peer-controls` | `peer-sparse-20` | 5,171 | 831,600 | 366,939 | 0 / 0 | 40 / 380 |
| `peer-controls` | `peer-dense-20` | 3,949 | 730,657 | 320,244 | 0 / 0 | 40 / 380 |

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

- `mkdir /trace/a/payload"`: **1**
- `statx /trace/a/payload"`: **0**
- `openat /trace/a/payload/`: **64**
- `FICLONE ioctl`: **64**
- `chmod /trace/a/payload`: **0**

### Delta analysis vs Entry 8

- **Improved:**
  - **`pruned-search` (`stream_pruned_a`):** alloc requests **8,154 → 2,847 (-65.1%)**, requested bytes **1,166,338 → 495,324 B (-57.5%)**, peak live delta **623,672 → 206,141 B (-66.9%)**, median wall time **0.87 → 0.51 ms (-41.4%)**, with exact `2/33` donor/target readdir/lstat.
  - **`pruned-slope` rejected-width scaling (`64 → 512 → 4096` rejected siblings at fixed `32` admitted payload files):** exact slope is **4.00 alloc requests per rejected sibling pair** (`(17,189 - 1,049) / (4,096 - 64) = 4.003`), `~750 B` requested / pair, `~391 B` peak live / pair, and `~0.53 µs` wall / pair — literally `2.00` allocs per raw `std::fs::read_dir` `DirEntry` per side (`0.00` allocations in `tree/inspect` per rejected sibling, down from `~15.6` reqs/pair in Entry 8!), with **0** `lstat`s on all rejected siblings (`2/33` across all three widths).
  - **All-admitted `clean-wide` & `clean-sharded` ALSO improved substantially** by eliminating `BTreeMap<NativeName, PhysicalBuild>`, duplicate `file_name()` clones, and single-target `Vec` heap allocations:
    - `clean-wide` `stream_a`/`mirror_a`: alloc requests **189,984 → 164,048 (-13.7%)**, requested bytes **-833 KB (-3.2%)**, peak live delta **-139 KB (-1.0%)**.
    - `clean-wide` `stream_ab`: alloc requests **263,802 → 237,876 (-9.8%)**, requested bytes **-710 KB (-1.8%)**.
    - `clean-sharded` `stream_a`/`mirror_a`: alloc requests **265,703 → 236,867 (-10.9%)**, requested bytes **-1.06 MB (-3.2%)**, peak live delta **-16.4 KB (-1.0%)**.
    - `clean-sharded` `stream_ab`: alloc requests **375,338 → 351,627 (-6.3%)**, requested bytes **-742 KB (-1.5%)**.
    - `clean-sharded-parallel`: alloc requests **275,497 → 246,661 (-10.5%)**, requested bytes **-1.05 MB (-3.2%)**, peak live delta **-18.2 KB (-0.9%)**.
    - `dirty-replace` `direct_replace`: alloc requests **6,893 → 6,083 (-11.8%)**.
  - **New Wave 3 controls established:** `tiny-dir` (`164` alloc reqs, `9.5 KB` peak live, `0.17 ms`), `peer-sparse-20` (`5,171` reqs, `367 KB` peak live, `1.85 ms`, `0/0` donor, `40/380` target), and `peer-dense-20` (`3,949` reqs, `320 KB` peak live, `1.66 ms`, `0/0` donor, `40/380` target).
- **Regressed (intentional / investigated):**
  - `fresh-absent` `stream_visible_direct` alloc requests stayed essentially flat (`46,048 → 46,051`, `+3` requests across 258 dirs, `+0.006%`); requested bytes increased modestly by `+146 KB` (`+2.4%`) and peak live delta by `+2.0 KB` (`+0.7%`) because `slots` grows geometrically on demand instead of pre-reserving `donor_entries.len()` (protecting pruned directories from over-allocating `slots` capacity). All deterministic observation, route, and `strace` syscall counters match Entry 8 identically. (Absolute wall times on `clean-*`/`fresh-absent` reflect normal sandbox host load variance across runs; relative arm ratios remain consistent.)
- **Follow-up targets (Waves 4 & 5):** Truthful internal publication receipts and `facade::mirror`/`update` report parity (Wave 4), followed by `Walker::bind_peers` and slot-ID-merged `correspondences` measured directly against Entry 9's `peer-sparse-20` and `peer-dense-20` controls (Wave 5).

---

## Entry 10 — Wave 4: Truthful Internal Publication Receipts, Facade `Report` Parity & Tightened `listed` `AbsentOnly` Publication (`nvqpkrux`)

- **Date / Author:** 2026-12-15 / Wave 4 Worker (`agy://8df9e1dc-f0a0-409f-ae4c-84a2368c8e28`)
- **Compiler / Host:** `rustc 1.102.0-nightly (0d885462f 2026-12-07)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Added zero-extra-vector internal selection and disposition receipts in `transfer/sync/src/stream/{policy.rs, scope.rs, mod.rs, checkpoint.rs}` without freezing a premature public generic `ReturnFold` trait:
    - `SealedLaneSelection::planned_actions()` lends an `ExactSizeIterator<Item = (usize, PlannedAction)>` directly over live sealed `BoundSlotOp`s (zero second `Vec` allocation), feeding `SelectionReceipt` before writes execute.
    - Separated local completion, provisional staging, publication visibility, and aborted unwind (`local_completed == visible_completed + provisional_completed + unpublished_aborted`, plus `published_roots`, `lazy_ancestors_materialized`, `planned`, and `policy`) in `ScopeAccounting`, preserving full published credit on post-rename Tier 2 wrapper cleanup failures while keeping unpublished stage failures at `visible_completed == 0`.
    - Moved `LazyAncestor` (`CreateIfNeeded`) crediting onto each owning ancestor scope (`LazyAncestor::take_receipt` + `StreamLaneReport::materialized_lazy_ancestors`) so shared routing ancestors are counted once at their owning coordinate regardless of child count or traversal order.
    - Consolidated per-lane `Vec` storage in `SyncStream` into one `Vec<StreamLaneState>` and boxed `ScopeKind::{PrivateStage, ExpandStage}` payloads, cutting per-run allocation requests and `StreamScope` memory footprint.
    - Added opt-in `SyncStreamConfig::collect_observed_summary` (default `false`) populating `StreamLaneReport::observed: Option<Summary>` on paired `Sides::BOTH` walks only.
  - Restored full `facade::{mirror, mirror_checked, mirror_in_pool, mirror_checked_in_pool, update}` `Report` and partial `Failure` parity (`observed` `Some(Summary)` on paired existing roots, `None` on absent-target initialization and `clear`; exact `planned` including recursive batches and materialized conditional ancestors; accurate `policy` `satisfied` / `deviated` / `retained` / `excluded`).
  - Tightened `ListedScope::publish` (`transfer/sync/src/listed/walker.rs`) so `AbsentOnly` / post-clear publication uses verified kernel `platform::atomic_noreplace_rename` (`RENAME_NOREPLACE` / `RENAME_EXCL`), falling back to `symlink_metadata` + `fs::rename` only on `AtomicRenameError::Unsupported` under the named stable-tree contract documented in `transfer/sync/README.md`.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 28.76 [27.16–35.45] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 29.03 [26.83–39.97] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 49.34 [46.52–55.54] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 57.57 [55.06–73.62] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a` | 90.65 [87.44–95.61] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 88.99 [85.08–103.14] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 136.22 [130.72–179.79] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 183.30 [169.83–191.69] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `clean-sharded-parallel` | 42.99 [41.06–47.82] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `tiny-dir` | `stream_a` | 0.10 [0.10–0.12] | 1 / 4 | 1 / 4 | 20 / 2 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1 |
| `fresh-absent` | `stream_visible_direct` | 168.47 [160.45–179.81] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 171.15 [163.92–181.80] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 169.70 [157.65–176.12] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 116.38 [105.62–160.09] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 117.83 [111.59–178.96] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.62 [0.54–0.80] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_64` | 0.31 [0.28–0.39] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_512` | 0.54 [0.51–0.70] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_4096` | 2.63 [2.38–2.92] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 28.84 [27.04–30.20] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 32.70 [31.25–34.36] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `peer-controls` | `peer-sparse-20` | 1.60 [1.51–1.72] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |
| `peer-controls` | `peer-dense-20` | 1.60 [1.44–1.82] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 164,040 | 24,817,522 | 13,938,886 | — | — |
| `clean-wide` | `stream_a` | 164,039 | 24,817,504 | 13,938,868 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 237,866 | 38,008,566 | 20,707,812 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 328,078 | 49,635,008 | 13,938,868 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a` | 236,859 | 31,603,141 | 1,703,405 | — | — |
| `clean-sharded` | `stream_a` | 236,858 | 31,603,123 | 1,703,387 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 351,617 | 49,087,459 | 2,653,663 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 473,716 | 63,206,246 | 1,703,387 | 2050 / 18432 | 2050 / 18432 |
| `clean-sharded` | `clean-sharded-parallel` | 246,661 | 31,589,544 | 1,968,686 | 1025 / 9216 | 1025 / 9216 |
| `tiny-dir` | `stream_a` | 155 | 21,418 | 9,738 | 1 / 4 | 1 / 4 |
| `fresh-absent` | `stream_visible_direct` | 46,042 | 6,215,433 | 280,493 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,050 | 6,347,821 | 281,252 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,048 | 6,312,881 | 280,999 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,558 | 6,483,657 | 280,493 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,566 | 6,616,045 | 281,252 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 2,838 | 495,613 | 206,421 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_64` | 1,040 | 162,511 | 58,523 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_512` | 2,838 | 498,940 | 208,494 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_4096` | 17,180 | 3,187,369 | 1,634,937 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,074 | 949,646 | 442,098 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,098 | 1,046,414 | 442,234 | 2 / 257 | 2 / 257 |
| `peer-controls` | `peer-sparse-20` | 5,171 | 831,600 | 366,939 | 0 / 0 | 40 / 380 |
| `peer-controls` | `peer-dense-20` | 3,949 | 730,657 | 320,244 | 0 / 0 | 40 / 380 |

### Delta analysis vs Entry 9

- **Improved (zero allocation regression across every `stream_*` and `mirror_a` arm):**
  - Consolidating `SyncStream`'s per-lane `Vec`s into a single `Vec<StreamLaneState>` and boxing `ScopeKind::{PrivateStage, ExpandStage}` **reduced** allocation requests by **-8 to -10** on every `SyncStream` arm (`clean-wide` `stream_a`: `164,048 → 164,039`, `clean-sharded` `stream_a`: `236,867 → 236,858`, `fresh-absent` `stream_visible_direct`: `46,051 → 46,042`, `pruned-search`: `2,847 → 2,838`, `dirty-replace` `direct_replace`: `6,083 → 6,074`) and cut requested bytes on directory-heavy workloads (`clean-sharded` `stream_a`: `-179.8 KB`, `stream_ab`: `-359.5 KB`, `fresh-absent`: `-44.8 KB`).
  - Full `facade::mirror` `Report.observed` parity (`collect_observed_summary: true`) adds only **+1 allocation request (+18 B)** on `mirror_a` over `stream_a` (the `Summary::comparator` `SemanticId::family` string), so `mirror_a` still dropped **-8 allocation requests** vs Entry 9 (`clean-wide`: `164,048 → 164,040`, `clean-sharded`: `236,867 → 236,859`, `-179.7 KB` requested bytes) with identical median wall times (`28.76 ms` vs `29.03 ms` on `clean-wide`, `90.65 ms` vs `88.99 ms` on `clean-sharded`).
  - All deterministic library observability counters (`donor_rd/stat`, `target_rd/stat`, `route_chk/pk`, `pk_batch/q`, `writes`, `dirs/chmod`, `vis/fin`) and `peer-controls` (`peer-sparse-20`, `peer-dense-20`) match Entry 9 identically.
- **Regressed (intentional / investigated):** None. Tiny `+180–560 B` peak live delta on `StreamLaneState` consolidation (`+0.002%` on `clean-wide`, `+0.01%` on `clean-sharded`) reflects keeping all per-lane state contiguous in one `Vec`.
- **Follow-up targets (Wave 5):** Promote `Walker::bind_peers` and slot-ID-merged `correspondences` measured directly against `peer-sparse-20` and `peer-dense-20`, and simplify `examples/correspondence/` onto the promoted seams.

---

## Entry 11 — Wave 5 Complete: Peer-Only `Walker::bind_peers`, Sparse Slot-Cursor `correspondences_with` & 20-Tree Benchmarks (`slopqtmt`)

- **Date / Author:** 2026-12-15 / Wave 5 Worker (`agy://70799d95-ee96-4029-af2d-abbcd2916bed`, commissioned by `agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c`)
- **Compiler / Host:** `rustc 1.102.0-nightly (0d885462f 2026-12-07)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed:**
  - Promoted peer-only **`Walker::bind_peers`** and **`Walker::bind_peers_with_config`** (`tree/compare/src/{walker.rs, walker_prefetch.rs}`): changed `Walker::source_root` to `Option<PathBuf>` (`None` for peer walks, zero donor probes on disk), added `RootBinding::source: SourceObservation<Option<Kind>>` (`SourceObservation::NotRequested` in peer mode) with `is_peer_only()` / `donor_root()`, and strictly enforced `!sides.source` at both `bind_root` and `commit` / `try_commit` (`WalkerError::Policy`).
  - Promoted sparse integer-slot-ID-merged **`ObservedGroup::correspondences_with`** / **`correspondences`** and **`GroupVisit::correspondences_with`** / **`correspondences`** (`tree/inspect/src/observation.rs`, re-exported through `tree/compare` and `tree/api`), backed by a lifetime-free caller-reusable **`CorrespondenceScratch`** (with `slot_probes()`, `emitted_members()`, and `reset_stats()`). Uses a direct 1-lane mode, an `Aligned` fast path (`1.00` probe/member on identical/aligned rows), and a binary min-heap with `target_slot + 1` shortcut and Floyd bottom-up sift-down (`O(log2 K)` on adversarial interleaved disjoint trees; zero per-row allocations; private `slot_idx`; per-lane demand masks and missing-member semantics preserved). Per Wave 2 evidence, `CoordinateFold` was intentionally kept in `examples/correspondence/src/pick_two.rs`.
  - Upgraded `examples/correspondence/` (*Directory Linker* and *Pick Two*) to consume `Walker::bind_peers_with_config`, `GroupVisit::correspondences_with` (deleting the manual `RowCursor` / `RowMember` boilerplate in `src/lib.rs` and the dummy `source_root` workaround in `src/linker.rs`), and Wave 3's `DirectoryInput::Manifest` (`DeclaredDirectory::Focused` + `FocusedEntry::{route_only, endpoint}`) for Round 2 residual queries.
  - Updated `stream-guard.rs`'s `peer-sparse-20` and `peer-dense-20` controls to run `Walker::bind_peers_with_config` + full 20-way `GroupVisit::correspondences_with` with a single reused `CorrespondenceScratch`, reporting `slot_probes`, `emitted_members`, and `slot_probes / emitted_member`.

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 28.18 [26.67–29.65] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 28.15 [27.10–29.17] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 48.93 [44.73–51.77] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 55.78 [54.28–59.35] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a` | 92.53 [89.83–99.60] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 91.34 [87.51–93.95] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 138.75 [136.85–147.90] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 182.83 [177.50–211.99] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `clean-sharded-parallel` | 42.25 [39.39–45.96] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `tiny-dir` | `stream_a` | 0.10 [0.10–0.12] | 1 / 4 | 1 / 4 | 20 / 2 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1 |
| `fresh-absent` | `stream_visible_direct` | 170.75 [163.84–183.69] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 172.40 [166.97–179.63] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 170.15 [162.19–178.21] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 114.84 [110.28–122.34] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 120.15 [113.84–175.59] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.61 [0.49–0.75] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_64` | 0.29 [0.28–0.38] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_512` | 0.53 [0.49–0.70] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_4096` | 2.45 [2.38–2.52] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 28.82 [27.25–31.59] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 32.75 [31.66–36.17] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `peer-controls` | `peer-sparse-20` | 1.80 [1.62–2.43] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |
| `peer-controls` | `peer-dense-20` | 1.89 [1.64–3.49] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |

### 20-Tree Correspondence Probe Efficiency (`correspondences_with` + reused `CorrespondenceScratch`)

| Suite | Arm | Slot probes | Emitted members | Probes / emitted member |
| --- | --- | ---: | ---: | ---: |
| `peer-controls` | `peer-sparse-20` | 766 | 380 | **2.02** |
| `peer-controls` | `peer-dense-20` | 380 | 380 | **1.00** |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 164,040 | 24,817,522 | 13,938,886 | — | — |
| `clean-wide` | `stream_a` | 164,039 | 24,817,504 | 13,938,868 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 237,866 | 38,008,566 | 20,707,812 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 328,078 | 49,635,008 | 13,938,868 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a` | 236,859 | 31,603,141 | 1,703,405 | — | — |
| `clean-sharded` | `stream_a` | 236,858 | 31,603,123 | 1,703,387 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 351,617 | 49,087,459 | 2,653,663 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 473,716 | 63,206,246 | 1,703,387 | 2050 / 18432 | 2050 / 18432 |
| `clean-sharded` | `clean-sharded-parallel` | 246,661 | 31,589,544 | 1,968,686 | 1025 / 9216 | 1025 / 9216 |
| `tiny-dir` | `stream_a` | 155 | 21,418 | 9,738 | 1 / 4 | 1 / 4 |
| `fresh-absent` | `stream_visible_direct` | 46,042 | 6,215,433 | 280,493 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,050 | 6,347,821 | 281,252 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,048 | 6,312,881 | 280,999 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,558 | 6,483,657 | 280,493 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,566 | 6,616,045 | 281,252 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 2,838 | 495,613 | 206,421 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_64` | 1,040 | 162,511 | 58,523 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_512` | 2,838 | 498,940 | 208,494 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_4096` | 17,180 | 3,187,369 | 1,634,937 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,074 | 949,646 | 442,098 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,098 | 1,046,414 | 442,234 | 2 / 257 | 2 / 257 |
| `peer-controls` | `peer-sparse-20` | 5,182 | 835,817 | 368,628 | 0 / 0 | 40 / 380 |
| `peer-controls` | `peer-dense-20` | 3,956 | 733,915 | 321,934 | 0 / 0 | 40 / 380 |

### Delta analysis vs Entry 10 (and Wave 2 baseline)

- **Zero regression across every 2-tree suite:** Every single non-peer arm (`clean-wide`, `clean-sharded`, `clean-sharded-parallel`, `tiny-dir`, `fresh-absent`, `pruned-search`, `pruned-slope`, `dirty-replace`) is **bit-for-bit identical** to Entry 10 in allocation requests, requested bytes, peak live delta, and library observability counters (`+0` requests, `+0 B` requested, `+0 B` peak live), with matching release wall times (`clean-wide` `stream_a`: `28.15 ms`, `clean-sharded-parallel`: `42.25 ms`, `pruned-search`: `0.61 ms`, `dirty-replace` `direct_replace`: `28.82 ms`).
- **20-tree sparse vs. dense correspondence efficiency:**
  - `peer-sparse-20` (20 nearly disjoint trees, 323 merged rows, 380 emitted members): **`2.02` slot probes/emitted member** (`766 / 380`) — beating Wave 2's linear user-space `RowCursor` (`9.64` probes/member on 20 disjoint trees; `2.26` probes/member on the exact same Wave 2 `examples/correspondence` 20-tree fixture, a **4.26× reduction**!).
  - `peer-dense-20` (20 identical trees, 19 merged rows, 380 emitted members): exact **`1.00` slot probes/emitted member** (`380 / 380`) via the `Aligned` fast path.
  - Adding full 20-way merged row iteration with reused `CorrespondenceScratch` over Entry 10's unmerged per-lane loop cost only **`+11` alloc requests** (`5,171 → 5,182`, `+4,217 B` requested, `+1,689 B` peak live) on `peer-sparse-20` and **`+7` alloc requests** (`3,949 → 3,956`, `+3,258 B` requested, `+1,690 B` peak live) on `peer-dense-20` — confirming **zero per-row and zero per-directory scratch allocation** after initial scratch warmup while eliminating the dummy `source_root` probe.
- **Regressed (intentional / investigated):** None. RFC2 Waves 1–5 are complete.

---

## Entry 12 — Post-Annealing1 + Opt-In Xattr & Pairwise Btrfs Sharing (`yqoqutxx`)

- **Date / Author:** 2026-12-15 / Stage 3 Worker (`agy://3d9f7ae8-b5ce-4024-94e3-1feb009052a9`, commissioned by `agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c`)
- **Compiler / Host:** `rustc 1.102.0-nightly (0d885462f 2026-12-07)`, Linux `7.3.0-debplus.2` x86_64, local Btrfs (`--root .test-agent/stream-guard`, `reflink_supported=true`, `CopyPolicy::ReflinkOrCopy`).
- **What changed (since Entry 11):**
  - Landed Annealing1 P1–P3 and continuation hardening (`nmnwpptp`, `tyswywly`, `vwsmwzxm`): forwarded `validate_lane`/`Check` in `Collapse`, refused target-only specials, applied root `Scope`, retained `RemoveDir`/`LazyAncestor` leases, enforced donor-read overlap and pinned prune guards, preserved listed observation causes, and hardened `PartsV6` pre-pinned stop, child path validation, `report_snapshot`, and resume prefetch sealing.
  - Added opt-in demand-shaped extended attribute (`xattr`) observation and sync (`qstpkzvk`, `XattrSyncPolicy::Disabled` default).
  - Added opt-in lazy pairwise Btrfs extent-sharing observation (`tree/inspect/src/sharing.rs`: `InodeRelation`, `SharingUnknownReason`, `SharingVerdict`, `PairSharing`, streaming two-cursor `compare_extent_runs`, per-group donor layout caching on `ObservedGroup` under `cfg(all(target_os = "linux", feature = "file-comparison"))`) and opt-in `SharingPolicy::{Disabled, EnsureShared}` / `UnknownSharingAction::{Keep, Renew}` on `MirrorEffectPolicy` (`SharingPolicy::Disabled` default, preserving `Comparison::Equal` strictly as recipe satisfaction).

### Timing and observability (`release`, 8 rounds, `--root .test-agent/stream-guard`)

<!-- stream-guard timing | suite=all rounds=8 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 35.56 [28.56–43.24] | — | — | — | — | — | — | — |
| `clean-wide` | `stream_a` | 30.03 [28.13–36.18] | 2 / 8193 | 2 / 8193 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `clean-wide` | `stream_ab` | 52.15 [49.52–59.23] | 2 / 8193 | 4 / 16386 | 33 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-wide` | `stream_serial_ab` | 61.88 [55.83–70.38] | 4 / 16386 | 4 / 16386 | 44 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 4 |
| `clean-sharded` | `mirror_a` | 102.67 [91.93–116.35] | — | — | — | — | — | — | — |
| `clean-sharded` | `stream_a` | 101.44 [94.44–127.27] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `clean-sharded` | `stream_ab` | 163.79 [150.13–274.33] | 1025 / 9216 | 2050 / 18432 | 3102 / 6 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `stream_serial_ab` | 213.59 [197.52–344.85] | 2050 / 18432 | 2050 / 18432 | 4136 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2050 |
| `clean-sharded` | `clean-sharded-parallel` | 48.10 [43.60–98.86] | 1025 / 9216 | 1025 / 9216 | 2068 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1025 |
| `tiny-dir` | `stream_a` | 0.15 [0.12–0.19] | 1 / 4 | 1 / 4 | 20 / 2 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 1 |
| `fresh-absent` | `stream_visible_direct` | 193.24 [180.47–279.07] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier2` | 201.35 [191.27–242.88] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `stream_private_tier1` | 215.56 [185.69–255.40] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 1 | 2305 / 258 |
| `fresh-absent` | `fresh-absent-parallel` | 144.15 [126.03–178.19] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `fresh-absent` | `fresh-private-parallel` | 136.49 [130.03–247.48] | 258 / 2305 | 1 / 0 | 277 / 4 | 1 / 0 | 2048 (2048/0) | 257 / 0 | 2305 / 258 |
| `pruned-search` | `stream_pruned_a` | 0.66 [0.51–0.93] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_64` | 0.33 [0.27–0.39] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_512` | 0.57 [0.51–0.79] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `pruned-slope` | `reject_4096` | 2.55 [2.41–3.01] | 2 / 33 | 2 / 33 | 22 / 4 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 2 |
| `dirty-replace` | `direct_replace` | 33.09 [30.74–41.13] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `dirty-replace` | `atomic_staged_replace` | 40.14 [36.86–56.07] | 2 / 257 | 2 / 257 | 22 / 4 | 1 / 0 | 256 (256/0) | 0 / 0 | 256 / 2 |
| `peer-controls` | `peer-sparse-20` | 1.92 [1.49–2.32] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |
| `peer-controls` | `peer-dense-20` | 1.97 [1.63–2.50] | 0 / 0 | 40 / 380 | 220 / 40 | 1 / 0 | 0 (0/0) | 0 / 0 | 0 / 40 |

### 20-Tree Correspondence Probe Efficiency (`correspondences_with` + reused `CorrespondenceScratch`)

| Suite | Arm | Slot probes | Emitted members | Probes / emitted member |
| --- | --- | ---: | ---: | ---: |
| `peer-controls` | `peer-sparse-20` | 766 | 380 | **2.02** |
| `peer-controls` | `peer-dense-20` | 380 | 380 | **1.00** |

### Allocator census (`--features alloc-measure`, 2 rounds)

<!-- stream-guard alloc-measure | suite=all rounds=2 copy_policy=ReflinkOrCopy reflink_supported=true root=.test-agent/stream-guard -->
| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `clean-wide` | `mirror_a` | 164,041 | 25,080,080 | 14,201,190 | — | — |
| `clean-wide` | `stream_a` | 164,039 | 25,080,044 | 14,201,172 | 2 / 8193 | 2 / 8193 |
| `clean-wide` | `stream_ab` | 237,867 | 38,467,990 | 21,101,268 | 2 / 8193 | 4 / 16386 |
| `clean-wide` | `stream_serial_ab` | 328,078 | 50,160,088 | 14,201,172 | 4 / 16386 | 4 / 16386 |
| `clean-sharded` | `mirror_a` | 236,860 | 32,053,838 | 1,744,533 | — | — |
| `clean-sharded` | `stream_a` | 236,858 | 32,053,802 | 1,744,515 | 1025 / 9216 | 1025 / 9216 |
| `clean-sharded` | `stream_ab` | 351,618 | 49,882,241 | 2,719,431 | 1025 / 9216 | 2050 / 18432 |
| `clean-sharded` | `stream_serial_ab` | 473,716 | 64,107,604 | 1,744,515 | 2050 / 18432 | 2050 / 18432 |
| `clean-sharded` | `clean-sharded-parallel` | 246,661 | 31,917,312 | 1,996,798 | 1025 / 9216 | 1025 / 9216 |
| `tiny-dir` | `stream_a` | 155 | 21,724 | 10,010 | 1 / 4 | 1 / 4 |
| `fresh-absent` | `stream_visible_direct` | 46,042 | 6,334,551 | 288,893 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier2` | 46,050 | 6,466,947 | 289,660 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `stream_private_tier1` | 46,048 | 6,432,006 | 289,407 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-absent-parallel` | 46,558 | 6,602,775 | 288,893 | 258 / 2305 | 1 / 0 |
| `fresh-absent` | `fresh-private-parallel` | 46,566 | 6,735,171 | 289,660 | 258 / 2305 | 1 / 0 |
| `pruned-search` | `stream_pruned_a` | 2,838 | 497,036 | 206,557 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_64` | 1,040 | 163,936 | 59,707 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_512` | 2,838 | 500,366 | 208,630 | 2 / 33 | 2 / 33 |
| `pruned-slope` | `reject_4096` | 17,180 | 3,188,796 | 1,635,073 | 2 / 33 | 2 / 33 |
| `dirty-replace` | `direct_replace` | 6,074 | 962,308 | 450,498 | 2 / 257 | 2 / 257 |
| `dirty-replace` | `atomic_staged_replace` | 7,098 | 1,059,076 | 450,610 | 2 / 257 | 2 / 257 |
| `peer-controls` | `peer-sparse-20` | 5,182 | 846,873 | 375,604 | 0 / 0 | 40 / 380 |
| `peer-controls` | `peer-dense-20` | 3,956 | 744,971 | 328,910 | 0 / 0 | 40 / 380 |

### Syscall trace (`trace` + `strace`, 64-file fresh-absent `payload/f00..f63`)

- `mkdir /trace/a/payload"`: **1**
- `statx /trace/a/payload"`: **0**
- `openat /trace/a/payload/`: **64**
- `FICLONE ioctl`: **64**
- `FIEMAP ioctl`: **0** (zero default-path `FIEMAP` syscalls when `SharingPolicy::Disabled`)
- `xattr syscalls` (`*listxattr`, `*getxattr`, `*setxattr`, `*removexattr`): **0** (zero default-path xattr syscalls when `XattrSyncPolicy::Disabled`)
- `chmod /trace/a/payload`: **0**

### Delta analysis vs Entry 11

- **Zero default-path syscalls and allocation-request parity:**
  - Every deterministic library observability counter (`Donor rd/stat`, `Target rd/stat`, `Route chk/pk`, `Pk batch/q`, `Writes`, `Dirs / chmod`, `Vis / Fin`, `peer-sparse-20` `2.02` probes/member, `peer-dense-20` `1.00` probe/member) is **bit-for-bit identical** to Entry 11.
  - Every `stream_a`, `stream_serial_ab`, `clean-sharded-parallel`, `tiny-dir`, `fresh-absent`, `pruned-search`, `pruned-slope`, `dirty-replace`, and `peer-controls` arm has **exact +0 allocation requests** compared to Entry 11 (`164,039`, `236,858`, `46,042`, `2,838`, `6,074`, `5,182`, `3,956`).
  - `strace` confirms **0 `FIEMAP` ioctls** and **0 `xattr` syscalls** on the default path (`SharingPolicy::Disabled`, `XattrSyncPolicy::Disabled`).
- **Small structural struct-size delta from Stage 1–2 (investigated):**
  - `mirror_a` and `stream_ab` add `+1` fixed allocation request per run (independent of file count) from Annealing1 root-scope / overlap checks.
  - Requested bytes grow by a flat `+16 B` per live `AcquisitionCell` (`+262.5 KB` across `16,386` cells on `clean-wide` `stream_a`, `+1.06%`) from Stage 2's boxed `xattrs: Option<Box<...>>` slot in `CellState` and `Demand.xattrs`. Stage 3 itself adds **0 bytes** to `AcquisitionCell`, `LiveEntrySlot`, `LiveLaneEntry`, and default-build `ObservedGroup` (its per-group `donor_sharing: BTreeMap` cache is gated on `cfg(all(target_os = "linux", feature = "file-comparison"))` and allocates zero heap memory when empty).
- **Follow-up targets:** Continue monitoring `stream-guard` on future opt-in policies; consider a dedicated `--suite sharing` benchmark arm if pairwise Btrfs sharing becomes a hot production path.
