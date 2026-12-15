---
type: ArchitectureAssessment
title: "Overnight session assessment, plain-English pairwise Btrfs guide, and keep-or-drop review"
description: "Cap-off morning handoff covering the complete RFC1, RFC2, and overnight Stages 1–3 commit arc, Entry 8–12 performance and zero-overhead ledger, a plain-English explanation of pairwise Btrfs extent sharing, an unsentimental keep-or-drop review of opt-in xattr and sharing support with exact jj rollback commands, and the remaining jj-waltz track."
resource: /design/architecture/overnight-session-assessment0.gem4cm.md
status: proposed
generated: { by: "model:google/gemini-4-carbon#medium", at: "2026-12-15" }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: "Parent session coordinating RFC1 0.13.0 cutover, RFC2 Waves 1–5, and overnight Stages 1–4."
  - resource: "agy://b97593d7-caf6-47bb-a005-c95ea886a5ad"
    title: "Stage 4 subagent authoring the overnight session assessment, plain-English pairwise Btrfs guide, and keep-or-drop review."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: eb54db01
    title: "Verified Entry 8–12 timing, allocator-census, 20-tree probe, and strace syscall ledger."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    revision: 2ee56d7f
    title: "Accepted RFC2 refinements and five-wave build plan."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    revision: 1186a0e9
    title: "Post-0.13 annealing review whose P1–P3 and continuation findings drove Overnight Stage 1."
  - resource: /design/architecture/post-013-fronts-and-leans0.gem4ch.md
    revision: fb34bcb6
    title: "Post-0.13 strategic fronts and jj-waltz bottleneck attribution."
  - resource: /tree/inspect/src/sharing.rs
    revision: eb54db01
    title: "Pairwise Btrfs extent-sharing types, streaming comparator, and live FIEMAP probe."
  - resource: /tree/observe/src/xattr.rs
    revision: a0c07c01
    title: "Opt-in strict no-follow extended attribute observation types and Linux/macOS implementation."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: eb54db01
    title: "XattrSyncPolicy, SharingPolicy, UnknownSharingAction, and MirrorEffectPolicy lowering."
---

# Overnight Session Assessment, Plain-English Pairwise Btrfs Guide, and Keep-or-Drop Review

This assessment closes out the autonomous build run in `diff-dirs`, maps every landed commit from the initial *"design or work?"* orientation through RFC1, RFC2, and Overnight Stages 1–3, explains **pairwise Btrfs extent sharing** in plain English, and gives an unsentimental **keep-or-drop** review of the two optional overnight features (`xattr` and pairwise Btrfs sharing) with exact non-destructive `jj` rollback recipes.

---

## 1. Executive Overview & Full Session Commit Map

### The Complete Arc

When the session began (*"where are we — design or work?"*), `diff-dirs` had a proven architecture draft (`assessment-first-rfc0`) and eight coexisting legacy traversal/sync engines. Across three coherent phases, the repository completed the whole-engine `0.13.0` replacement, delivered all five RFC2 correspondence/traversal/receipt waves, closed every `annealing1` correctness/continuation defect, and added two strictly opt-in auxiliary capabilities (`xattr` and pairwise Btrfs extent sharing) verified for zero default-path syscalls.

| Phase | Change / Commit | Deliverable & Verified Outcome |
| --- | --- | --- |
| **RFC1 · `0.13.0` Core (Slices 1–3 + Bucket A)** | `nkxxompz` (`ffe70bae`) .. `mvmxnksp` (`ca000fc9`) | Observation-driven `Walker` + `SyncStream`, explicit `WriteOperation` root binding, lazy child scopes (`-31%` to `-46%` peak live memory), slot-bound `SelectionBuilder` (zero-alloc `Keep`), `WriteAccess` caching (`64 → 0` parent `statx`), inert default faults, and workspace-native `stream-guard`. |
| **RFC1 · Slice 4 & Escape Hatches** | `kwpruwuq` (`e3b7b92e`), `szyqqoto` (`23a1267d`), `ozylqynr` (`1de71632`), `lwrynqxx` (`11161086`) | Two-tier `PreferPrivate` + verified `atomic_noreplace_rename` (`renameat2(RENAME_NOREPLACE)`), bounded `ParallelLeafWorkers` (`-32%` to `-34%` `fresh-absent` wall time), bounded `J`/`K`+1 `WalkerPrefetch` (`-53%` `clean-sharded`), and opt-in `SyncStream` escape hatches. |
| **RFC1 · Slice 5A Cutover & API Polish** | `vkzqmmrk` (`a80d5179`), `qntnrnzk` (`cf5dadf5`), `wqmkqmql` (`2e2ec856`), `lmwptmnq` (`3687a7b3`), `rrmoyswo` (`f0c6a150`) | **`-24,775` (`-24.8k`) net lines** across Slice 5A (`+3,531 / -28,306`), **all 8 legacy schedulers retired** (0 `rg` hits), `0.13.0` provider version bump, `SelectionBuilder::preview`, explicit `VisibleDirect`, `LaneError::is_abort`, and `donor_paired_listings` / `donor_opaque_listings` split. |
| **RFC2 · Design & Acceptance** | `vypwlons` (`4a55d235`), `vlqvmnok` (`ca8c1b7e`), `ovkmuryr` (`fb34bcb6`), `lullqttn` (`9bb2cf88`), `kmskmkqq` (`2ee56d7f`) | Zoomed-out acid test, RFC2 proposal, strategic fronts & inspectable leans, last-call challenge, and accepted five-wave build plan ([`rfc2-acceptance0.gem4ch.md`](rfc2-acceptance0.gem4ch.md)). |
| **RFC2 · Wave 1** | `nrovlrsq` (`f41893c2`) | Recovered 25 `file-comparison` `recipe_observation_tests` invariants onto `observe_group` and repaired stale `0.12` crate docs and examples. |
| **RFC2 · Wave 2** | `toqymook` (`9b44c473`) | Built runnable **Pick Two** and **Directory Linker** correspondence specimens + multi-round residual queries in [`examples/correspondence/`](/examples/correspondence/README.md) directly against `0.13.0`. |
| **RFC2 · Wave 3** | `otyrqssv` (`2243ed8c`) | Per-admitting-target early admission (`-65.1%` `pruned-search` allocs, flat `4.00` allocs/rejected pair slope, `0` `tree/inspect` allocs on rejected siblings) and focused traversal (`DeclaredDirectory::{Focused, PhysicalShallow, PhysicalSubtree}` + `DeclaredRole::RouteOnly`). |
| **RFC2 · Wave 4** | `nvqpkrux` (`25bdf9e5`) | Zero-extra-vector internal publication/disposition receipts, full `facade::mirror` / `update` `Report` parity (`observed` + `planned` vs `applied`), and `listed` `AbsentOnly` publication tightened onto `atomic_noreplace_rename`. |
| **RFC2 · Wave 5** | `slopqtmt` (`409a8360`) | Promoted peer-only `Walker::bind_peers` (zero donor probe) and sparse slot-cursor `correspondences_with` + `CorrespondenceScratch` (`2.02` slot probes/emitted member on 20 nearly disjoint trees; `1.00` on 20 identical trees). |
| **Overnight Stage 1 · `annealing1` P1** | `nmnwpptp` (`169cf30c`) | Forwarded `validate_lane` / `Check` inside `Collapse`, refused target-only specials, and applied root `Scope` (`10` files, `+630 / -22`). |
| **Overnight Stage 1 · `annealing1` P2–P3** | `tyswywly` (`e4851e46`) | Retained `RemoveDir` and `LazyAncestor` permission leases (`0550` ancestors), closed donor-read overlap, enforced pinned prune guard, and preserved listed observation cause (`6` files, `+864 / -38`). |
| **Overnight Stage 1 · Continuation** | `vwsmwzxm` (`d62b2b81`) | Hardened cold-process continuation: pre-pinned step stop, `PartsV6` child path check, `report_snapshot`, and resume prefetch seal (`7` files, `+504 / -35`). |
| **Overnight Stage 2 · Optional `xattr`** | `qstpkzvk` (`a0c07c01`) + `ywyumnyl` (`9d11d5b5`) | Opt-in demand-shaped `xattr` observation (`tree/observe/src/xattr.rs`) and sync (`XattrSyncPolicy::Disabled` default), plus standalone example `Demand.xattrs` fixup (`25 + 3` files, `+2,893 / -77` combined). |
| **Overnight Stage 3 · Optional Pairwise Btrfs Sharing** | `yqoqutxx` (`eb54db01`) | Opt-in lazy pairwise Btrfs `FIEMAP` sharing probe (`tree/inspect/src/sharing.rs`) and proof-qualified sharing repair (`SharingPolicy::Disabled` default; `9` files, `+1,681 / -33` incl. Entry 12 log). |

### Verified Performance & Zero-Overhead Ledger (Entry 8 → Entry 12)

All numbers below come directly from [`cutover-log0.gem4nh.md`](../performance/cutover-log0.gem4nh.md) on local Btrfs (`--root .test-agent/stream-guard`, `CopyPolicy::ReflinkOrCopy`, 100% `FICLONE` reflinks):

| Metric / Workload | Entry 8 (`2e2ec856`, `0.13.0` cutover) | Entry 9 (Wave 3 early admission) | Entry 10 (Wave 4 receipts + facade) | Entry 11 (Wave 5 `bind_peers` + sparse) | Entry 12 (`yqoqutxx`, Stages 1–3) | Net Change (Entry 8 → 12) |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `clean-wide` `stream_a` alloc reqs | `189,984` | `164,048` | `164,039` | `164,039` | **`164,039`** | **`-13.7%`** (`+0` since Entry 10) |
| `clean-wide` `stream_a` requested B | `25.65 MB` | `24.82 MB` | `24.82 MB` | `24.82 MB` | `25.08 MB` | **`-2.2%`** (`+16 B/cell` from Stage 2) |
| `clean-sharded` `stream_a` alloc reqs | `265,703` | `236,867` | `236,858` | `236,858` | **`236,858`** | **`-10.9%`** (`+0` since Entry 10) |
| `clean-sharded` `stream_a` peak live | `1.72 MB` | `1.70 MB` | `1.70 MB` | `1.70 MB` | `1.74 MB` | Flat (`-33.9%` vs Entry 0) |
| `pruned-search` alloc reqs / peak live | `8,154` / `624 KB` | `2,847` / `206 KB` | `2,838` / `206 KB` | `2,838` / `206 KB` | **`2,838` / `207 KB`** | **`-65.2%` reqs / `-66.9%` peak** |
| `fresh-absent` `visible_direct` allocs | `46,048` | `46,051` | `46,042` | `46,042` | **`46,042`** | Flat (`+0` since Entry 10) |
| `dirty-replace` `direct_replace` allocs | `6,893` | `6,083` | `6,074` | `6,074` | **`6,074`** | **`-11.9%`** (`+0` since Entry 10) |
| `peer-sparse-20` probes / member | — | (unmerged) | (unmerged) | **`2.02`** (`766/380`) | **`2.02`** (`766/380`) | **4.26×** better than Wave 2 linear (`9.64`) |
| `peer-dense-20` probes / member | — | (unmerged) | (unmerged) | **`1.00`** (`380/380`) | **`1.00`** (`380/380`) | Exact `Aligned` fast path |
| `trace` (`64` files) `statx` / `FIEMAP` / `xattr` | `0` / — / — | `0` / — / — | `0` / — / — | `0` / — / — | **`0` / `0` / `0`** | **Zero default-path syscalls** |

The headline result: **every single post-`0.13` addition left default-path allocation requests and syscalls untouched or smaller than Entry 8**, and `strace` proves **0 `FIEMAP` ioctls** and **0 `xattr` syscalls** on default syncs (`SharingPolicy::Disabled`, `XattrSyncPolicy::Disabled`).

---

## 2. Plain-English Guide: What Pairwise Btrfs Extent Sharing Actually Is (and Why It Matters)

On a copy-on-write (CoW) filesystem like Btrfs, two separate files can hold identical bytes in two completely different physical ways:

- **Reflinked (`cp --reflink=always` / `FICLONE`):** Two separate directory entries with two separate inodes that point at the **same physical disk blocks**. Editing either file transparently allocates new blocks for only the changed bytes (Copy-on-Write), so the files stay isolated while consuming **zero extra disk space**.
- **Independent copy (`cp`):** Two separate files with identical bytes stored in **different physical disk blocks**, silently consuming double the space.

Pairwise Btrfs extent sharing answers one concrete question for a pair of already-equal files `(donor, target)`:

> *"Do `donor` and `target` actually point at the exact same physical blocks on disk — while keeping separate, private inodes so editing `target` cannot corrupt `donor`?"*

Five intuitions explain the entire design without kernel jargon:

### 1. The Problem: Content Equality ≠ Storage Sharing

Under normal fast sync (`StatKey`, which checks file size and mtime — or even `ExactBytes`), an independent `cp` copy looks **100% `Comparison::Equal`** to a Btrfs CoW reflink. That creates two mirror-image traps:

- **Trap A (ignore disk layout):** If a workspace has gigabytes of duplicated `node_modules` or build artifacts that were accidentally copied instead of reflinked, `mirror` sees `Comparison::Equal` and does nothing — disk space stays wasted forever.
- **Trap B (cram layout into `ComparisonRecipe`):** If you treat unshared blocks as `Comparison::Different`, then every diff summary and audit report falsely claims *"file contents changed"* when not a single byte differed!

Keeping pairwise sharing **outside** `Comparison::Equal` solves both traps cleanly: `Comparison::Equal` continues to mean strictly *"the bytes/recipe match"*, while sharing is an optional, on-demand storage-health check.

### 2. Why Linux's `FIEMAP_EXTENT_SHARED` Flag Alone Is Useless

Linux's `FIEMAP` ioctl returns a flag bit called `FIEMAP_EXTENT_SHARED` (`0x2000`) on each disk extent. Intuitively, people expect that bit to tell them *"this file is shared."* **It cannot answer our question.**

`FIEMAP_EXTENT_SHARED` only means *"at least one other file or snapshot somewhere on the entire filesystem shares this block."* Suppose:

- `donor` is reflinked to Snapshot #1 (physical offset `0x50_0000`) → kernel sets `FIEMAP_EXTENT_SHARED` = true.
- `target` was copied independently and later reflinked to Snapshot #2 (physical offset `0x60_0000`) → kernel **also** sets `FIEMAP_EXTENT_SHARED` = true!

Both files look "shared" according to the flag, yet they share **0 bytes with each other** (`tree/inspect/src/sharing.rs` pins this exact scenario in `two_files_shared_with_different_third_files_are_not_fully_shared`). You can only prove pairwise sharing by comparing the **actual physical disk offsets** of both files.

### 3. What Pairwise `FIEMAP` Actually Checks

When a policy explicitly calls `probe_pair_sharing` on an `Equal` regular file pair `(donor, target)`:

1. **Same address space first (`LayoutDomain`):** Opens both regular files and verifies they live on the same Btrfs mount and filesystem UUID. Identical physical numbers on two different filesystems mean nothing and immediately return `SharingVerdict::Unknown(SharingUnknownReason::DifferentLayoutDomain)`.
2. **Walk both extent maps side by side (`compare_extent_runs` / `compare_extent_streams`):** Steps through logical offsets `[0..len)` on both files together, verifying every allocated byte maps to the exact same physical byte address (and holes align with holes).
3. **Handles split vs. coalesced extents cleanly:** If `donor` has one contiguous `8 KiB` extent at `0x10_0000` and `target` records two adjacent `4 KiB` extents (`0x10_0000` and `0x10_1000`), the two-cursor comparator slices overlapping runs and proves `SharingVerdict::FullyShared { shared_bytes: 8192 }`. If `target` had a `4 KiB` CoW edit in the tail, it reports exact `SharingVerdict::NotFullyShared { shared_bytes: 12288, unshared_bytes: 4096 }`.
4. **Caches donor extents per group:** When syncing one donor to `N` peer workspaces, `ObservedGroup` caches the donor's normalized extent runs per directory slot so donor `FIEMAP` work is not repeated for every target lane.

### 4. Why `InodeRelation` and `Vacuous*` Are Separate From `FullyShared`

Block sharing alone does not tell you whether a file is safe to keep or worth repairing:

- **Hardlinks vs. CoW reflinks (`InodeRelation`):**
  - `InodeRelation::SameInode`: Donor and target are hardlinks to the **exact same `(LayoutDomain, subvolume, inode)`**. They share 100% of blocks, **but editing target silently mutates donor!**
  - `InodeRelation::DistinctMultiplyLinkedInode`: Distinct from donor, but `target.st_nlink > 1` (hardlinked to some *other* path).
  - `InodeRelation::DistinctPrivateInode`: Distinct `(subvolume, inode)` from donor **and** `target.st_nlink == 1`. This is what isolated CoW workspaces actually want. Setting `require_private_inode: true` repairs `SameInode` / `DistinctMultiplyLinkedInode` via `FICLONE` (`privatize_shared_inode`), giving the target its own private inode while keeping 100% physical block sharing.
- **Vacuous files (`VacuousEmpty` and `VacuousSparseHoles`):** A `0`-byte file or an all-hole sparse file has **zero physical data blocks** on disk. Treating them as vacuous prevents pointless repair churn when there are no extents to share.
- **Honest unknowns (`SharingVerdict::Unknown(SharingUnknownReason::UnsupportedMapping)`):** On Btrfs mounts using `compress=zstd` (including this machine's root filesystem), two very common cases do not expose simple raw physical byte offsets via `FIEMAP`:
  1. **Tiny inline files** (e.g., `64 B`) packed directly inside Btrfs metadata leaves (`FIEMAP_EXTENT_DATA_INLINE`), and
  2. **zstd-compressed extents** (`FIEMAP_EXTENT_ENCODED`).
  Rather than guessing or lying, the conservative probe returns `Unknown(UnsupportedMapping)` and lets the caller choose `UnknownSharingAction::Keep` (default: leave untouched, zero churn) or `UnknownSharingAction::Renew` (strict: re-reflink anyway).

### 5. How `Equal` + `NotFullyShared` → `RenewOwned` Works

```mermaid
flowchart LR
    equalLeaf["Regular File Pair: Comparison::Equal"] --> policyGate{"SharingPolicy?"}
    policyGate -- "Disabled (default)" --> keepFast["Keep (0 FIEMAP syscalls)"]
    policyGate -- "EnsureShared" --> fiemapProbe["probe_pair_sharing (donor, target)"]
    fiemapProbe --> inodeCheck{"require_private_inode & inode != DistinctPrivateInode?"}
    inodeCheck -- "Yes (e.g. SameInode hardlink)" --> renewInode["renew_owned: privatize_shared_inode (FICLONE)"]
    inodeCheck -- "No" --> verdictCheck{"SharingVerdict"}
    verdictCheck -- "FullyShared | VacuousEmpty | VacuousSparseHoles" --> keepShared["Keep (0 writes)"]
    verdictCheck -- "NotFullyShared" --> renewShare["renew_owned: repair_btrfs_sharing (FICLONE)"]
    verdictCheck -- "Unknown(reason)" --> unknownAction{"on_unknown?"}
    unknownAction -- "Keep (default)" --> keepUnknown["Keep (0 churn)"]
    unknownAction -- "Renew" --> renewUnknown["renew_owned: repair_unknown_sharing (FICLONE)"]
```

Because repair happens through `builder.renew_owned(...)` rather than `replace_leaf(...)`:
- `Comparison::Equal` stays truthful (`0` content changes in diff summaries).
- The repair is tracked explicitly in `renewed_owned` and `policy.deviated`.
- Re-running the sync on the repaired files proves `FullyShared` + `DistinctPrivateInode` and performs **0 writes**.

---

## 3. Honest Keep-vs-Drop Assessment: Stage 2 (`xattr`) & Stage 3 (`Pairwise Btrfs Sharing`)

Both overnight features are strictly opt-in, default to `Disabled`, and pass full workspace tests. The real question for the morning review is **whether their ongoing maintenance and surface-area cost pays for their actual utility**.

### Feature A: Stage 2 — Optional `diffdir-tree-xattr` (`qstpkzvk` + `ywyumnyl`)

- **Footprint & surface area:**
  - **28 files touched** (`+2,893 / -77` lines across `qstpkzvk` `a0c07c01` and `ywyumnyl` `9d11d5b5`), spanning `tree/observe`, `tree/inspect`, `tree/compare`, `tree/api`, `transfer/sync`, `perf/operation`, and standalone examples (`examples/correspondence`, `examples/reconcile`).
  - **Public types added:** `XattrNamespace::{UserOnly, All}`, `XattrSet`, `XattrObservation::{Supported, Unsupported}`, `read_xattrs_nofollow`, `XattrSyncPolicy::{Disabled, BestEffort, Require}`, `DesiredXattrs`, plus `Demand.xattrs: Option<XattrNamespace>` (a structural field on `Demand`, which is why standalone examples needed `ywyumnyl`).
- **Default-path cost (Entry 12 verified):**
  - **Syscalls:** `0` xattr syscalls (`*listxattr`, `*getxattr`, `*setxattr`, `*removexattr`) when `XattrSyncPolicy::Disabled`.
  - **Allocation requests:** `+0` requests across all `stream_a`, `fresh-absent`, `pruned-search`, `dirty-replace`, and `peer-controls` arms.
  - **Memory footprint:** Adds a flat **`+16 B` per live `AcquisitionCell`** (a boxed `Option<Box<...>>` slot in `CellState`), increasing `clean-wide` `stream_a` requested bytes by `+262.5 KB` (`+1.06%`, `24.82 → 25.08 MB`).
- **Real strengths:**
  - Strictly no-follow (`llistxattr`/`lgetxattr`/`lsetxattr`/`lremovexattr` on Linux, `XATTR_NOFOLLOW` on macOS), handles `ERANGE` races with bounded retries, and cleanly separates `UserOnly` (`user.*`) from `All`.
  - Demand-shaped: only reads/syncs xattrs on entries that need them, with honest `BestEffort` vs. `Require` handling and `PartsV6` checkpoint persistence.
  - Solves a real, already-tracked feature issue (`c5968c30`: `diffdir-tree-xattr`) that general-purpose filesystem sync users eventually expect.
- **Real limitations:**
  - Linux forbids `user.*` xattrs on symlinks (`EPERM`), so non-empty `user.*` xattrs on symlinks map to `Unsupported` (skipped under `BestEffort`, refused under `Require`).
  - Touches `25` crate files (including `Demand` struct layout and `PartsV6` serialization), so it has the wider cross-crate footprint of the two features.
- **Recommendation: KEEP (weak-to-moderate keep, depending on whether you want `diff-dirs` to be a general-purpose sync library).**
  - *Keep it* if you want `diff-dirs` to support general-purpose mirroring beyond `jj-waltz` — the implementation is clean, tested on live Btrfs, costs zero syscalls and zero allocation requests by default, and the `+16 B/cell` (`+1.06%`) memory cost is modest.
  - *Drop it* if you want the leanest possible `Demand` struct and minimum cross-crate surface area focused purely on `jj-waltz` / workspace sync (which does not use xattrs).

### Feature B: Stage 3 — Optional Pairwise Btrfs Extent Sharing (`yqoqutxx`)

- **Footprint & surface area:**
  - **9 files touched** (`+1,681 / -33` lines in `yqoqutxx` `eb54db01`, of which `861` lines are `tree/inspect/src/sharing.rs`, `506` lines are integration tests in `transfer/sync/tests/streaming_sync.rs`, and `99` lines are Entry 12 in `cutover-log0.gem4nh.md`). Very tight, well-isolated footprint!
  - **Public types added:** `InodeRelation`, `SharingUnknownReason`, `SharingVerdict`, `PairSharing`, `classify_inode_relation`, `compare_extent_runs`, `compare_bound_extent_runs`, `SharingPolicy::{Disabled, EnsureShared}`, `UnknownSharingAction::{Keep, Renew}`.
- **Default-path cost (Entry 12 verified):**
  - **Syscalls:** `0` `FIEMAP` ioctls when `SharingPolicy::Disabled`.
  - **Allocation requests:** `+0` requests across every suite.
  - **Memory footprint:** **`0` extra bytes** on `AcquisitionCell`, `LiveEntrySlot`, `LiveLaneEntry`, and default-build `ObservedGroup` (`donor_sharing: BTreeMap` is gated on `cfg(all(target_os = "linux", feature = "file-comparison"))` and allocates zero heap memory when empty).
- **Real strengths:**
  - Architecturally clean: proves why `FIEMAP_EXTENT_SHARED` alone is insufficient, keeps `Comparison::Equal` honest, separates `InodeRelation` (hardlink privatization) from physical block sharing, and handles split vs. coalesced extents and cross-domain safety cleanly.
  - Literally **zero** default-path CPU, memory, or syscall tax, and completely standalone (zero coupling to `Demand` or `xattr`).
- **Real limitations (the honest catch!):**
  - **On `compress=zstd` Btrfs mounts (like this host), real-world compressible files and tiny inline files return `Unknown(UnsupportedMapping)`!** In `transfer/sync/tests/streaming_sync.rs`, the live Btrfs test had to generate deterministic incompressible random bytes (`incompressible_bytes`) just to get uncompressed extents that raw `FIEMAP` can prove `FullyShared`.
  - That means on a `compress=zstd` filesystem, typical source trees (`*.rs`, `*.ts`, `*.json`, `package.json`, small `node_modules` JS files) will mostly come back `Unknown(UnsupportedMapping)` rather than `FullyShared` / `NotFullyShared`! With `on_unknown: Keep` they are skipped (missing real unshared copies of compressible files); with `on_unknown: Renew` they get re-reflinked on **every single run** (churning instead of converging to 0 writes).
  - True compressed-extent pairwise verification on Btrfs would require a deeper kernel/layout primitive (e.g., matching encoded physical extent addresses + disk lengths/offsets carefully without tripping `FIEMAP_EXTENT_ENCODED` false positives, or Btrfs `LOGICAL_INO` / `TREE_SEARCH`).
- **Recommendation: KEEP ONLY IF you want it as a zero-cost foundation for uncompressed/large-binary CoW repair & hardlink privatization — OTHERWISE DROP IT cleanly without regret.**
  - Because its default-path cost is literally `0 B` / `0` syscalls and it is isolated to one module (`sharing.rs`) + a small hook in `policy.rs`, keeping it carries almost zero drag — **provided** you stay clear-eyed that `compress=zstd` mounts limit its live effectiveness to incompressible/uncompressed files and hardlink privatization until compressed-extent matching is ever designed.
  - Conversely, if you prefer not to carry ~1,580 lines of code + tests whose primary live-Btrfs caveat hits `compress=zstd` source files, dropping `yqoqutxx` is a clean single-commit operation.

### Exact Non-Destructive `jj` Rollback Commands

All commits are still local and unpushed. Keep `Stage 1` (`nmnwpptp`, `tyswywly`, `vwsmwzxm` — pure correctness & continuation bug fixes!) unconditionally. For Stage 2 and/or Stage 3, you have two clean non-destructive choices (`jj backout` preserves history with a revert commit; `jj abandon` removes the unpushed commits cleanly while rebasing descendants):

- **Drop Stage 3 (`Pairwise Btrfs Sharing`) only** — completely standalone (`yqoqutxx` has zero downstream code coupling):
  ```sh
  # Option 1 (revert commit, preserves full history):
  jj backout -r yqoqutxx

  # Option 2 (drop unpushed commit cleanly):
  jj abandon yqoqutxx
  ```
- **Drop Stage 2 (`xattr`) only** — **note coupling:** `ywyumnyl` (`9d11d5b5`) initializes `Demand.xattrs` in standalone examples, so dropping Stage 2 must drop **both** `qstpkzvk` and `ywyumnyl` together (note `yqoqutxx`'s `policy.rs` sits right beside Stage 2's `policy.rs` edits, so reverting Stage 2 while keeping Stage 3 may require a small conflict resolution in `transfer/sync/src/stream/policy.rs`):
  ```sh
  # Option 1 (revert commits in reverse order, preserves full history):
  jj backout -r ywyumnyl -r qstpkzvk

  # Option 2 (drop both unpushed Stage 2 commits cleanly):
  jj abandon qstpkzvk ywyumnyl
  ```
- **Drop both Stage 2 and Stage 3** (keeping RFC1, RFC2 Waves 1–5, and all Stage 1 `annealing1` fixes intact):
  ```sh
  # Option 1 (revert all three commits):
  jj backout -r yqoqutxx -r ywyumnyl -r qstpkzvk

  # Option 2 (drop all three unpushed commits cleanly):
  jj abandon qstpkzvk ywyumnyl yqoqutxx
  ```

---

## 4. What Remains Outside `diff-dirs`

Inside `diff-dirs`, the traversal, observation, correspondence, receipt, and hardening work is in a strong, clean state. The largest remaining user-visible payoff now lives **outside `diff-dirs`**, in the decoupled `~/src/jj-waltz` repository:

1. **Pull `diff-dirs` `0.13.0` polish + hardening into `~/src/jj-waltz`:**
   - Adopt `SelectionBuilder::preview`, `donor_paired_listings` / `donor_opaque_listings`, and `LaneError::is_abort` (`f0c6a150`).
   - Pick up the Stage 1 `annealing1` hardening (`nmnwpptp`, `tyswywly`, `vwsmwzxm`), including the `0550` `LazyAncestor` permission-lease fix.
   - Restore `WorkspaceClearObs`'s `dev()` mount-crossing guard and replace `jw add`'s `git check-ignore` subprocess oracle with `FrozenIgnore` (tracked in [`assessment-first-handoff1-jw.gem4nh.md`](assessment-first-handoff1-jw.gem4nh.md) and [`post-013-fronts-and-leans0.gem4ch.md`](post-013-fronts-and-leans0.gem4ch.md)).
2. **Attack `jj-waltz`'s `152`-subprocess JJ bottleneck:**
   - Real end-to-end `jw reseed` measurements already showed `diff-dirs` `ordinary_ms` down to **`12–53 ms`**, while **`152` `jj` CLI spawns (`1,000–1,800 ms`, >85% of total command time)** dominate latency.
   - That work belongs in `~/src/jj-waltz` (see `~/src/jj-waltz`'s `after-cutover0.gpt63a.md` and `jj-lib-rfc0.gpt62sol.md`) — further micro-tuning inside `diff-dirs` cannot move the needle on `jw reseed` until JJ invocation batching / `jj-lib` lands.
3. **Bookmark and push hygiene (operator-gated):**
   - `main` currently remains at `nuwwpquk` (`99ccbb5e`). Once you decide keep-vs-drop on Stage 2 (`xattr`) and Stage 3 (`Pairwise Btrfs Sharing`), advance `main` (and push only when you explicitly direct it).
