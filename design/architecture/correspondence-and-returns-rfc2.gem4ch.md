---
type: ImplementationRFC
title: "RFC2: Correspondence across trees, physical declining, and truthful returns"
description: "Opinionated post-0.13 architectural roadmap for diff-dirs: critical assessment of assessment-first-zoomed-out0.gpt63ax.md, five load-bearing pillars (slot-aligned correspondences + peer binding, pre-prune k-way merge + DeclaredDirectory::Physical O(dirty) walks, zero-cost SyncStream ReturnFold, lazy auxiliary evidence for xattrs and Btrfs sharing, and shared physical directory commitments under listed), and a gated slice plan."
resource: /design/architecture/correspondence-and-returns-rfc2.gem4ch.md
status: draft
generated: { by: "model:google/gemini-4-carbon#high", at: "2026-12-14" }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: "Assessed assessment-first-zoomed-out0.gpt63ax.md against the hardened 0.13.0 codebase (175c9c22), synthesized cross-tree correspondence with return folds, physical work-declining, auxiliary evidence, and listed kernel sharing into RFC2."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    revision: bb2e2d33
    title: "Cross-tree correspondence inquiry (Pick Two, Directory Linker, Clean-Input Publisher, and substitutable returns)."
  - resource: /design/architecture/assessment-first-zoomed-out0.gem4ch.md
    revision: 71daea1b
    title: "Paths-not-taken acid test of 0.13.0 (two-executor seam, hardcoded SyncStream fold, closed evidence types, pre-prune residue, and O(dirty) Manifest extension)."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    revision: 1186a0e9
    title: "Post-cutover provider assessment proposing a common selection/return fold, physical commitment sharing with listed, and recipe_tests recovery."
  - resource: /design/architecture/jw-native-evidence-rfc0.gem4nh.md
    revision: d22a1b78
    title: "Companion consumer RFC addressing jj-waltz's 152-subprocess bottleneck via OperationSnapshot batching and staged jj-lib integration."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    revision: 58b853b7
    title: "Delivered 0.13.0 whole-replacement specification and locked operator principles."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: 3687a7b3
    title: "Entry 0–8 stream-guard timing, allocator-census (8,154 allocs on pruned-search), and syscall baselines."
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/post-cutover-preface0.gpt62sol.md"
    revision: 286a7e63
    title: "Operator's library-first framing distinguishing diff-dirs architecture from JW-specific orchestration."
  - resource: /tree/inspect/src/observation.rs
    revision: 175c9c22
    title: "ObservedGroup private slot table (slots: Vec<LiveEntrySlot>), DeclaredDirectory, and observe_group_using."
  - resource: /tree/compare/src/walker.rs
    revision: 175c9c22
    title: "Unified lending pull Walker, bind_roots_with_config, Step, and GroupVisit."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: 175c9c22
    title: "SyncStream hardcoded ReadOnlyCounts accumulator and slot-bound execution driver."
  - resource: /transfer/sync/src/listed/walker.rs
    revision: 175c9c22
    title: "Manifest-bound tracked renewal driver and duplicated ListedScope TempDir staging."
---

# RFC2: Correspondence Across Trees, Physical Declining, and Truthful Returns

## 1. Architectural Position: Where `diff-dirs` Should Go Now

With `0.13.0` (`175c9c22`), the traversal rebuild is **finished**: all 8 legacy recursion owners are retired (`-24.8k` net lines), the `annealing0` and `annealing1` boundary defects are closed with permanent negative witnesses, [`SelectionBuilder::preview`](/transfer/sync/src/stream/policy.rs) provides non-mutating slot-bound dry runs, and real `jj-waltz` benchmarks confirm **-50%** wall time on 12k-file 2-receiver `jw add` and **64%–90%** faster ordinary transfer phases on `jw reseed`.

**First rule for `0.14`: do not reorganize traversal again.** `Walker<P, S, A>` has the right core lifetime and ownership boundary.

The strategic question now is **what kind of library `diff-dirs` should grow into** on top of that single engine. Looking across our own [five-world acid test](assessment-first-zoomed-out0.gem4ch.md), Astra's [cross-tree inquiry (`gpt63ax`)](assessment-first-zoomed-out0.gpt63ax.md) and [provider review (`annealing1`)](assessment-first-annealing1.gpt63a.md), and the [measured `jj-waltz` baselines](jw-native-evidence-rfc0.gem4nh.md), my recommendation is a crisp three-part thesis:

1. **Make *correspondence* as first-class as *reconciliation*:** `diff-dirs` already aligns N trees at one native coordinate inside [`ObservedGroup`](/tree/inspect/src/observation.rs#L823-L830), then immediately slices that alignment vertically into isolated `ObservedLane`s. Exposing a zero-allocation horizontal reading across lanes (`correspondences`), peer-only read bindings (no fake privileged donor), and directory-boundary choice folds turns `diff-dirs` from *"a multi-target mirror tool"* into *"a general engine for computing small owned answers across directory hierarchies and feeding residual demand into freshly bound operations."*
2. **Make *declining work* physically true, both before `lstat` and across whole clean subtrees:** Right now `ObservationPolicy::names()` declines `lstat`s, **not** directory-union heap allocations (`8,154` allocs for `33` observed entries in `pruned-search`), and `DirectoryInput::Manifest` can skip clean siblings for individual declared leaves (`Exact`) but cannot drop back into a physical scan for a dirty directory. Fixing pre-prune k-way name merging and adding **`DeclaredDirectory::Physical`** (~15 LOC) unlocks both multi-round residual queries (*Pick Two*, *Directory Linker*) and **`O(dirty)`** reconciliation fed by `jj-lib`, `btrfs subvolume find-new`, or Watchman.
3. **Close the three real internal seams left by the `0.13` cutover before adding new feature surface:**
   - Recover the deleted 1,595-line `recipe_tests.rs` invariants (`2e2ec856~1`) onto `observe_group` before trusting `file-comparison` (`exact_bytes()`) on multi-tree workloads or adding new predicates.
   - Replace hardcoded [`ReadOnlyCounts`](/transfer/sync/src/stream/mod.rs#L255-L256) in `SyncStream` with a zero-cost **`ReturnFold`** so writers, previews, `facade::mirror`, and beside-writer readers share one truthful post-seal/post-finish reporting path.
   - Open lazy auxiliary evidence on `EnrichableLane` (for **`diffdir-tree-xattr`** and non-conflating Btrfs extent sharing) and share `StreamScope`'s direct/atomic physical primitives underneath [`listed/walker.rs`](/transfer/sync/src/listed/walker.rs#L104-L160) without merging manifest and mirror policy languages.

---

## 2. Critical Assessment of `assessment-first-zoomed-out0.gpt63ax.md`

[`assessment-first-zoomed-out0.gpt63ax.md`](assessment-first-zoomed-out0.gpt63ax.md) is the strongest conceptual piece written on `diff-dirs` so far. Not all of it belongs in the library core, however. Here is my explicit disposition of every proposal in `gpt63ax` — what to adopt, what to sharpen against `175c9c22` code reality, and what to keep strictly out of core.

### 2.1 High-Value Insights to Adopt

1. **Horizontal joins across a coordinate + directory-boundary choice folding (*Pick Two* & *Directory Linker*):**
   - Summing independent per-lane reports destroys correlation (*do drives A and B hold the same good file or complementary ones?*), while a whole-tree mask histogram destroys directory decision boundaries (*one base drive per project*). Joining masked lane facts at each basename, discarding the per-file masks into directory-local subtotals, and folding choices at the directory return where the choice belongs (`O(depth)` live state) is a genuine architectural unlock.
2. **Cross-lane answers carry *less* authority than writers ("remaining demand"):**
   - A multi-tree read should never manufacture transferable write authority or cross-tree transactions. Expressing its output as an ordinary Rust value plus optional residual paths fed into a freshly bound `seed_leaves`, `reconcile_listed`, or `SyncStream` call composes cleanly with every safety boundary we hardened in Bucket A and `annealing1`.
3. **First-class peer-only read binding (no dummy donor root):**
   - In *Directory Linker* (SDK + compiler + sysroot), there is no canonical donor `S`. Forcing callers to pass a real path as `source_root` to [`Walker::bind_roots`](/tree/compare/src/walker.rs#L741-L746) just to run `Sides::TARGET_ONLY` / `TargetCensus` is an artifact of mirror-first history and is trivial to lift for read-only peer walks.
4. **Empirical specimen gate before new public traits:**
   - Building *Pick Two* (and a sparse *Directory Linker* specimen) against `0.13.0` *first* — before committing to permanent new trait signatures — is the right discipline to keep `diff-dirs` lean.

### 2.2 Where `gpt63ax` Needs Sharpening Against `0.13.0` Reality

1. **The "carrier lane" trick breaks on sparse peer trees — and `ObservedGroup` already has a better internal primitive:**
   - In `gpt63ax`'s user-code control, `lane == CARRIER` carries the joint accumulator `Option<Box<Totals>>` while all three lanes march down wholly missing subtrees (`NoBaseHere`) to preserve dense array alignment. On sparse peer unions (*Directory Linker*, where Layer A has `bin/`, Layer B has `include/`, Layer C has `lib/`), **no single lane visits every coordinate**, so the carrier trick fails outright — and on 20-drive surveys, marching 19 eliminated lanes down an absent branch wastes lane slots.
   - **Code reality check:** Inside [`ObservedGroup<C>`](/tree/inspect/src/observation.rs#L823-L830), `slots: Vec<LiveEntrySlot>` is **already** the native-byte-sorted name union! Providing `ObservedGroup::correspondences(&participants)` directly over `slots` requires **zero string comparisons and zero transposed row allocations**, while a small external `CoordinateFold` wrapper over `Walker` solves sparse joint directory returns without bloating `Step` or `PartsV6`.
2. **"Declining work" is currently false for heap allocations on paired/multi-lane pruned walks:**
   - `gpt63ax` rightly states: *"The case for the architecture depends on being able to decline most of it."* Yet [`observe_group_using`](/tree/inspect/src/observation.rs#L1378) currently constructs `AcquisitionCell`s with owned `PathBuf`s for every dirent on every listed side and inserts them into `union_map: BTreeMap<NativeName, PhysicalBuild>` *before* calling `ObservationPolicy::names()`. On `pruned-search`, 1 donor + 1 target lane spends `8,154` allocs for `33` observed entries; on an N-tree survey or linker with heavy pruning, that pre-prune waste multiplies by `N`. Pre-prune sorted k-way name admission is the physical prerequisite for multi-tree correspondence.
3. **Read-side correspondence and write-side `ReturnFold` are complementary, not competing:**
   - `gpt63ax` resists routing multi-tree results through a writer return fold — which is right for *Pick Two*, where no writer exists! Conversely, `SyncStream` *does* need [`annealing1`'s borrowed selection & return fold](assessment-first-annealing1.gpt63a.md#what-the-library-should-own-next) so `facade::mirror` recovers its lost `Report.observed` / `planned` semantics, `jj-waltz` deletes its pre-seal `AtomicU64` counters, and `gpt63ax`'s own *Clean-Input Static Publisher* can run an index builder beside a live writer instead of enumerating the tree twice.
4. **Deleted `recipe_tests.rs` must be recovered before leaning on `exact_bytes()`:**
   - *Pick Two* relies directly on `ComparisonRecipe::exact_bytes()` rejecting same-size, same-mtime corrupted copies (`A`'s `north/night`). Because Slice 5.3 (`2e2ec856`) deleted `tree/inspect/src/recipe_tests.rs` (1,595 lines, including the `a2415371` actual-EOF probe and `c2af1055` recipe-bound terminal evidence regressions), porting those invariant tests onto `observe_group` is a hard gate before building on `file-comparison`.

### 2.3 Proposals in `gpt63ax` to Keep Strictly Out of Core

| `gpt63ax` Idea | Disposition | Why |
| --- | --- | --- |
| **Dual-mask optimistic/definite branch-and-bound** (*"do we already know enough to choose?"*) | **Application-only** (keep out of core) | Subset-pricing dominance rules belong entirely to caller domain logic. The library supports the second pass cleanly via `DirectoryInput::DeclaredExact` / `Manifest` without learning about upper/lower trip bounds. |
| **Substitutable cached subtree returns** (*"can a return replace a visit?"*) | **Defer / Research-only** | Skipping traversal on a saved summary requires caller-verified immutability certificates across *all* participating trees. Commutative callers can already prune a known directory and fold a saved subtotal in user code today; do not add core `Walker` substitution hooks until two real consumers prove the certificate model. |
| **Chunk-lockstep `ceil(k/q) B` userspace byte fan-out** | **Defer until measured** | On local NVMe/Btrfs with warm or moderate RAM, the OS page cache already serves the 2nd..kth target chunk comparisons from memory without extra block reads, while lockstep userspace chunking stalls all `q` lanes on the slowest target. Only prototype inside `recipe_acquire.rs` if *Pick Two* profiling proves master-read bandwidth or page-cache thrashing is a bottleneck. |
| **Foreign archive / remote VFS tree-provider trait & global rename/dedup indexes** | **Reject for core** (`gpt63ax` agrees) | Interoperate with content-addressed indexes, tarballs, or `jj-lib` trees via `DirectoryInput::Manifest` and explicit outputs rather than dragging virtual VFS traits through every local directory step. |

---

## 3. Target Post-`0.13` Architecture Map

```mermaid
flowchart TD
    input_domain["Input Domains: Physical | PeerCensus (bind_peers) | HybridManifest (Exact + TargetCensus + Physical)"]
    pre_prune_merge["Pre-Prune K-Way Sorted Merge: ObservationPolicy::names(&OsStr, EarlyHints) BEFORE cell/PathBuf alloc"]
    live_group["Live ObservedGroup (shared slots: Vec<LiveEntrySlot> + masked lane views + lazy auxiliary cells)"]

    correspondence_view["Horizontal Read: group.correspondences(&lanes) + Opt-In CoordinateFold"]
    residual_demand["Residual Demand: witness spool / contested paths / dirty subtrees"]

    lane_selection["Vertical Lowering: SelectionBuilder::preview | SyncStream + ReturnFold | reconcile_listed"]
    physical_kernel["Shared PhysicalDirKernel: WriteAccess lease + O_CREAT|O_EXCL + atomic_noreplace_rename + ParallelLeafWorkers"]

    input_domain --> pre_prune_merge
    pre_prune_merge --> live_group
    live_group --> correspondence_view
    correspondence_view --> residual_demand
    residual_demand -. "freshly bound Round 2" .-> input_domain
    live_group --> lane_selection
    lane_selection --> physical_kernel
```

---

## 4. Five Concrete Architectural Pillars for `0.14`

### Pillar 1 — Horizontal Correspondence (`ObservedGroup::correspondences`), Peer-Only Binding (`bind_peers`), and `CoordinateFold`

1. **Slot-aligned `ObservedGroup::correspondences` (`tree/inspect` & `tree/compare`):**
   - Exploit `ObservedGroup`'s existing native-byte-sorted `slots: Vec<LiveEntrySlot>` to lend rows across a caller-chosen slice of `participants: &[usize]` with **zero heap allocation and zero string comparisons**:
     ```rust
     pub struct CorrespondenceRow<'g, 'p, C> { /* borrows ObservedGroup + slot_idx + participants */ }

     impl<'g, 'p, C> CorrespondenceRow<'g, 'p, C> {
         pub fn name(&self) -> &'g OsStr;
         pub fn relative(&self) -> &'g Path;
         /// Yields `(lane_id, EntryView<'g>)` in stable participant order for every
         /// requested lane that admitted this name (preserving each lane's demand mask).
         /// A lane absent from `members()` had no view here (declined/pruned/unentered);
         /// a yielded `EntryView` whose target is `Available::Absent` explicitly observed absence.
         pub fn members(&self) -> CorrespondenceMembers<'g, 'p, C>;
     }
     ```
   - Exposed on `ObservedGroup` and forwarded on `GroupVisit::correspondences(&self, participants: &[usize])` (borrowed immutably before any `lane_mut` enrichment or `commit`).
2. **First-class peer-only read binding (`Walker::bind_peers`):**
   - Make `Walker`'s `source_root` internal representation `Option<PathBuf>` (`None` when bound via `Walker::bind_peers(policy, peer_lanes, config)`), requiring every lane's `RootAdmission` and `ChildDescent` to select `Sides::TARGET_ONLY` (refusing `sides.source == true` cleanly at bind/commit). No dummy donor directory probe on disk.
3. **External `CoordinateFold` adapter (`tree/compare`, zero `Step`/`PartsV6` bloat):**
   - Provide a thin composition helper `drive_coordinate_fold(&mut walker, &mut fold)` maintaining an `O(depth)` coordinate stack aligned with `Walker`'s DFS order: opens a coordinate aggregate when `Step::Group` commits `>= 1` participating lanes, folds child coordinate values in native order, and finalizes the coordinate when its participating lanes complete (invalidating cleanly on any required lane's `Step::Cleanup`). Solves sparse peer joins (*Directory Linker*) without forcing fake carrier lanes down missing branches.

### Pillar 2 — True Physical Declining: Pre-Prune K-Way Sorted Merge & `DeclaredDirectory::Physical` Hybrid `O(dirty)` Walks

1. **Pre-prune k-way sorted listing merge (`tree/observe` + `tree/inspect/src/observation.rs`):**
   - Separate lightweight directory listing `(OsString, Option<EarlyFacts>)` (sorted in place by `as_encoded_bytes()`, holding one shared parent path/dirfd handle rather than allocating a `PathBuf` + `Arc<AcquisitionCell>` per raw dirent) from cell construction.
   - Run a streaming k-way merge cursor across the sorted donor + active target listings at the current coordinate:
     - Invoke `ObservationPolicy::names(&ctx, parent_rel, name, presence, early_hints)` **during the merge**.
     - If **all** participating lanes return `NameAdmission::Prune`, drop the raw dirent immediately — **zero `PathBuf` join, zero `Arc<AcquisitionCell>` allocation, zero `BTreeMap` node**!
     - Construct `LiveEntrySlot` and `AcquisitionCell`s strictly for the union of names admitted by `>= 1` lane.
2. **`DeclaredDirectory::Physical` in `DirectoryInput::Manifest` (`tree/inspect/src/observation.rs`):**
   - Extend [`DeclaredDirectory`](/tree/inspect/src/observation.rs#L411) by one variant:
     ```rust
     pub enum DeclaredDirectory {
         /// Observe only these declared child names (0 readdir, 0 stats on unlisted siblings).
         Exact(Vec<DeclaredEntry>),
         /// Physical target-only census (0 donor readdir, 0 donor stats).
         TargetCensus,
         /// Drop back into a full physical directory listing (donor + active target sides).
         Physical,
     }
     ```
   - When `Walker` runs under `DirectoryInput::Manifest(map)`, coordinates present in `map` use their declared mode (`Exact` along clean routing ancestors to reach dirty subtrees without `readdir`ing clean siblings; `Physical` at dirty subtree roots — and unmapped descendants below a `Physical` entry default naturally to `Physical`!).
   - This single ~15-line seam serves **both**:
     - **Two-round multi-tree escalation** (*Directory Linker* checking `Exact` contested files, or *Pick Two* resolving decisive unknown subtrees), and
     - **`O(dirty)` workspace reconciliation** when `jj-lib`'s `TreeDiffIterator`, `btrfs subvolume find-new`, or Watchman supplies the dirty directory/file set!

### Pillar 3 — Zero-Cost `SyncStream` Selection & Return Fold (`ReturnFold`)

Replace hardcoded `ReadOnlyCounts` in [`SyncStream<P, E>`](/transfer/sync/src/stream/mod.rs#L255-L256) with a defaulted type parameter `SyncStream<P, E, F = DefaultReturnFold>`:

```rust
pub trait ReturnFold<C> {
    type Acc: Default;

    /// Called for read-only lanes after `validate_lane` succeeds.
    fn observe_readonly(&mut self, lane: usize, view: &ObservedLane<'_, C>, acc: &mut Self::Acc);

    /// Called for writer lanes strictly AFTER `SelectionBuilder::seal()` succeeds
    /// (never on an unsealed/failed batch!).
    fn record_sealed(
        &mut self,
        lane: usize,
        view: &ObservedLane<'_, C>,
        kept_leaves: usize,
        ops: &[(usize, PlannedAction)],
        acc: &mut Self::Acc,
    );

    /// Called on postorder `Step::Finish` after scope publication/finalization succeeds,
    /// reporting whether a `CreateIfNeeded` scope actually materialized and what became visible.
    fn finish_dir(
        &mut self,
        lane: usize,
        relative: &Path,
        outcome: DirReturnOutcome,
        child: Self::Acc,
        parent: Option<&mut Self::Acc>,
    );
}
```

- **Zero overhead when unused:** `DefaultReturnFold` compiles down to today's exact `ReadOnlyCounts` (or `()` when even counts aren't requested), with zero path cloning.
- **Fixes three real consumers at once:**
  1. `facade::mirror` / `update` recovers full `Report` fidelity (`observed` comparison counts + true `planned` vs `applied` work) without re-running comparisons.
  2. `jj-waltz` deletes its pre-seal `AtomicU64` side-effect counters in `JwOrdinaryEffect::select`, counts materialized `CreateIfNeeded` routing directories once on postorder return, and gains **per-selected-root reconciliation explanations** (*"matched rule X, materialized 2 routing dirs, retained 8,421 leaves, replaced 3"*).
  3. Mixed read+write consumers (like `gpt63ax`'s *Clean-Input Static Publisher* or a live Btrfs sharing auditor beside a writer) fold custom postorder values in a single tree pass.

### Pillar 4 — Recover `recipe_tests` & Open Lazy Auxiliary Evidence (`diffdir-tree-xattr` + Storage Sharing)

1. **Recover `recipe_tests` invariants first (`tree/inspect`):**
   - Port the high-value behavioral invariants from `2e2ec856~1:tree/inspect/src/recipe_tests.rs` (actual-EOF verification beyond admitted length, changing/shrinking file `Unresolved` handling, disabled-backend `Unsupported` handling, sample-vs-full short-circuiting, source-memo reuse across lanes with unequal recipes, and demand-mask isolation) directly onto `observe_group`.
2. **Lazy auxiliary evidence on `AcquisitionCell` / `EnrichableLane` (not inside `Comparison`):**
   - Keep `Comparison` strictly representing logical entry equivalence (`Equal | Different | Unsupported | Unresolved | NotAssessed`).
   - Add isolated, on-demand outcome slots on `AcquisitionCell` queried through `ObservedLane` / `EnrichableLane` (and `SelectionBuilder`) with **zero syscalls on the default happy path**:
     - **Extended attributes (`diffdir-tree-xattr`):** no-follow `llistxattr`/`lgetxattr`, configurable namespace filter (`user.*` vs. full/system), optional `ObservationPolicy` xattr comparison demand, and `StreamScope` xattr copy / `ConformMetadata` with explicit `ENOTSUP` policy (`Require` vs `BestEffort`).
     - **Storage / Btrfs extent-sharing evidence:** `SharingVerdict::{SharedWithDonor, Independent, UnsupportedOrUnknown}` probed lazily *only* on `Comparison::Equal` regular-file survivors when a policy wants sharing audit or `Equal` + `Independent` → `RenewOwned` repair — never lying that `Comparison == Different`.

### Pillar 5 — Factor `PhysicalDirKernel` Underneath Both `SyncStream` and `reconcile_listed`

- **Preserve `reconcile_listed`'s distinct semantic contract:** `OwnedLeafSet`, `ManifestCoverage::Complete`, `ListedGuard`, and `RetainedAttributes::ManifestExecutable` stay in `transfer/sync/src/listed/`.
- **Eliminate physical-commitment drift and `TempDir` overhead:** Extract the low-level physical primitives from `StreamScope` into an internal `transfer/sync/src/physical.rs` module shared by both `StreamScope` and `listed/walker.rs`:
  - `WriteAccess::{Unchecked, Writable, Relaxed}` + shared `WriteAccessLease` for read-only parents,
  - Direct `O_CREAT | O_EXCL` (`0o600` → clone/copy → mtime → `fchmod`) for `AbsentOnly` / `CreateAbsent` installations (eliminating `ListedScope`'s per-directory `tempfile::TempDir` creation/teardown on `jw add` and `seed_leaves`!),
  - Verified `atomic_noreplace_rename` (replacing `ListedScope`'s TOCTOU `symlink_metadata` + `fs::rename` on `AbsentOnly` slots),
  - Donor open-before-unlink on `DirectReplace` (distinguishing *"donor unreadable, old target intact"* from *"old target retired, new installation failed"*),
  - Optional `ParallelLeafWorkers` batch dispatch for disjoint `CreateAbsent` / `AbsentOnly` tracked leaves.

---

## 5. Dependency-Ordered Delivery Slices & Stop Gates

No calendar estimates; each slice advances only when its empirical stop gate passes against [`stream-guard`](/perf/operation/src/bin/stream-guard.rs) controls.

| Slice | Scope | Empirical Stop Gate |
| --- | --- | --- |
| **Slice 0 · `recipe_tests` recovery & *Pick Two* / *Directory Linker* specimens** | Port `2e2ec856~1:tree/inspect/src/recipe_tests.rs` invariants onto `observe_group`. Build *Pick Two* (dense 3-drive + sparse wide-absent variant) and *Directory Linker* (3 peer layers, no canonical donor) as standalone specimens in `experiments/` against `0.13.0`. | All recovered `file-comparison` EOF/instability/masking tests pass; *Pick Two* passes exhaustive 7-subset oracle, drive-permutation invariance, post-unplug `seed_leaves` supplement build, and totals-only counterexample; concrete measurement of what user code had to fake without `correspondences` / `bind_peers` / `CoordinateFold`. |
| **Slice 1 · Pre-prune k-way sorted merge & `DeclaredDirectory::Physical`** | Refactor `observe_group_using` to run `ObservationPolicy::names()` over sorted `(OsString, Option<EarlyFacts>)` listings before allocating `AcquisitionCell`s/`PathBuf`s (eliminating paired `union_map: BTreeMap`). Add `DeclaredDirectory::Physical` to `DirectoryInput::Manifest`. | `stream-guard` `pruned-search` allocation requests drop dramatically from the `8,154` baseline with **0%** regression on `clean-wide`, `clean-sharded`, and `fresh-absent`; hybrid `Manifest` (`Exact` routing ancestors + `Physical` dirty subtrees) matches full walk results while performing **0** `readdir`/`lstat` calls on clean sibling subtrees. |
| **Slice 2 · `correspondences`, `bind_peers`, and `CoordinateFold`** | Land zero-alloc slot-backed `ObservedGroup::correspondences` / `GroupVisit::correspondences`, peer-only `Walker::bind_peers`, and external `CoordinateFold` (shaped by Slice 0's findings). | *Pick Two* and *Directory Linker* rewrite cleanly onto `correspondences` + `bind_peers` + `CoordinateFold` with zero fake carrier lanes, zero dummy donor roots, and zero memory/timing regression on 2-tree `stream-guard` suites. |
| **Slice 3 · `SyncStream` `ReturnFold` & `facade` / `jj-waltz` explanation uptake** | Parameterize `SyncStream<P, E, F = DefaultReturnFold>`; restore `facade::mirror` `Report.observed` & `planned` semantics; expose per-selected-root explanation & `SelectionBuilder::preview` uptake for `jj-waltz`. | `DefaultReturnFold` compiles to identical allocation counts in `stream-guard`; `facade::mirror` reports exact `observed` & `planned` totals; mixed live-writer + custom-reader fold passes in one walk; `jj-waltz` drops pre-seal `AtomicU64` counters and preview duplication. |
| **Slice 4 · Shared `PhysicalDirKernel` (`listed` fast path) + `diffdir-tree-xattr` & sharing evidence** | Factor `PhysicalDirKernel` under `StreamScope` and `listed/walker.rs`; implement demand-shaped `xattr` (`diffdir-tree-xattr`) and lazy Btrfs `SharingVerdict` on `EnrichableLane`. | All 25+ `tests/listed.rs` pass with **0** `TempDir` staging arenas on `CreateAbsent`/`seed_leaves`, verified `atomic_noreplace_rename` on `AbsentOnly`, and parallel `CreateAbsent` parity; `xattr` passes file/dir/symlink/`ENOTSUP` matrix with **0** `listxattr` syscalls when undemanded; `Equal` + `Independent` → `RenewOwned` preserves `Comparison::Equal`. |

---

## 6. Coordination with the `jj-waltz` Native Evidence Track

Per [`post-cutover-preface0.gpt62sol.md`](file:///home/rektide/src/jj-waltz/design/coordinated-refill/post-cutover-preface0.gpt62sol.md), **`diff-dirs` architecture and `jj-waltz` JJ-subprocess reduction proceed on decoupled tracks that meet at two clean interfaces:**

1. **Immediate `jj-waltz` wall-time recovery lives in [`jw-native-evidence-rfc0.gem4nh.md`](jw-native-evidence-rfc0.gem4nh.md):** Consolidating the `152` `jj` CLI launches via `OperationSnapshot` (and `embedded-jj-read` `ReadonlyRepo` / `FrozenIgnore` in `jw add`) tackles the `1,000–1,800 ms` JJ tax directly without waiting on `diff-dirs` `0.14`.
2. **Where the two tracks compound later:**
   - **Pillar 3 (`ReturnFold`) + `SelectionBuilder::preview`** gives `jj-waltz` one truthful source for `--dry-run --inspect`, execution reports, and per-root explanations.
   - **Pillar 5 (`PhysicalDirKernel` under `listed`)** speeds up `jw add` and multi-receiver `reconcile_listed` tracked-file installation once JJ subprocess overhead is out of the way.
   - **Pillar 2 (`DeclaredDirectory::Physical`) + `jj-lib` `TreeDiffIterator` / Btrfs generation dirty sets** turns steady-state 200k-file monorepo `jw reseed` from `O(tree)` into **`O(dirty)`**.

---

## 7. Decisions Requested from the Operator

For the full non-flattened comparison of opportunity fronts, competing candidate designs, sacrifices, and flip conditions, see ⇄ [`post-013-fronts-and-leans0.gem4ch.md`](post-013-fronts-and-leans0.gem4ch.md).

| ID | Decision | Inspectable Lean | Competing Alternative |
| --- | --- | --- | --- |
| **D1 · Cross-tree scope** | Build *Pick Two* & *Directory Linker* specimens first (Slice 0), then land zero-alloc `correspondences` + `bind_peers` + external `CoordinateFold` (Slice 2); keep solver bounds & subtree-return caching out of core. | **Lean: Specimen-gated C1** (high leverage, ~80 LOC over existing `slots`, flips to examples-only if user code needs no helper). | Keep `diff-dirs` strictly 1-donor-to-N-receivers (C3) or bake multi-tree solvers/comparators directly into `Walker` (C2). |
| **D2 · Pre-prune merge & `DeclaredDirectory::Physical`** | Prioritize pre-prune k-way sorted merge + `DeclaredDirectory::Physical` as Slice 1. | **Strongest lean (B1):** fixes the `8,154`-alloc `pruned-search` leak immediately and unlocks stateless `O(dirty)` walks. | Defer `DeclaredDirectory::Physical` until `jj-lib` / Watchman dirty-set producers land, or pursue stateful caches (B2/B3). |
| **D3 · `SyncStream` `ReturnFold`** | Add defaulted `F: ReturnFold<C> = DefaultReturnFold` to `SyncStream` (fixing `facade::mirror` `Report`, `jj-waltz` pre-seal atomics, and beside-writer readers). | **Lean: A1 (`ReturnFold`)** over fixed `StreamLaneReport` counters (A2), switching to A2 only if `CreateIfNeeded` routing makes generic per-root folding awkward. | Add fixed `planned`/`observed` counters to `StreamLaneReport` (A2) or leave beside-writer folds to raw `Walker` callers (A3). |
| **D4 · Auxiliary evidence (`xattr` & sharing)** | Model `diffdir-tree-xattr` and Btrfs extent-sharing as lazy auxiliary slots on `AcquisitionCell` / `EnrichableLane` rather than expanding `Comparison`'s enum variants. | **Lean: D1a (lazy auxiliary cells)** whenever `diffdir-tree-xattr` is pulled from the board; keeps logical equality separate from storage/xattr conformance. | Fold `xattr` and storage layout directly into `ComparisonRecipe` verdicts (D1b). |
| **D5 · `listed` physical kernel** | Share `PhysicalDirKernel` (`WriteAccess`, direct `O_CREAT \| O_EXCL` for `AbsentOnly`, `atomic_noreplace_rename`, optional parallel batches) under `listed/walker.rs` while keeping `listed` policy/coverage separate. | **Revised Lean: D2b (swap `AbsentOnly` to `atomic_noreplace_rename` now; DEFER full `TempDir` refactor)** until post-JJ-batching benchmarks show `tracked_install_ms` (`103 ms` / `5.6%` today) is hot. | Refactor `ListedScope` (~500 LOC) onto `PhysicalDirKernel` immediately before JJ subprocess batching (D2a). |
