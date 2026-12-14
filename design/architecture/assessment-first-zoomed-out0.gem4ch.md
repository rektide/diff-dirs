---
type: ArchitectureAssessment
title: "Acid-testing the 0.13 engine against five paths not taken"
description: "Unsentimental structural shape check of diff-dirs 0.13.0 and jj-waltz Slice 5B: unintended asymmetries, five alternative-architecture acid tests (openat2/dirfd, phase-pipelined dataflow, composable folds/evidence, listed physical-scope unification, and O(dirty) hybrid dirty-set reconciliation), and ranked next bets."
resource: /design/architecture/assessment-first-zoomed-out0.gem4ch.md
status: proposed
generated: { by: "model:google/gemini-4-carbon#high", at: "2026-12-14" }
sources:
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    revision: 58b853b7
    title: "Whole-replacement specification, D1–D4 contracts, and locked operator decisions."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    revision: 1186a0e9
    title: "Post-cutover correctness review (P1–P3 and companion boundary cases, fixed in dd26f6e1..175c9c22)."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    revision: bb2e2d33
    title: "Companion zoomed-out inquiry on cross-tree evidence joins and directory-boundary choice folding."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: 3687a7b3
    title: "Provider Entry 0–8 timing, allocator-census, and syscall measurements."
  - resource: "file:///home/rektide/src/jj-waltz/design/performance/slice5b-cutover-comparison0.gem4nh.md"
    revision: 286a7e63
    title: "End-to-end jj-waltz release benchmarks on local Btrfs isolating JJ subprocess vs. transfer phases."
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/cutover-review0.gpt63a.md"
    revision: 8187dcc1
    title: "Consumer review attributing small-reseed wall-time increase to +26 JJ subprocess launches."
  - resource: /tree/inspect/src/observation.rs
    revision: 175c9c22
    title: "Physical and declared observation domains, native name union, and per-lane demand masking."
  - resource: /tree/compare/src/walker.rs
    revision: 175c9c22
    title: "Unified lending pull DFS engine and bounded J/K+1 Frontier prefetch."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: 175c9c22
    title: "Slot-bound SyncStream driver, SelectionBuilder::preview, and two-tier private publication."
  - resource: /transfer/sync/src/listed/walker.rs
    revision: 175c9c22
    title: "Manifest-bound tracked renewal driver on Walker and remaining ListedScope physical mechanics."
---

# Acid-testing the 0.13 engine against five paths not taken

This document captures the zoomed-out structural review of `diff-dirs` `0.13.0` and its live `~/src/jj-waltz` Slice 5B consumer — stepping back from bugfixes and micro-benchmarks to inspect **the implicit shape we actually built**, challenge it against **five alternative architectures we did not take**, and record the **highest-leverage forward bets** (updated to reflect the `f0c6a150` Tier-1 API polish and `dd26f6e1..175c9c22` `annealing1` correctness fixes).

---

## 1. Implicit Shape Check — What Did We *Actually* Build?

The headline cutover succeeded: all 8 legacy recursion owners collapsed onto `Walker::next_step()`, `-24.8k` net lines retired, `clean-sharded-parallel` runs `2.85×` faster than legacy `mirror`, 12k-file 2-receiver `jw add` dropped by **-50%**, and `jw reseed` ordinary transfer time dropped by **64%–90%** (`1,054.5 → 105 ms` at 12k files; `86 → 26 ms` at 1k files).

Beneath that headline, our **actual structural core** has five defining properties — including **four remaining asymmetries** worth naming plainly:

1. **Synchronous lending pull DFS (`Walker<P, S, A>`) with scoped Rayon bursts:**
   - [`Walker`](/tree/compare/src/walker.rs) is a single-threaded, deterministic, native-byte DFS state machine yielding `Step::{Group, Finish, Cleanup}` and owning per-lane frame state `S` and postorder accumulators `A`.
   - Concurrency is strictly **scoped bursts** joined before `next_step()` returns: within-directory `indexed_map` ([`observation.rs`](/tree/inspect/src/observation.rs)), bounded `J`/`K`+1 read-only [`WalkerPrefetch`](/tree/compare/src/walker_prefetch.rs), and within-directory `apply_parallel_create_leaves` ([`stream/mod.rs`](/transfer/sync/src/stream/mod.rs)). There is no background async runtime, no cross-directory write pipeline, and `peak_queued_prepared == 0`.
2. **One `Walker`, still *two* write executors in `transfer/sync`:**
   - [`SyncStream`](/transfer/sync/src/stream/mod.rs) (~6k LOC across `stream/*`) drives physical mirror, create-only, clear, update, and ordinary `jw add`/`reseed`.
   - [`listed/walker.rs`](/transfer/sync/src/listed/walker.rs) (~1.9k LOC) is a second `Walker` consumer with its own `ListedScope`, `ListedStageSlot`, `tempfile::TempDir` per-directory staging arena, eager child creation, and non-atomic `symlink_metadata` + `fs::rename`. We retired the second *scheduler* (`listed/runner.rs`), **not** the second *physical executor*.
3. **Hardcoded reader accumulator in `SyncStream`:**
   - `Walker<P, S, A>` is generic over postorder accumulator `A`, yet `SyncStream<P, E>` hardcodes `Walker<P, LaneFrame, ReadOnlyCounts>`. Mixed reader+writer cohorts cannot fold a custom audit beside a live writer, and `JwOrdinaryEffect` in `jj-waltz` currently resorts to mutating `AtomicU64` side-effect counters inside `select()` (before `seal()` confirms the whole batch succeeded).
4. **Closed evidence structs (`Demand` & `ComparisonRecipe`):**
   - *(Note: the earlier dry-run gap where `SelectionBuilder` was completely sealed to `SyncStream` is now closed at `f0c6a150` via [`SelectionBuilder::preview`](/transfer/sync/src/stream/policy.rs).)*
   - However, [`Demand`](/tree/inspect/src/acquire.rs) (`attributes`, `literal_link`) and [`ComparisonRecipe`](/tree/inspect/src/recipe.rs) (`stat`, `layout`, `content` → short-circuit `Comparison`) remain closed types. Adding new evidence domains (`diffdir-tree-xattr` or separate Btrfs sharing verdicts) forces touching multiple crates unless factored onto lazy `EnrichableLane` auxiliary probes.
5. **Pre-prune paired `BTreeMap` residue in `observe_group`:**
   - `pruned-search` still performs **`8,154` allocation requests / `1.17 MB`** for `33` observed entries ([`cutover-log0.gem4nh.md`](../performance/cutover-log0.gem4nh.md)), because paired directories still construct `listed_cells` (with full `PathBuf`s per dirent) and insert every name into `union_map: BTreeMap<NativeName, PhysicalBuild>` *before* `ObservationPolicy::names()` prunes them. Only the `!any_target` source-only fast path bypasses `BTreeMap`.

---

## 2. Five Paths-Not-Taken Acid Tests

### Acid Test 1 — Handle-First (`openat2` / `dirfd`-Anchored) vs. Named-Path + `AdmittedRoute`

- **Where Named-Path + `AdmittedRoute` wins:**
  - **Simplicity & cross-platform parity:** Runs on Linux, macOS, and Windows with pure `std` + minimal `rustix` (`renameat2` and opt-in `native-dirent`).
  - **Zero `RLIMIT_NOFILE` pressure:** `O(depth)` [`AdmittedRoute`](/tree/inspect/src/epoch.rs) nodes hold zero FDs, so deep trees and wide `K=64` prefetch arenas never exhaust container/shell FD soft limits (`1024`).
  - **Clean lifecycle symmetry:** Tier 2 wrapper publication (`wrapper/root → final`), `LazyAncestor` chains, `Drop` backstops, and `PartsV6` serialization all work on paths without juggling `OwnedFd` lifetimes across `ChildOpenIntent` and `RemoveDir`.
- **Where it hits real limits:**
  - **Adversarial / non-quiescent TOCTOU:** `AdmittedRoute` checks `symlink_metadata` once per component (`ScopeStable`), while `StreamScope` executes syscalls by path string. A rogue concurrent process swapping an ancestor directory for a symlink after admission can escape confinement (explicitly documented as outside the non-sandbox threat model, but unsuitable for untrusted multi-tenant daemons).
  - **Deep-path kernel VFS dentry walks & `PATH_MAX`:** Every path-based syscall re-walks components from `/` in the kernel VFS (`node_modules/.pnpm/...` at depth 12–15 costs measurable sys CPU, and paths > `4096` bytes hit `ENAMETOOLONG`).
- **Can a Linux `openat2`/`dirfd` backend slot underneath later without an API break?**
  - **Yes — surprisingly cleanly.** Because `AdmittedRoute` already manages an `O(depth)` parent-linked stack (`admit_root` → `admit_child(name)`) and `SelectionBuilder` constructs `LeafPayload` privately inside `transfer/sync`, an optional `Option<Arc<OwnedFd>>` (`O_PATH | O_DIRECTORY | O_CLOEXEC` via `openat2(..., RESOLVE_NO_SYMLINKS | RESOLVE_BENEATH)`) can live inside `AdmittedRoute` on Linux (with automatic path fallback when near `RLIMIT_NOFILE`), driving `fstatat`/`openat`/`mkdirat`/`unlinkat`/`renameat2` internally **without changing `ObservationPolicy` or `EffectPolicy` signatures**.

### Acid Test 2 — Phase-Pipelined Dataflow (`fclones` / `io_uring` / Decoupled Queues) vs. Lockstep Pull `Walker` + `Frontier`

- **Where our shape dominates:**
  - **Warm local NVMe + Btrfs (N1/N2 developer workspaces):** Low syscall RTT (~5–30 µs), tiny bounded memory (`~280 KB–2 MB` peak live delta), deterministic prefix stops, and `WalkerPrefetch` (`J`/`K`+1) + within-dir parallel `FICLONE` (`42 ms` on 8k clean sharded entries; `109 ms` on 2k Btrfs reflinks).
- **Where it hits an architectural ceiling:**
  1. **Cold HDD, NFS, SMB, or FUSE (high RTT / seek-bound):** Target-mutating walks seal `WalkerPrefetch` (`seal_target_prefetch = true`), and `StreamScope` only parallelizes *leaves inside one directory* (no cross-directory write pipeline, no inode/extent-sorted read queue like `fclones`, no `io_uring` submission ring). On 2,000 dirs × 2 files over high-RTT storage, lockstep directory-by-directory execution serializes RTTs.
  2. **Wildly asymmetric multi-receiver cohorts (fast NVMe lane A + slow NFS/FUSE lane B):** Group-lockstep (`peak_live_batches <= 1`) backpressures fast lane A on slow lane B at every directory, unlike detached per-lane queues with bounded donor-batch caching.
  3. **Wide directories with heavy pruning:** Synchronously fixable without async/pipelining by running `names()` pruning during a two-way sorted listing merge *before* allocating `AcquisitionCell`s and `PathBuf`s.

### Acid Test 3 — Trait Monoliths (`ObservationPolicy` + `EffectPolicy`) vs. Composable Layers & Separate Auxiliary Evidence

- **What `jj-waltz` Slice 5B taught us:**
  1. **Preview / execution unity (`[Fixed at f0c6a150]`):** [`SelectionBuilder::preview`](/transfer/sync/src/stream/policy.rs) now exposes read-only `LanePreview<C>` (`PlannedAction` + `PlannedDescent<C>`), allowing `jj-waltz::preview_cohort` to delete its drifted hand-written match table and fold `CreateIfNeeded` / `Collapse` accurately.
  2. **Postorder selection/return fold (`[Next ergonomic seam]`):** Parameterizing `SyncStream<P, E, F = DefaultReturnFold>` with a zero-cost return fold (receiving sealed selections + actual published/retired outcomes on `Step::Finish`) unlocks Astra's **"explain a reconciliation"** consumer beside a live writer *and* lets `JwOrdinaryEffect` drop its pre-seal `AtomicU64` side-effect counters.
  3. **Separate auxiliary evidence from baseline `Comparison`:** As [`assessment-first-annealing0.gpt63a.md`](assessment-first-annealing0.gpt63a.md) flagged, folding Btrfs layout sharing into `ComparisonRecipe` turns byte-equal unshared files into `Comparison::Different` — conflating *"content diverged"* with *"content matches, storage unshared."* Modeling `diffdir-tree-xattr` and Btrfs extent-sharing as **lazy auxiliary evidence on `EnrichableLane`** (queried only on `Comparison::Equal` survivors or when demanded, just like `enrich_donor_link`) keeps `Comparison` honest and avoids re-architecting `ComparisonRecipe` for every new attribute domain.

### Acid Test 4 — The Remaining Two-Executor Seam (`SyncStream` vs. `listed/walker.rs`)

- **Why `listed` MUST remain a distinct *semantic* layer:**
  - Tracked manifest renewal owns `OwnedLeafSet`, `ManifestCoverage::Complete` (gating JJ `tree_state` adoption), `ListedGuard`, and `RetainedAttributes::ManifestExecutable`. Shoving manifest ownership rules into `MirrorEffectPolicy` would muddle both contracts.
- **What `listed/walker.rs` SHOULD share with `StreamScope`:**
  - Today [`listed/walker.rs`](/transfer/sync/src/listed/walker.rs) still allocates a `tempfile::TempDir` staging arena inside every directory that installs a leaf, publishes via non-atomic `symlink_metadata` + `fs::rename`, creates child dirs eagerly, and runs strictly sequentially.
  - Factoring `StreamScope`'s lower-level physical primitives (`WriteAccess` caching, direct `O_CREAT | O_EXCL` for `CreateAbsent`/`AbsentOnly`, verified `atomic_noreplace_rename`, and `ParallelLeafWorkers` for `AbsentOnly` batches) underneath `listed` deletes ~400–600 LOC of duplicated staging code and speeds up tracked-file seeding in `jw add` / `reconcile_listed`.

### Acid Test 5 — Beyond File-by-File Walks (Btrfs Snapshots / OverlayFS / CAS / `O(dirty)` Dirty Sets)

| Approach | Wins When… | Loses / Strains When… |
| --- | --- | --- |
| **Btrfs Subvolume Snapshot** | Instant `O(1)` (~1–5 ms) whole-workspace clone (`jw add`) when tracked + ignored layout matches a subvolume boundary. | Incremental `jw reseed` preserving local edits & `.jj` identity, cross-revision `D ≠ S`, partial subtree selection, or non-Btrfs filesystems. |
| **OverlayFS / FUSE CoW** | Disposable read-only-base sandboxes. | Persistent dev workspaces (mount privileges, whiteouts, `st_dev`/inode shifts breaking VCS stat caches, crash mount leaks, non-Linux). |
| **CAS / Hardlink Store** (`pnpm`, Nix, Bazel) | Immutable package caches managed by one package tool. | Mutable build caches (`target/`, `.turbo/`, `dist/`) or tools needing mutation-isolated CoW reflinks instead of shared-inode hardlinks. |
| **File-by-File Tree Reconciliation (`diff-dirs`)** | Dirty existing workspaces (`jw reseed`), selective `Search → SelectedMirror` regions, `D ≠ S`, drift explanations, and unprivileged cross-platform operation. | Cold full-tree walks over 200k–2M files when **99.99% of directories are clean** and an external index/journal already knows the 12 dirty paths. |

- **Hidden superpower already 80% built into `0.13.0` (`DirectoryInput::Manifest` → `O(dirty)` hybrid walks):**
  - [`DeclaredDirectory`](/tree/inspect/src/observation.rs) currently has `Exact(Vec<DeclaredEntry>)` and `TargetCensus`.
  - Adding one ~15-line variant — **`DeclaredDirectory::Physical`** — lets `DirectoryInput::Manifest` express **hybrid dirty-set + physical-subtree walks**: an external dirty-path source (`btrfs subvolume find-new`, Watchman, or `jj-lib`'s tree/working-copy index) supplies `DeclaredDirectory::Exact(only_dirty_children)` along clean ancestor prefixes (**0 `readdir`s, 0 `lstat`s on 190k clean files**) and drops into full `DeclaredDirectory::Physical` reconciliation only inside the handful of dirty directories!

---

## 3. Ranked Forward Bets (Reconciled with Real Slice 5B Benchmarks)

Real end-to-end `jj-waltz` benchmarks ([`slice5b-cutover-comparison0.gem4nh.md`](file:///home/rektide/src/jj-waltz/design/performance/slice5b-cutover-comparison0.gem4nh.md) and [`cutover-review0.gpt63a.md`](file:///home/rektide/src/jj-waltz/design/coordinated-refill/cutover-review0.gpt63a.md)) proved that on 1k–2k-file `jw reseed` runs, `diff-dirs` `ordinary_ms` is already down to **`12–53 ms`**, while **`126–152` `jj` CLI subprocess launches (`1,000–1,800 ms`, >85% of total wall time)** now dominate latency. That anchors our true priority order:

1. **Bet 1 (Consumer #1 Bottleneck): Eliminate JJ Subprocess Overhead in `jj-waltz` (Operation-Pinned Batching & Libraryized `jj-lib` Integration):**
   - Tackle the `126–152` `jj` CLI launches directly (plus replacing `jw add`'s `git check-ignore` subprocess oracle with `FrozenIgnore`), evaluated in the dedicated native-evidence / `jj-lib` RFC.
2. **Bet 2 (`jj-waltz` `0.13` Polish Uptake + Unified Return Fold):**
   - Switch `jj-waltz::preview_cohort` onto `SelectionBuilder::preview` + `donor_paired_listings`/`donor_opaque_listings` + `LaneError::is_abort()`, restore `WorkspaceClearObs`'s `dev()` guard, and add a zero-cost generic selection/return fold to `SyncStream` (retiring `JwOrdinaryEffect`'s pre-seal `AtomicU64` counters and `facade.rs`'s lossy `Report` projection, and enabling per-root reconciliation explanations).
3. **Bet 3 (Provider Physical Consolidation & Pre-Prune Merge):**
   - Share `StreamScope`'s direct `O_CREAT | O_EXCL`, `WriteAccess`, `atomic_noreplace_rename`, and `ParallelLeafWorkers` primitives underneath `listed/walker.rs`, and replace paired `observe_group`'s pre-prune `BTreeMap` + eager `AcquisitionCell` `PathBuf` construction with a sorted two-way merge before `names()` pruning.
4. **Bet 4 (First Extensibility Stress Test — `diffdir-tree-xattr` + Separate Sharing Evidence):**
   - Implement demand-shaped `xattr` observation/comparison/sync (`diffdir-tree-xattr`) and non-conflating Btrfs extent-sharing evidence via lazy `EnrichableLane` auxiliary slots.
5. **Bet 5 (Leap-Ahead Horizon — `DeclaredDirectory::Physical` `O(dirty)` Dirty-Set Reconciliation & Optional Linux `openat2` Backend):**
   - Add `DeclaredDirectory::Physical` so `jj-lib` tree diffs / `btrfs subvolume find-new` / Watchman dirty sets can drive `O(dirty)` `jw reseed` walks without scanning untouched subtrees; evaluate an internal Linux `O_PATH`/`openat2` `AdmittedRoute` backend if deep-tree VFS path-walk sys CPU ever becomes significant.
