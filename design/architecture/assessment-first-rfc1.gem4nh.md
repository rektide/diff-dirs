---
type: ImplementationRFC
title: "RFC1: One observation-driven traversal engine, streaming effects, active-ancestry routes, and two-tier private publication"
description: Canonical whole-replacement architecture specification superseding assessment-first-rfc0, review0, and response0; backed by compile-tested Slice 1 Rust witnesses, a complete diff-dirs/jj-waltz retirement map, and a five-slice delivery plan.
resource: /design/architecture/assessment-first-rfc1.gem4nh.md
status: draft
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-12" }
sources:
  - resource: /design/architecture/assessment-first-rfc0.gpt62a.md
    revision: 9de3972b
    title: Superseded initial RFC draft (R1–R4 and additive rollout).
  - resource: /design/architecture/assessment-first-rfc0-review0.gem4nh.md
    revision: 956fbec1
    title: Superseded major-version architectural review proposing Policy split, streaming execution, active-ancestry routes, and two-tier private staging.
  - resource: /design/architecture/assessment-first-rfc0-response0.gpt62a.md
    revision: 956fbec1
    title: Operator whole-replacement cutover direction, accepted reforms D1–D4, rejection of PublishThenRestrictRoot, and four integrated acceptance witnesses.
  - resource: /experiments/slice1-observation-walk/README.md
    title: Compile-tested zero-dependency Slice 1 Rust experiment proving ObservationPolicy/EffectPolicy isolation, 3-variant Step pull API, AcquisitionCell isolation, streaming scopes, and JW monorepo policy.
  - resource: /design/observation/route-lifetime0.sol62xh.md
    revision: 8b6afced
    title: Route admission traces (24,026 repeated reads; 3,015 -> 17 peak replay) for fresh add and clean reseed.
  - resource: /design/performance/parent-memo1.sol62h.md
    revision: 43ea8a39
    title: Parent memo CPU controls (1,398 ms user CPU tax of flat BTreeMap) and parent substitution behavior.
  - resource: /design/performance/private-subtree-jw1.sol62h.md
    revision: a0f6bb42
    title: Real JW private publication timings, parent authority matrix, and outer rollback boundaries.
  - resource: /design/execution/assessment-lowering1.sol62h.md
    revision: 3da80888
    title: Earlier prepared-child handoff prototype motivating zero-queue streaming scopes.
  - resource: /doc/consumer/jj-waltz.md
    title: Maintained jj-waltz consumer requirements across add, reseed, listed renewal, and sharing retention.
---

# RFC1: One Observation-Driven Traversal Engine

## 1. Executive Summary & Supersession Notice

**Status:** Canonical implementation specification for the major-version cutover of `diff-dirs` and its `~/src/jj-waltz` consumer.

**Supersession:** This document **supersedes** the three-document deliberation trail:
- [`assessment-first-rfc0.gpt62a.md`](assessment-first-rfc0.gpt62a.md) (whose additive minor-release rollout is withdrawn),
- [`assessment-first-rfc0-review0.gem4nh.md`](assessment-first-rfc0-review0.gem4nh.md) (whose `PublishThenRestrictRoot` option is **rejected**), and
- [`assessment-first-rfc0-response0.gpt62a.md`](assessment-first-rfc0-response0.gpt62a.md) (whose operator direction, D1–D4 positions, and four integrated witnesses are absorbed and locked here).

### Core Architectural Verdict

1. **Whole-replacement cutover (no parallel legacy engine):** Collapse all **8 existing recursion/scheduling owners** across `tree/compare` and `transfer/sync` into **one observation-driven lending pull engine** (`Walker::next_step`). Retire `LegacyFull`, `RootGated`, eager child route seeding, and old checkpoint layouts (`Parts` v3 / `SyncParts` v5). Old git/jj revisions remain external controls for benchmarking and whole-change revert; no selectable legacy engine ships in the candidate.
2. **D1 · Split `ObservationPolicy` + optional `EffectPolicy` (`[Proven in Slice 1 code]`):** Core observation has zero compile-time dependency on `transfer/sync` or `Action`/`InstallAuthority`. `ObservationPolicy` owns explicit `bind_root`, zero-alloc borrowed `&OsStr` pre-stat `names()`, and post-kind `shape()` (comparison recipe + demands + default descent). `EffectPolicy` lives in the sync layer, enriching execution-only demands (`literal_link`, `attributes`) on the same live `AcquisitionCell`s without poisoning or leaking across lanes.
3. **D2 · Streaming scope-backed execution & Finish vs. Cleanup separation (`[Proven in Slice 1 code for core streaming/cleanup; Designed for Slices 2–3 for Expand/Collapse/checkpoints/parallelism]`):** Open writer `DirectoryScope`s directly inside walker frames on pre-order entry, consume prepared effects immediately (**0 queued future prepared batches**, **`active_live_batches <= 1`**), finalize on postorder `Step::Finish`, and unwind failed lanes postorder via explicit `Step::Cleanup` (preserving primary + secondary cleanup errors and never manufacturing a `Finish` for unfinished ancestors).
4. **D3 · Active-ancestry route stack & route-kind vs. attribute separation (`[Previewed in Slice 1 code; Designed for Slice 2]`):** Replace the flat `Mutex<BTreeMap<PathBuf, Arc<OnceLock<...>>>>` hot path and delete eager unentered-child seeding in `shared.rs:175-207`. Treat `route-lifetime0.sol62xh.md` numbers strictly as **replays**, not promised live speedups; measure live fresh and clean runs separately.
5. **D4 · Decoupled Direct Leaf Creation & Optional Two-Tier Private Publication (`[Accounting & 0550 interior cleanup proven in Slice 1 code; Direct + Tier 1/2 kernel primitives designed for Slice 4]`):** Separate the ~23–30% speedup (**direct leaf creation** via `O_CREAT | O_EXCL` in absent `Create` subtrees — zero per-dir arenas, zero per-file renames, no unnecessary `0700` `chmod` churn on normal owner-writable dirs) from **optional root isolation** (`PrivateStaged`: Tier 1 `0700` sibling / Tier 2 `0700` wrapper + verified `atomic_noreplace_rename`, default-on for `jw add` via `PreferPrivate` falling back to fast `VisibleDirect` when ineligible, and reused by `Expand`). For overwriting existing changed leaves, favor lean `DirectReplace` by default with `AtomicStagedReplace` opt-in. **`PublishThenRestrictRoot` remains rejected.**

### Honest Status Tagging & Slice 1 Code Evidence

Every claim in this RFC is tagged as **`[Proven in Slice 1 code]`**, **`[Designed for Slices 2–5]`**, or **`[Open for operator input]`**.

Slice 1 is compile-tested and verified offline in [`experiments/slice1-observation-walk/`](/experiments/slice1-observation-walk/README.md) (pure `std`, zero external dependencies, two crates enforcing compile-time sync isolation: `observe-walk` and `effect-stream`, **11/11 real-filesystem witnesses passing** under `cargo test --offline` and `cargo clippy --offline --all-targets -- -D warnings`):

| Slice 1 Witness | Measured Counters & Proven Properties |
| --- | --- |
| **Fixture 1(a)** (Read-only A-missing + B-paired) | `donor_readdir=3`, `target_readdir=5`, `donor_lstat=5`, `target_lstat=6`, `donor_read_link=0`, `peak_live_batches=1`, `peak_queued_prepared=0`, `peak_route_nodes=4`; postorder `Finish` incl. empty dirs; zero sync crate dependency |
| **Fixture 1(b)** (Mixed A-writer + B-read-only in ONE walk) | `donor_readdir=3`, `target_readdir=5`, `donor_read_link=1`, `peak_live_batches=1`, `peak_queued_prepared=0`, `peak_route_nodes=4`; A writes `a (0640)`, `empty/ (0710)`, `link -> a` streamingly while B folds counts untouched |
| **Fixture 1(c)** (Late failure + secondary cleanup error) | Late `read_link` error after `new/` + `new/a` written: A receives 0 `Finish`es, postorder `Cleanup` for `new/` then `""`, preserves primary + secondary cleanup errors, reports `visible_completed=3` on visible scope vs `0` on unpublished private stage; B completes independently |
| **Fixture 1(d) & W4** (Uncommitted `GroupVisit` drop) | Dropping uncommitted `GroupVisit` drops live slab (`active_live_batches=0`), writes 0 files, emits 0 `Finish`es, re-presents exact coordinate on next `next_step()` |
| **Cell Isolation (W2)** | Lane A failed `read_link` does NOT poison Lane B's `kind`/`attributes`/`StatKey`; Lane A successful `read_link` stays `Available::NotRequested` in Lane B |
| **Root Binding (W3)** | Explicit `bind_roots` prunes or refuses lanes BEFORE any listing (`donor_readdir=0`, `target_readdir=0`) |
| **Fixture 2** (Future-JW monorepo policy) | `donor_readdir=8`, `target_readdir=9`, `donor_lstat=10`, `target_lstat=12`, `extent_probes=3`, `peak_live_batches=1`, `peak_queued_prepared=0`, `peak_route_nodes=7`; **0 child stats** under `.jj`, `.git`, `src`, `packages/empty_pkg/README.md`; `packages/empty_pkg` never created (`CreateIfNeeded`); `cache/unchanged.bin` stays `Comparison::Equal` yet lowers to `RenewOwned`; `0550` interior dir finalized & cleaned up cleanly on failure |
| **Fixture 4** (Manifest `DeclaredExact`) | `donor_readdir=0`, `target_readdir=0`, `donor_lstat=2` (**0** on `obsolete.txt` with `source_requested: false`); `SourceObservation::NotRequested` never converts to `Absent` |

---

## 2. Cold-Start Guide: Where to Look & Expected Sequence

An engineer picking up Slice 2 cold should read and execute against this exact map of `diff-dirs` and `~/src/jj-waltz`.

### 2.1 All 8 Current Recursion / Scheduling Owners in `diff-dirs` (Collapse into ONE)

| # | Current Owner | Location | Current Role | Replacement Disposition |
| --- | --- | --- | --- | --- |
| 1 | `PolicyWalk` (+ `PlanWalk`, `Walk`) | [`tree/compare/src/walk.rs#L52-L76`](/tree/compare/src/walk.rs#L52-L76), [`L102-L131`](/tree/compare/src/walk.rs#L102-L131), [`L159-L297`](/tree/compare/src/walk.rs#L159-L297) | Sequential DFS stack + optional parallel `Frontier` | Replace with thin projection over single `Walker::next_step()` |
| 2 | `Frontier` | [`tree/compare/src/frontier.rs#L168-L650`](/tree/compare/src/frontier.rs#L168-L650) | Parallel paired-directory prefetch arena | Re-attach as read-only prefetch engine behind single `Walker` (sealed against target mutations) |
| 3 | `Coordinated<C>` | [`tree/compare/src/coordinated/mod.rs#L177-L610`](/tree/compare/src/coordinated/mod.rs#L177-L610) | Multi-target paired DFS; creates fresh `InspectionEpoch` per group (`L425`), calls `inspect_group` (`L475`) | Retire; unified `Walker` IS multi-target source-to-many |
| 4 | `audit_with_visitor` | [`tree/compare/src/audit.rs#L64-L127`](/tree/compare/src/audit.rs#L64-L127) | Standalone recursive `visit()` | Replace with thin read-only `Walker` consumer |
| 5 | `SyncCursor<C>` | [`transfer/sync/src/coordinated/mod.rs#L223-L855`](/transfer/sync/src/coordinated/mod.rs#L223-L855) | Wraps `Coordinated<C>` with application barrier; eagerly clones `Arc<DirectorySelection>` on clean groups (`L494-L505`); creates another `InspectionEpoch` in `apply_many` (`L777`) | Retire as execution driver; replace with opt-in quiescent-boundary checkpoint wrapper over streaming `Walker` |
| 6 | `LaneCall` | [`transfer/sync/src/opaque.rs#L26-L883`](/transfer/sync/src/opaque.rs#L26-L883) | Recursive opaque executor (`ChildWork::{Create, Conditional, Reconcile, Expand, Collapse}` `L99-L123`) | Retire recursion ownership; keep physical leaf/dir primitives in `kernel.rs`; drive `Create`/`CreateIfNeeded`/`Expand` streamingly and `Collapse` via read-only preflight on `Walker` |
| 7 | `opaque::cohort::apply_cohort` | [`transfer/sync/src/opaque/cohort.rs#L70-L496`](/transfer/sync/src/opaque/cohort.rs#L70-L496) | Second multi-lane recursive cohort scheduler for promoted opaque children (`Conditional` stack `L22-L50`) | Delete completely; mixed missing/paired/conditional cohorts are native to `Walker` |
| 8 | `listed::runner::run` / `group` | [`transfer/sync/src/listed/runner.rs#L114-L756`](/transfer/sync/src/listed/runner.rs#L114-L756) | Standalone multi-lane recursive manifest scheduler calling `inspect_declared_group` (`L264`) over `DeclaredSelection` ([`tree/inspect/src/declared.rs#L75-L160`](/tree/inspect/src/declared.rs#L75-L160)) | Retire recursion ownership; feed `DirectoryInput::DeclaredExact` / `TargetCensus` into the SAME `Walker` while keeping `ManifestCoverage` & `conform_retained_executable` |

### 2.2 The 5 Sticky Seams in `diff-dirs`

1. **Seam 1 (`Policy`, `RootGated`, `LegacyFull`):** [`tree/inspect/src/policy.rs#L12-L85`](/tree/inspect/src/policy.rs#L12-L85), [`L101-L342`](/tree/inspect/src/policy.rs#L101-L342); [`visitor.rs#L27-L282`](/tree/inspect/src/visitor.rs#L27-L282); [`shared.rs#L100-L103`](/tree/inspect/src/shared.rs#L100-L103), [`L295-L365`](/tree/inspect/src/shared.rs#L295-L365), [`L478-L850`](/tree/inspect/src/shared.rs#L478-L850). **Keep:** [`acquire.rs#L11-L156`](/tree/inspect/src/acquire.rs#L11-L156), [`L324-L578`](/tree/inspect/src/acquire.rs#L324-L578) (`CellState` already isolates `metadata`/`link` and `LiveFacts` masks per-lane `Demand`).
2. **Seam 2 (Routes & Eager Child Seeding):** [`tree/inspect/src/epoch.rs#L35-L254`](/tree/inspect/src/epoch.rs#L35-L254) (flat `Mutex<BTreeMap<PathBuf, Arc<OnceLock<Observation>>>>`, `invalidate_subtree` removing `parent` at `L192-L194`); [`shared.rs#L158-L207`](/tree/inspect/src/shared.rs#L158-L207) (eager unentered-child seeding loop `L175-L207`); [`tree/compare/src/coordinated/mod.rs#L425-L445`](/tree/compare/src/coordinated/mod.rs#L425-L445) (per-group `InspectionEpoch`).
3. **Seam 3 (Scopes, `CreateIfNeeded`/`Expand`/`Collapse`, Cleanup):** **Keep physical primitives** in [`transfer/sync/src/kernel.rs#L119-L588`](/transfer/sync/src/kernel.rs#L119-L588) (`DirectoryScope`, `StageSlot`, `BoundDestination`, `prepare_leaf`/`prepare_file`/`publish`, `remove_private`); replace recursive callers in [`apply.rs#L18-L288`](/transfer/sync/src/apply.rs#L18-L288), [`opaque.rs#L99-L650`](/transfer/sync/src/opaque.rs#L99-L650), and [`opaque/cohort.rs#L22-L496`](/transfer/sync/src/opaque/cohort.rs#L22-L496).
4. **Seam 4 (Checkpoints & Listed Renewal):** [`tree/compare/src/coordinated/state.rs#L104-L146`](/tree/compare/src/coordinated/state.rs#L104-L146) (`Parts` v3); [`transfer/sync/src/coordinated/mod.rs#L223-L824`](/transfer/sync/src/coordinated/mod.rs#L223-L824) (`SyncParts` v5); [`tree/inspect/src/declared.rs#L21-L107`](/tree/inspect/src/declared.rs#L21-L107) (`DeclaredNames::{Exact, TargetCensus}`, `SourceObservation::NotRequested`); [`transfer/sync/src/listed/runner.rs#L114-L756`](/transfer/sync/src/listed/runner.rs#L114-L756).
5. **Seam 5 (Facade & CLI):** [`tree/api/src/lib.rs#L29-L69`](/tree/api/src/lib.rs#L29-L69); [`app/cli/src/main.rs#L20-L46`](/app/cli/src/main.rs#L20-L46); [`transfer/sync/src/lib.rs#L80-L250`](/transfer/sync/src/lib.rs#L80-L250); [`seed.rs#L1-L164`](/transfer/sync/src/seed.rs#L1-L164).

### 2.3 Ordered Cold-Start Reading & Implementation Sequence

1. Read this RFC1 and run `cargo test --offline --manifest-path experiments/slice1-observation-walk/Cargo.toml` to inspect the live Slice 1 trait shapes.
2. Read `tree/inspect/src/acquire.rs` (kept foundation) and `tree/inspect/src/shared.rs` + `epoch.rs` (Seams 1–2).
3. Land **Slice 2** in `tree/inspect` + `tree/compare` + `tree/api`: `ObservationPolicy`, explicit `bind_roots`, lending `Walker::next_step()` (`Group`/`Finish`/`Cleanup`), active-ancestry `AdmittedRoute` stack, route-kind vs. attribute split, and delete eager child seeding.
4. Read `transfer/sync/src/kernel.rs` (kept primitives) and `opaque.rs`/`opaque/cohort.rs`/`listed/runner.rs` (Seams 3–4).
5. Land **Slice 3** in `transfer/sync`: `EffectPolicy`, streaming `DirectoryScope` (`Visible`/`CreateIfNeeded`/`Expand`), read-only preflight `Collapse`, `DirectoryInput::DeclaredExact`/`TargetCensus`, opt-in quiescent-only checkpoint wrapper, and delete `opaque.rs` recursion + `opaque/cohort.rs` + `SyncCursor` execution barrier.
6. Land **Slice 4** in `transfer/sync`: Tier 1 + Tier 2 two-tier private publication, verified `atomic_noreplace_rename`, multi-root crediting, and parallel private leaves.
7. Land **Slice 5** across `app/cli`, `examples/`, and `~/src/jj-waltz` (`transfer/workspace/src/streaming.rs`, `transfer.rs`, `workspace/lifecycle/src/ignored.rs`, `refill/engine/src/engine/`), retiring all legacy adapters and executing the 4 integrated witnesses.

---

## 3. Current `jj-waltz` vs. Forward-Looking Future `jj-waltz` App Code

### 3.1 Today's `jj-waltz` Architecture and Pain Points

Today `~/src/jj-waltz` maintains **two separate integration stacks** against `diff-dirs`, paying unnecessary allocation, hashing, stat, and serialization overhead:

- **`transfer/workspace/src/streaming.rs:102-414` (`SourceQualified`):** Implements monolithic `Policy<Context = OrdinaryRegion>` (`Initial | Search(SearchState) | SelectedMirror { root, admission }`).
  - `names()` prunes `.jj`/`.git` and known non-directories in `Search`.
  - `shape()` overloads **six unrelated concerns** into one callback: root transition, `advance()`—which computes **SHA-256 over `serde_json::to_vec(&state)` on every directory step** inside `seal()` (`L181-L192`) solely to satisfy checkpoint context hashing even though JW never persists checkpoints!—special-kind refusal, setting `Action::Directory { CreateIfNeeded }` directly in `shape()`, requesting `attributes: true` on both sides of every entry solely to inspect `metadata.dev()`, and manual `InteriorRole` wiring.
  - `select()` literally only checks `metadata.dev()`.
- **`jw add` (`workspace/lifecycle/src/ignored.rs:93-249`, `transfer/workspace/src/transfer.rs:43-200`):** Completely separate stack using pre-scan `patterns.select()` + **legacy `Visitor` `Auxiliary` (`LegacyFull` `FullVisitor`)** via `Applier::run` / `run_in_pool`. Tracked files use `seed_leaves` (`transfer/workspace/src/lib.rs:168-190`). Outer rollback (`workspace.rs:483-532`, `lib.rs:327-390`) calls `cow::remove_path` per `private_payload` root plus `fs::remove_dir_all`.
- **`jw reseed` (`refill/engine/src/engine/command.rs:224-591`, `native.rs:201-213`, `native/listed.rs:22-205`, `ordinary.rs:18-80`, `streaming.rs:485-616`):**
  - `PLANNED` calls **zero** `diff-dirs` APIs (cannot preview real filesystem drift/counts).
  - `--replace-content` uses `clear_with_visitor`.
  - Tracked renewal calls `reconcile_listed` serially with **1 receiver per call**, interleaved with per-receiver JJ transitions.
  - N1/N2 ordinary cohort constructs `SyncParts v5` + `SyncCursor` in-process (zero checkpoint persistence) and calls `cursor.apply()` **serially per pending target**, forfeiting `opaque::apply_cohort` sharing across receivers.
- **Unused surface in JW:** JW never uses durable checkpoints, `SyncCursor::refresh()`, `drive()`, `prune_here()`, `stop_lanes()`, `Walk`/`PlanWalk`/`audit`, or non-reflink `CopyPolicy`.

### 3.2 Forward-Looking Future `jj-waltz` App Code Architecture `[Designed for Slice 5; Policy shape proven in Slice 1 Fixture 2]`

Under RFC1, `jj-waltz` collapses both `jw add` and `jw reseed` onto **one** `ObservationPolicy` paired with mode-specific `EffectPolicy` adapters:

```rust
// 1. Unified neutral observation policy (shared by `jw add`, `jw reseed`, and `jw reseed --planned`)
pub struct JwOrdinaryObservation {
    patterns: CompiledPatterns,
    links: LinkSet,
    source_dev: u64,
    recipe: ComparisonRecipe, // StatKey or StatKeyAndExtents (when sharing repair is enabled)
}
// Context = OrdinaryRegion { Search(SearchState), SelectedMirror { root_id } }
// - NO SHA-256 / serde_json `seal()` on in-process walks!
// - `names(&ctx, parent_rel, name, presence, src_early, tgt_early)` prunes `.jj`, `.git`,
//   `!patterns.can_descend(...)`, and configured `links` hits using borrowed `&OsStr`
//   (0 PathBuf clones, 0 child stats on pruned subtrees).
// - `shape()` sets comparison recipe + mount-guard `attributes` demand + `default_descent` ONLY;
//   contains ZERO `Action::Directory { CreateIfNeeded }` or write authority!

// 2. Mode-specific EffectPolicy adapters (optional; `PLANNED` omits EffectPolicy entirely!)
pub enum JwOrdinaryEffect {
    AddCreateOnly { publication: PublicationPolicy, copy: CopyPolicy::ReflinkRequired },
    ReseedMirror  { ensure_sharing: bool, copy: CopyPolicy::ReflinkRequired },
}
// - `AddCreateOnly`: absent selected roots lower to `CreateDir { private_root: PreferPrivate }`
//   (supporting multiple selected roots under `umask 0022` via Tier 2 `0700` wrapper);
//   occupied selected create-only roots fail cleanly as obstructions (never merge/overwrite).
// - `ReseedMirror`: missing search ancestors lower to lazy `CreateDirIfNeeded`;
//   `Comparison::Equal` + `ExtentSharing::NotShared` lowers to explicit `RenewOwned`
//   WITHOUT falsifying `Comparison::Equal`!
// - `PLANNED`: runs `JwOrdinaryObservation` directly on `Walker::next_step()` with `FrameState = ()`
//   to produce true dry-run counts and drift diagnostics with zero sync dependency!
```

### 3.3 Explicit Subtle Frictions & Honest Tradeoffs for Future JW

1. **N2 Fail-Fast Granularity (`[Open for operator input — Fork 6]`):** Today `jw reseed` calls `cursor.apply()` serially per receiver (subtree-serial fail-fast: receiver A finishes or fails its whole subtree before receiver B mutates). Under the unified streaming `Walker`, lanes progress directory-by-directory in lockstep across shared donor listings. When lane A fails inside directory `D`:
   - *Directory-interleaved fail-fast:* caller invokes `walker.abort_all()` immediately, unwinding all open scopes on both A and B (B may have earlier visible mutations from directories visited before `D`).
   - *Independent-lane completion (Witness 7 default):* A unwinds via `Step::Cleanup`, while B continues and finishes cleanly.
   - Both behaviors are trivial caller choices on `Walker::next_step()`; JW must explicitly choose whether N2 prefers directory-interleaved abort or independent-lane completion (see Section 5.4).
2. **Mount-Boundary Guard (`dev()` / `statx` `MNT_ID`):** JW's cross-mount refusal requires comparing `st_dev` (or Linux `statx` `MNT_ID`) on non-pruned entries, which still demands `attributes` on admitted non-pruned entries. RFC1 **does not** promise eliminating `lstat` on admitted entries—the win is **zero stats on pre-stat pruned subtrees** (`.jj`, `.git`, tracked `src/`, non-matching search siblings) and **shared single donor `lstat`** across multi-receiver cohorts.
3. **`PreferPrivate` Fallback on Rare `0550` Donor Root Under `0755` Parent:** Because **`PublishThenRestrictRoot` is rejected** (D4), a `0550` payload *root* directory under a `0755` (`umask 0022`) parent cannot move out of a Tier 2 `0700` wrapper without `EACCES`. Under `PreferPrivate`, JW detects this pre-start from the donor root's mode + immediate parent's mode and falls back to ordinary visible construction **before** creating any stage. Interior `0550` subdirectories under an owner-writable (`0755`) root remain fully eligible for Tier 2 private publication.
4. **Multi-Workspace `jw add w1 w2` & Tracked `reconcile_listed` Sharing:** Donor-listing sharing across multiple receivers requires both target roots to exist when `Walker::bind_roots` starts. For multi-workspace `jw add`, JW must create sparse workspaces before launching a 2-lane cohort; for tracked `reconcile_listed`, sharing donor reads across N2 receivers requires batching JJ workspace transitions around the shared `DeclaredExact` walk rather than interleaving JJ subprocesses per receiver.
5. **Borrowed `names()` Ergonomics:** Using borrowed `(&Context, parent_rel: &Path, name: &OsStr, ...)` avoids allocating thousands of `PathBuf`s on wide directories containing pruned tracked/VCS siblings; JW's `SearchState` should match component-by-component via `&OsStr` without joining temporary `PathBuf`s.

---

## 4. Evidence-Backed Core Contracts (D1–D4)

### 4.1 D1 · Neutral Observation, Optional Effect Lowering & Lending Pull API `[Proven in Slice 1 code]`

Core crate (`tree/inspect` + `tree/compare`, witnessed by `observe-walk`) has **zero** dependency on `transfer/sync`.

```rust
// Proven in experiments/slice1-observation-walk/crates/observe-walk/src/policy.rs
pub trait ObservationPolicy: Sync {
    type Context: Clone + Eq + Debug;

    /// Explicit root binding per lane BEFORE the first directory listing.
    /// Replaces synthetic 1-slot `DirectoryAdmission::RootGated`.
    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError>;

    /// Stage 1: pre-stat name admission on strictly borrowed `&Path` + `&OsStr` (zero allocations).
    fn names(
        &self,
        ctx: &Self::Context,
        parent_rel: &Path,
        name: &OsStr,
        presence: SidePresence,
        source_early: Option<EarlyHints>,
        target_early: Option<EarlyHints>,
    ) -> NameAdmission { NameAdmission::Observe }

    /// Stage 2: post-kind recipe, demand, and optional default descent selection (ZERO Action types).
    fn shape(&self, ctx: &Self::Context, input: ShapeInput<'_>)
        -> Result<ShapeDecision<Self::Context>, PolicyError>;
}

// Proven in experiments/slice1-observation-walk/crates/effect-stream/src/policy.rs
pub trait EffectPolicy<C> {
    /// Lowers a live borrowed lane into validated immediate effects, enriching execution-only
    /// demands (`literal_link`, `attributes`) on the SAME live `AcquisitionCell`s.
    fn prepare<B: FsBackend>(
        &self,
        lane: &mut EnrichableLane<'_, C, B>,
    ) -> Result<PreparedGroup<C>, EffectError>;
}

// Proven in experiments/slice1-observation-walk/crates/observe-walk/src/walker.rs
pub enum Step<'w, P: ObservationPolicy, S, A, B: FsBackend> {
    Group(GroupVisit<'w, P, S, A, B>),       // lends live slab (active_live_batches == 1)
    Finish(DirFinish<'w, P::Context, S, A>), // postorder completion (owns S, A; lends parent_acc/parent_state)
    Cleanup(CleanupFrame<'w, P::Context, S, A>), // mandatory postorder unwind on lane failure (owns S, A; was_visited)
}
```

#### Hard Invariants Codified in Slice 1
- **Four-state availability (`Available<T>`):** `Present(T) | Absent | NotRequested | Failed(&'static str)` plus distinct `SourceObservation<T> = Observed(T) | NotRequested`.
- **Manifest `NotRequested` contract (`Fixture 4`):** For declared `Exact` entries with `source_requested: false` (e.g., owned-obsolete target leaf), the walker creates no donor `AcquisitionCell`, performs **0 donor syscalls**, exposes `SourceObservation::NotRequested`, and never converts `NotRequested` into `Absent` or write/delete authority.
- **`AcquisitionCell` cross-lane isolation (`Witness 2`):** `metadata` and `link` outcomes live in separate fields; views are strictly masked by per-lane `Demand`. A failed `read_link` for Lane A never poisons Lane B's `kind`/`attributes`/`StatKey`; a successful late `read_link` for Lane A remains `Available::NotRequested` to Lane B.
- **Uncommitted `GroupVisit` drop semantics (`Witness 4`, `Witness 8`):** Dropping `GroupVisit` without calling `commit()` immediately drops the live fact slab (`active_live_batches` returns to `0`), performs zero writes, emits zero `Step::Finish` events, and leaves the coordinate un-advanced at the top of the stack so the next `next_step()` re-presents it (or the caller explicitly invokes `abort_lane`/`abort_all`).
- **Never mutate in speculative policy callbacks:** `ObservationPolicy` and `EffectPolicy::prepare` are strictly read-only; filesystem effects execute only on committed, authorized work inside `DirectoryScope`.

#### Resolution of the 6 Open Design Forks Under Real Rust Compilation `[Proven in Slice 1 code]`

| # | Design Fork | Resolution Proven by Slice 1 | Rust Borrow-Checker / Safety Lesson Learned |
| --- | --- | --- | --- |
| **1** | `ChildDecision` / `Context` propagation | **Hybrid:** `ObservationPolicy::shape()` computes `default_descent: Option<ChildDescent<C>>`; consumer accepts or overrides in `GroupVisit::commit(CommitPlan)`. | Zero boilerplate for read-only walkers (`ObserveAll`), full override control for streaming writers attaching `DirectoryScope`s. |
| **2** | Where per-lane `WriterScope` lives | **Walker-owned generic `FrameState` (`S`, defaulting to `()` for read-only callers)** inside active DFS frames (`LaneFrame::Writer(DirectoryScope) \| LaneFrame::ReadOnly`). | Eliminates external depth-synced stacks; allows `&mut AppState` in `Group`, `Finish`, and `Cleanup` arms with zero double-borrow conflicts. |
| **3** | 2-variant vs. 3-variant `Step` enum | **3-variant `Step::{Group, Finish, Cleanup}`** with `CleanupFrame::was_visited: bool` and `DirFinish::fail_finalization()`. | **Critical bug caught by `witness_9b`:** when a parent commits sibling frames (`packages/app`, `packages/empty_pkg`) and sibling #1 fails, unentered sibling #2 (`was_visited == false`) ALREADY owns a pre-opened `FrameState` on the stack. Unwinding ALL frames owned by the failed lane guarantees zero leaked pre-opened scopes and collects primary + secondary cleanup errors (impossible via `Drop`). |
| **4** | Borrowed vs. owned `names()` signature | **Zero-alloc borrowed** `(&Context, parent_rel: &Path, name: &OsStr, SidePresence, early_hints) -> NameAdmission`. | Compiles cleanly; eliminates `PathBuf` allocations on thousands of pruned VCS/tracked siblings. |
| **5** | Active-ancestry route ownership | **Parent-linked `Arc<RouteNode>` owned by `ActiveFrame`** (Slice 2 upgrades to validated `AdmittedRoute` with `valid: AtomicBool`). | Automatically drops on postorder pop; `peak_route_nodes` stayed bounded to active stack frames (`4` on Fixture 1, `7` on Fixture 2). |
| **6** | N2 fail-fast granularity in JW | **Consumer policy on pull loop:** independent lane continuation by default (`visit.fail_lane`), or immediate directory-interleaved abort via `walker.abort_all()`. | Clean separation of mechanism from JW product preference (open confirmation item in Section 5.4). |

*Additional Rust API ergonomics refinements discovered during Slice 1 compilation:*
1. Inside `EffectPolicy::prepare(&mut EnrichableLane)`, holding an immutable `EntryView<'_>` across `lane.enrich_donor_*()` triggers `E0502`; production `EnrichableLane` should offer either a copyable `EntrySummary` or split cell-enrichment handle so callers don't need manual lexical scope blocks.
2. Inside `Step::Cleanup(mut cleanup)`, mutably borrowing `cleanup.state` while calling `cleanup.record_secondary_error()` triggers `E0499` unless the result is bound first; production `CleanupFrame` should expose destructuring or a consuming `cleanup.finish(secondary_err, visible_override)` helper.

---

### 4.2 D2 · Streaming Scope-Backed Execution, Finish vs. Cleanup & Parallelism

#### Streaming Scope Lifecycle `[Proven in Slice 1 code]`
- On pre-order `Step::Group`: each writer lane lowers its live `EnrichableLane` into an immediate `PreparedGroup` (**0 queued future prepared batches**), executes leaf effects directly inside its active `DirectoryScope`, opens child `DirectoryScope`s (`Visible`, lazy `CreateIfNeeded`, or `PrivateStage`), and commits compact child edges. The live fact slab drops immediately on `commit()` (`active_live_batches` returns to `0`).
- On postorder `Step::Finish`: each healthy lane finalizes directory permissions (including `0550`/`0710`) or publishes a `PrivateStage` atomically once, crediting visible progress. If finalization itself fails, `finish.fail_finalization(err, visible)` unwinds all remaining open ancestor frames via `Step::Cleanup` so no ancestor receives a false `Finish` (`Witness 10`).
- On postorder `Step::Cleanup`: triggered for any lane that failed during observation, preparation, leaf application, `Finish`, or caller abort. Unwinds every open frame owned by the lane (innermost first, including pre-opened pending siblings with `was_visited == false`), joins started child work, restores `0700` on finalized `0550` interiors before removing unpublished private stages (`Witness 9b`), preserves secondary cleanup errors alongside the primary error, and reports honest visible completed progress (`> 0` for earlier visible mutations, `0` for unpublished private stages — `Witness 7`).

#### Special Coupled Operations `[Designed for Slice 3]`
- **`CreateIfNeeded` (`[Proven in Slice 1 code]`):** Parent-linked `LazyAncestor` chain shared across conditional frames; materializes uncreated ancestors top-down only on the first actual child write effect (`packages/empty_pkg` never created; `packages/app` materialized lazily on `node_modules`).
- **`Expand` (leaf → directory replacement):** Open a staged `DirectoryScope` on pre-order, populate during descent, and on `Step::Finish` unlink the old leaf and rename the finalized stage into place.
- **`Collapse` (directory → leaf replacement):** Must NEVER delete a child only to discover a preserved descendant at `Finish`. Run a bounded **read-only preflight pass over the same `Walker`** to verify zero preserved descendants before removing any child or installing the replacement leaf. No secondary opaque execution engine is kept for `Collapse`.

#### Quiescent-Only Checkpoints `[Designed for Slice 3]`
- Live metadata, `AcquisitionCell`s, `DirectoryScope`s, `AdmittedRoute`s, raw FDs, private stages, and unmaterialized `CreateIfNeeded` chains **never cross a checkpoint boundary**.
- Distinguish **quiescent coordinates** (paired directories with no open private stage, unfinalized creation/replacement, or active conditional chain) from **pinned regions**.
  - Hard pause inside a pinned region returns `PauseStatus::BusyPinnedRegion` (zero extra writes).
  - Explicit draining pause settles the pinned region to its closing `DirFinish` (explicitly permitted to perform remaining writes in that region) before emitting a versioned checkpoint (`Parts` v6).
- **In-process consumers like `jj-waltz` opt out completely**, paying zero checkpoint serialization, zero `Arc<DirectorySelection>` retention on clean directories, and zero SHA-256 context hashing.

#### Three Parallelism Axes `[Designed for Slices 2–4]`
1. **Within-group parallel observation & comparison:** Because `ObservationPolicy` (`names` + `shape`) is pure and `Sync`, `tree/inspect` evaluates metadata acquisition, `StatKey`, and `ComparisonRecipe` checks in parallel on wide directories before yielding `Step::Group`.
2. **Bounded inter-directory read-only prefetch:** For pure read-only / paired walks, `Frontier` prefetches child directories ahead while delivering `Step::Group` and `Step::Finish` in deterministic native-name DFS order. Whenever a committed consumer may mutate a target tree, **target-side prefetch is sealed** against pending paths.
3. **Concurrent effects at disjoint receiver coordinates:** Inside a `PrivateStage` (or absent `Create` subtree) and across disjoint receiver lanes, sibling leaf installations and independent subdirectories execute concurrently on a caller-supplied pool, always joining started children before parent `Finish` or `Cleanup` and preserving deterministic committed outcomes. Neither a fixed width threshold nor faster parallel writes is an architectural promise; both must be measured.

---

### 4.3 D3 · Active-Ancestry Route Model `[Previewed in Slice 1; Designed for Slice 2]`

#### Root Causes Fixed
1. **Flat `Mutex<BTreeMap<PathBuf, Arc<OnceLock<...>>>>` tax (`epoch.rs:124-206`):** Measured at 1,398 ms user / 752 ms sys CPU vs. 445 ms user / 1,328 ms sys CPU at 1,500 deep packages in [`parent-memo1.sol62h.md`](/design/performance/parent-memo1.sol62h.md#route-counts).
2. **Self-inflicted parent invalidation (`epoch.rs:192-194`):** Every leaf rename removed the parent route solely because parent `mtime` changed.
3. **Eager unentered-child seeding (`shared.rs:175-207`):** Admitting all 1,500 children of a wide directory before entering child #1.
4. **Short-lived per-group `InspectionEpoch`s (`coordinated/mod.rs:425`):** Discarding live DFS ancestry on every group in clean `jw reseed`.

#### Specification
- **Active-ancestry route stack:** Each active lane frame owns a parent-linked `AdmittedRoute` node (`parent: Option<Arc<AdmittedRoute>>`, `name: OsString`, `valid: AtomicBool`). Entering a child verifies only the single new component relative to its already-admitted parent route (1 check instead of walking all ancestor components through a locked `BTreeMap`). Finishing or cleaning up a frame drops its `AdmittedRoute` automatically.
- **Separate route-kind from volatile attributes:**
  - `admit_route` establishes ONLY *"every prefix up to this path is a real non-symlink directory on the bound route."*
  - `read_endpoint_attributes` reads full `Metadata` on demand without conflating its freshness with ancestor route-kind.
  - After a successful leaf rename under `RouteValidation::ScopeStable` (default for caller-owned stable trees), the kernel retains the parent's route-kind fact, marks parent timestamps stale, and still checks the final destination grant. Under opt-in `RouteValidation::RevalidateOnChildMutation`, child mutations invalidate parent route-kind as well.
- **Delete eager child seeding (`shared.rs:175-207`):** Admit a child route only when its lane enters that child. Do not retain closed receivers for peers or cache full `Metadata` merely to answer a kind check.
- **Lifetime & invalidation rules:**
  - A child cannot retain valid ancestry through an invalidated parent (invalidating a parent invalidates its descendants).
  - A resumed call reacquires physical authority from scratch.
  - Non-DFS / random-access requests validate their path afresh without reviving the old walker.
  - Retain **named-path semantics** under caller-owned stable ancestry (an open-FD design would have to bind staging, publication, *and* cleanup to the same open object; `parent-memo1.sol62h.md` proved why fresh leaf checks cannot substitute for ancestor validation).
- **Honest measurement discipline:** In [`route-lifetime0.sol62xh.md`](/design/observation/route-lifetime0.sol62xh.md#live-reads-and-replayed-retention), the 24,026 repeated clean-reseed route reads (9,006 live logical ancestors + 13,518 shared prefixes + 1,502 newly current coordinates) and the clean peak drop from 3,015 to 17 were a **replay**, not live implementation timings. Slice 2 & Slice 5 must measure live fresh and clean runs separately, charging active state and reporting wall, user CPU, and system CPU independently.

---

### 4.4 D4 · Decoupled Direct Leaf Creation & Optional Two-Tier Private Publication `[Designed for Slice 4; Accounting & 0550 Interior Cleanup Proven in Slice 1]`

Write-side execution separates three orthogonal concerns so the **happy path stays low-overhead** everywhere:

1. **Direct leaf creation in absent `Create` subtrees (`VisibleDirect`):** The ~23–30% `jw add` speedup comes from eliminating per-directory `.diff-dirs-sync-*` staging arenas and per-file renames, NOT from root hiding. Inside any newly created absent subtree, create files directly at their final relative paths (`O_CREAT | O_EXCL`) and create normal owner-writable directories directly with their target mode (no extra `0700` `chmod` pass — only genuinely read-only donor dirs like `0550` start owner-writable and finalize on postorder `Finish`). Works on every parent mode, payload root mode, and OS/filesystem, accepting temporary same-user in-progress state.
2. **Optional root isolation (`PrivateStaged` — Tier 1 / Tier 2):** Layered cleanly onto the exact same direct-leaf `DirectoryScope` for callers wanting atomic root appearance and zero partial-path state on failure (default-on for `jw add` via `PreferPrivate`, falling back to fast `VisibleDirect` — NOT slow per-file staging — when ineligible; also reused by `Expand` for non-destructive file→directory replacement). Orthogonal to `CopyPolicy` (JW continues requiring `CopyPolicy::ReflinkRequired`).
3. **Existing-file overwrites (`DirectReplace` vs. opt-in `AtomicStagedReplace`):** When replacing an *existing* changed leaf (e.g., dirty `jw reseed`), lean `DirectReplace` (unlink/recreate + clone directly, reporting any clone error without per-file staging arena/rename overhead) keeps the happy path fast for callers that tolerate inconsistent state on failure, while `AtomicStagedReplace` remains an opt-in safety mode for callers requiring atomic preservation of the old leaf on clone failure.

#### Optional Root Isolation: Two-Tier Placement Matrix

| Tier | Immediate Parent & Payload Root Precondition | Stage Layout & Rename Primitive | Behavior & Guarantees |
| --- | --- | --- | --- |
| **Tier 1 (Private parent)** | `uid == euid && (mode & 0o7777) == 0o700` | Exclusively created sibling in same parent: `parent/.diff-dirs-stage-<id>` | Build directly (`O_CREAT \| O_EXCL`), finalize modes postorder (including **`0550` payload root**), publish once via verified `atomic_noreplace_rename` within same parent. |
| **Tier 2 (`0700` wrapper)** | `uid == euid && (mode & 0o022) == 0` (e.g., `0755`, `0750` under `umask 0022`) **AND** owner-writable payload root (`donor_root_mode & 0o200 != 0`) | Exclusively created `0700` wrapper: `parent/.diff-dirs-stage-<id>/root` | Wrapper `0700` isolates half-built contents from non-root users; parent lacks group/other write bits. **Interior `0550` subdirectories** finalize inside wrapper without issue (not reparented). Finalized owner-writable root moves out via verified `atomic_noreplace_rename`, then empty wrapper is removed. |
| **Ineligible** | Tier 2 parent + **read-only (`0550`) payload root**; OR group/world-writable parent (`0775`, `0777`, `/tmp`); OR foreign UID; OR missing verified no-replace rename primitive | None | `RequirePrivate` → refuse before effects. `PreferPrivate` → select fast **`VisibleDirect`** construction **before** starting that root (keeping the direct-leaf speedup without root hiding). **Never** `chmod` the parent; **never** retry visibly after a failed publication attempt. |

#### Explicit Rejection & Safety Boundaries
- **REJECTED: `PublishThenRestrictRoot`.** Publishing a final root name with loose permissions and calling `chmod` afterward is NOT atomic complete publication and is explicitly forbidden.
- **Verified no-replace primitive only:** Abstracted as `atomic_noreplace_rename` (Linux `renameat2(RENAME_NOREPLACE)`, macOS `renameatx_np(RENAME_EXCL)`, explicit `Unsupported` elsewhere). Never emulate with `exists()` + overwriting `rename`.
- **Stage name hygiene:** Reserve stage names against observed parent entries AND create exclusively (`mkdir` / `EEXIST` retry); name reservation alone is not atomic exclusion.
- **Multiple selected roots & parallel private leaves:** Each absent selected root (`node_modules`, `.turbo`, `packages/*/node_modules`) tracks its own stage and credits progress upon its own successful publication. Inside a private root, disjoint leaves and subdirectories may run in parallel (`O_CREAT | O_EXCL`, zero arena contention) and must join before parent `Finish` or `Cleanup`.
- **Honest progress, collision & crash boundaries:**
  - Before publication succeeds: primary failure + secondary cleanup errors reported; **0** visible payload credit (`Witness 7`, `Witness 9b`, `Witness 10`); earlier **visible** roots or ancestors remain credited honestly.
  - On late destination collision (`EEXIST`): provider preserves the existing collider and removes only its own stage.
  - After publication succeeds: subsequent failure (e.g., JW configured link setup) reports the already-published visible work. JW's outer ownership-checked rollback may subsequently remove the entire workspace (including a preserved collider). Report provider and JW boundaries separately.
  - Abrupt termination (`SIGKILL`): Linux lacks `O_TMPFILE` for directories, so an orphan stage directory may remain on disk. A recognizable stage prefix alone is NOT permission for automatic deletion.

---

## 5. Crate-by-Crate Migration, Retirement & 5-Slice Workplan

### 5.1 File-by-File Retirement Checklist

| Crate | File / Symbol | Action |
| --- | --- | --- |
| `tree/inspect` | `policy.rs` (`ObservationProfile::LegacyFull`, monolithic `Policy`) | **Retire** `LegacyFull` & monolithic `Policy`; replace with `ObservationPolicy` (`bind_root`, borrowed `names`, `shape`) |
| `tree/inspect` | `shared.rs:295-365` (`DirectoryAdmission::RootGated`) | **Delete**; replaced by explicit `bind_roots` |
| `tree/inspect` | `shared.rs:175-207` (eager unentered-child seeding loop) | **Delete**; admit child routes only on entry |
| `tree/inspect` | `epoch.rs` (flat `Mutex<BTreeMap<PathBuf, ...>>`, parent removal on child rename) | **Replace** hot path with active-ancestry `AdmittedRoute` stack + route-kind/attribute split; retain small on-demand validator for non-DFS callers |
| `tree/inspect` | `acquire.rs` (`CellState`, `LiveFacts`) | **Keep & codify** Slice 1 cross-lane isolation invariants |
| `tree/compare` | `walk.rs` (`Walk`, `PlanWalk`, `PolicyWalk`), `coordinated/mod.rs` (`Coordinated<C>`), `audit.rs` (`audit_with_visitor`) | **Retire** independent schedulers; rebuild public `walk()` / `audit()` as thin projections over single `Walker::next_step()` |
| `tree/compare` | `coordinated/state.rs` (`Parts` v3) | **Retire**; reject unsupported old versions cleanly |
| `transfer/sync` | `coordinated/mod.rs` (`SyncCursor` execution barrier, `SyncParts` v5) | **Retire** as execution driver; replace with opt-in quiescent-only checkpoint wrapper (`Parts` v6) |
| `transfer/sync` | `opaque.rs` (`LaneCall` recursive scheduler) & `opaque/cohort.rs` (`apply_cohort`) | **Delete** recursion & cohort scheduler completely; keep physical primitives in `kernel.rs` |
| `transfer/sync` | `listed/runner.rs` (standalone recursive scheduler) | **Retire** recursion; feed `DeclaredExact`/`TargetCensus` into unified `Walker` |
| `transfer/sync` | `kernel.rs` (`DirectoryScope`, `StageSlot`, `prepare_leaf`, `publish`, `remove_private`) | **Keep & extend** with streaming `Step::Finish`/`Step::Cleanup` hooks and Tier 1 + Tier 2 private publication |
| `jj-waltz` | `transfer/workspace/src/streaming.rs`, `transfer.rs`, `workspace/lifecycle/src/ignored.rs`, `refill/engine/src/engine/*` | **Migrate** onto `JwOrdinaryObservation` + `JwOrdinaryEffect`; delete `LegacyFull` `Auxiliary` visitor and per-dir SHA-256 JSON `seal()` |

### 5.2 Five-Slice Delivery Plan & Stop Gates

| Slice | Scope & Crates | Status | Explicit Stop Gate |
| --- | --- | --- | --- |
| **Slice 1** | Standalone prototype workspace (`experiments/slice1-observation-walk/`: `observe-walk` + `effect-stream`) proving D1 + D2 core contracts | **Done (11/11 witnesses passing offline)** | Compile-time zero-sync isolation of `observe-walk`, Fixtures 1(a–d), 2, 4, `AcquisitionCell` isolation, `Step::{Group, Finish, Cleanup}`, `0550` private cleanup, `peak_live_batches <= 1`, `peak_queued_prepared == 0`. |
| **Slice 2** | Production `tree/inspect` + `tree/compare` + `tree/api`: `ObservationPolicy`, `Walker::next_step()`, active-ancestry `AdmittedRoute`, route-kind/attribute split, delete eager seeding & `RootGated` & `LegacyFull`, re-attach read-only `Frontier` prefetch | Designed | All `tree/*` tests migrated; Fixture 1/2/4 parity; live active route peak matches stack depth (not wide sibling count); clean reseed route reads & CPU measured against checked-in controls (`/perf/experiments/routes/README.md`). |
| **Slice 3** | Production `transfer/sync`: `EffectPolicy`, streaming `DirectoryScope` (`Visible`/`CreateIfNeeded`/`Expand`), preflight `Collapse`, manifest `DeclaredExact`/`TargetCensus` on `Walker`, opt-in quiescent-only checkpoints (`Parts` v6), delete `opaque.rs` recursion & `opaque/cohort.rs` & `SyncCursor` execution barrier | Designed | Mixed A-missing / B-paired streaming sync passes with 1 donor listing/dir & 0 queued prepared batches; `Collapse` preserved-descendant preflight refusal; `Equal` → `RenewOwned` lowering; fresh-process pause/resume at quiescent boundaries + `BusyPinnedRegion`/drain inside pinned regions; 0 `DirectorySelection` clones on clean in-process runs. |
| **Slice 4** | Production `transfer/sync`: Decoupled direct leaf creation (`VisibleDirect` + lean `DirectReplace` default / opt-in `AtomicStagedReplace`) + optional Tier 1 / Tier 2 private root publication, verified `atomic_noreplace_rename`, multi-root, parallel private leaves, `CopyPolicy`-orthogonal | Designed | Full `VisibleDirect` + Tier 1 + Tier 2 matrix (`umask 0077` & `0022`, nested `0755` parent, `0550` interior under `0755` root, `0550` root falling back to `VisibleDirect` under `PreferPrivate`, `0775` fallback/refusal, late `EEXIST` collision preserves collider, multi-root failure after root #1 publishes, parallel direct `FICLONE`, `DirectReplace` vs `AtomicStagedReplace`, secondary cleanup error preservation). |
| **Slice 5** | `app/cli`, `examples/`, and full ambitious `~/src/jj-waltz` cutover (`jw add` multi-workspace creation reorder, N1/N2 `jw reseed`, `PLANNED`, batched JJ native transitions for multi-receiver tracked `reconcile_listed`); delete all remaining legacy code | Designed | All **4 Integrated Acceptance Witnesses** (Section 5.3) pass across `diff-dirs` and `jj-waltz`; zero legacy schedulers or selectable fallbacks remain. |

### 5.3 The Four Integrated Acceptance Witnesses (Whole-Cutover Verdict)

The unit of acceptance is the integrated replacement across `diff-dirs` and `jj-waltz`, judged against all four witnesses from `response0`:

1. **One mixed walk:** Early-pruned entries incur zero child stats; A-missing and B-paired share 1 donor listing per directory; B owns its postorder result; A's late failure runs mandatory cleanup (including pre-opened pending siblings) and never manufactures a `Finish`. Zero queued future prepared groups; explicit memory accounting on wide inputs and lagging receivers.
2. **One resource model:** Run fresh `jw add`, clean and mixed 1-/2-receiver `jw reseed`, and tracked manifest renewal through real command entry points. Report route reads, listings, peak retained bytes and handles, wall/user/system CPU, and actual filesystem operations separately against checked-in controls with observer-off timings. Never sum speedups from separate experiments.
3. **One publication contract:** Exercise both Tier 1 and Tier 2 placements, multiple selected roots, strict CoW (`ReflinkRequired`), late `EEXIST` collisions, a full read-only `0550` interior subtree, Tier 2 refusal/fallback for a `0550` payload root, injected failure after an earlier root is visible, parallel cleanup, and failure in JW link setup after successful publication. Verify final name, modes, visible progress, and post-rollback workspace state separately.
4. **Actual retirement:** Trace the read-only CLI, consumer-defined assessor, mirror, coordinated JW commands, and checkpoint restore to their recursion owner. Every path must land on the single `Walker`. Zero legacy schedulers (`PolicyWalk`, `Coordinated`, `audit_with_visitor`, `SyncCursor` driver, `LaneCall`, `opaque::cohort`, `listed::runner` loop), zero `LegacyFull`, zero `RootGated`, and zero selectable old-engine fallbacks remain in the candidate.

### 5.4 Locked Operator Decisions (Ready for Slice 2) `[Locked]`

1. **Soft, low-obligation fail-fast only:** Do NOT pollute the engine with heavy cross-thread cancellation/signalling machinery chasing strong fast-fail guarantees. Cheap, natural stops (e.g., `walker.abort_all()` at pull-loop group boundaries or not starting newly queued parallel items after a failure, alongside report-at-end error collection) are fine; strong preemption is explicitly out of scope.
2. **Decoupled low-overhead direct writes + optional root isolation (`PreferPrivate` Tier 1+2 default-on):** Direct absent-subtree leaf creation (`VisibleDirect` — zero per-dir arenas, zero per-file renames, and zero unnecessary `0700` `chmod` churn on normal owner-writable dirs) is the core fast path. Optional root isolation (`PrivateStaged` Tier 1/2 + `atomic_noreplace_rename`) layers cleanly on top, enabled by default for `jw add` via `PreferPrivate` (falling back to fast `VisibleDirect` when ineligible) and reused by `Expand`. For overwriting existing changed leaves, lean `DirectReplace` keeps the happy path low-overhead while `AtomicStagedReplace` is opt-in.
3. **Full ambitious Slice 5 on `jj-waltz`:** Go all the way — reorder multi-workspace `jw add` sparse creation and batch JJ native transitions in Slice 5 so both ignored payloads *and* tracked `reconcile_listed` unlock multi-receiver donor sharing across workspaces.
4. **Zero migration / forward-only:** Never build migration or compatibility shims for old checkpoint formats (`Parts` v3 / `SyncParts` v5) or old APIs. Keep the clean forward-only quiescent checkpoint surface minimal for the library/CLI continuation contract, with zero overhead for in-process `jj-waltz`.
