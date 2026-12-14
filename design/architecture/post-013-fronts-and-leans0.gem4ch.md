---
type: ArchitectureCrossroads
title: "Post-0.13 crossroads: strategic fronts, competing candidates, and inspectable leans"
description: "Equips the post-0.13 decision junction for diff-dirs without flattening options into one compulsory pipeline: verified ground and missing prerequisites at 175c9c22, four distinct opportunity fronts across payoff horizons, competing candidate designs, explicit leans with sacrifices and flip conditions, and concrete tactical next moves."
resource: /design/architecture/post-013-fronts-and-leans0.gem4ch.md
status: draft
generated: { by: "model:google/gemini-4-carbon#high", at: "2026-12-14" }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: "Developed non-flattened post-0.13 opportunity fronts, candidate comparisons, and inspectable leans (including re-evaluating listed physical-kernel priority against measured 103 ms vs 1,500 ms JJ subprocess costs)."
  - resource: /design/architecture/correspondence-and-returns-rfc2.gem4ch.md
    revision: 94bbe775
    title: "Technical specification of the five post-0.13 candidate pillars."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    revision: bb2e2d33
    title: "Cross-tree correspondence inquiry (Pick Two, Directory Linker, Clean-Input Publisher, and substitutable returns)."
  - resource: /design/architecture/assessment-first-zoomed-out0.gem4ch.md
    revision: 71daea1b
    title: "Paths-not-taken acid test of diff-dirs 0.13.0 and jj-waltz Slice 5B."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    revision: 1186a0e9
    title: "Post-cutover provider review identifying deleted recipe_tests.rs, facade Report loss, and selection/return fold needs."
  - resource: /design/architecture/jw-native-evidence-rfc0.gem4nh.md
    revision: d22a1b78
    title: "Forensic attribution of 152 jj + 4 git subprocesses on N2 reseed and staged OperationSnapshot / jj-lib plan."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: 3687a7b3
    title: "Entry 0–8 stream-guard timing, allocator-census (8,154 allocs on pruned-search), and syscall baselines."
  - resource: /perf/results/assessment-first-013/README.md
    revision: 1186a0e9
    title: "Matched old/new release JW timings, syscall traces, and projection counterexamples."
---

# Post-`0.13` Crossroads: Strategic Fronts, Competing Candidates, and Inspectable Leans

⇄ [`correspondence-and-returns-rfc2.gem4ch.md`](correspondence-and-returns-rfc2.gem4ch.md) specifies *how* five post-`0.13` capabilities fit onto `Walker<P, S, A>`. A technical blueprint alone, however, risks flattening distinct choices into one mandatory five-slice march.

This document equips the **decision junction** after `0.13.0` (`175c9c22`): where our verified ground actually stands, which **opportunity fronts** pull `diff-dirs` toward meaningfully different futures, what **competing candidates** exist inside each front, and **my inspectable leans** — including what each lean sacrifices, where I am uncertain, and what evidence or preference would flip my vote.

---

## 1. Verified Ground vs. Unfinished Business at `175c9c22`

Before choosing new fronts, separate what is **proved in code**, **used by a real consumer**, and **quietly missing** after the `0.13` cutover:

| Standing | What Is Actually True Today |
| --- | --- |
| **Implemented & verified in `diff-dirs` `0.13.0`** | Single pull traversal owner (`Walker<P, S, A>`), zero legacy schedulers (`-24.8k` net lines), slot-bound `SyncStream`, two-tier `PreferPrivate` + `atomic_noreplace_rename`, `ParallelLeafWorkers`, bounded `J`/`K`+1 `WalkerPrefetch`, read-only `SelectionBuilder::preview` (`f0c6a150`), and all 8 `annealing1` correctness fixes (`dd26f6e1..175c9c22`). |
| **Used & measured in `jj-waltz` (`286a7e63`)** | Multi-workspace `jw add` and N1/N2 `jw reseed` run end-to-end on `SyncStream` + `reconcile_listed`. At 12k ignored files (`N=2`), `jw add` is **-50%** wall time and `jw reseed` is **-26% to -32%** (ordinary phase **4.1×–10× faster**). On 1k–2k-file reseeds, `ordinary_ms` is down to **`12–53 ms`**, while **`152` `jj` CLI spawns (`1,000–1,800 ms`)** dominate total command time. `jj-waltz` has *not yet* pulled `f0c6a150` (`SelectionBuilder::preview`, `donor_paired_listings`) or `175c9c22` (`0550` `LazyAncestor` lease). |
| **Quiet gaps left by the `0.13` cutover** | 1. **Deleted `file-comparison` invariant suite:** Slice 5.3 (`2e2ec856`) deleted 1,595 lines of `tree/inspect/src/recipe_tests.rs` (actual-EOF checks beyond admitted length, shrinking/changing file `Unresolved` verdicts, disabled-backend `Unsupported` handling, unequal-lane source-memo masking).<br>2. **Lossy `facade::mirror` `Report`:** `facade.rs` currently sets `observed: None` and `planned = visible_completed`, losing pre-`0.13` comparison reporting.<br>3. **Stale excluded examples & crate READMEs:** `examples/{cursor,walk,assessment-first,assessment-lowering}` and four crate-level READMEs still reference `0.12.0` symbols (`SyncCursor`, `Applier`, `Visitor`). |

**My Prerequisite Lean (Non-Negotiable Hygiene Before Any Feature Front):**
Recover the deleted `recipe_tests.rs` behavioral invariants onto `observe_group` (`2e2ec856~1:tree/inspect/src/recipe_tests.rs`) and archive or migrate the four stale `0.12.0` examples/READMEs. Right now `file-comparison` *compiles*, which is much weaker than proving `exact_bytes()` still catches truncated/growing files and cross-lane mask leaks.

---

## 2. Four Opportunity Fronts Across Different Payoff Horizons

These fronts are **not** sequential phases of one task; they serve different users and pay off across different horizons.

### Front A · Truthful Explanations & Putting `0.13` Fully to Use (`#iterative` — Immediate Consumer & Facade Payoff)

- **Outcome offered:** One coherent answer from a reconciliation run — *what was observed, what was sealed, which conditional directories actually materialized, and what became visible or blocked* — usable by `facade::mirror`, `jj-waltz` (`--dry-run --inspect` + per-selected-root explanations), and beside-writer readers.
- **Competing Candidates:**
  - **Candidate A1 — Defaulted `ReturnFold` trait on `SyncStream<P, E, F = DefaultReturnFold>`:** Zero-cost generic fold receiving post-`seal()` `PlannedAction`s and post-`Finish` scope outcomes (`DirReturnOutcome`).
  - **Candidate A2 — Built-in rich `StreamLaneReport` counters (no new trait):** Keep `SyncStream<P, E>` non-generic over folds; just add `planned_counts` (`created`, `replaced`, `removed`, `materialized_conditionals`) and `observed_counts` directly into `StreamLaneReport`.
  - **Candidate A3 — Raw `Walker` composition for rich callers:** Leave `SyncStream` narrow; callers wanting per-root explanations or custom beside-writer outputs drive `Walker` + `StreamScope` directly.
- **My Lean:** **Lean toward A1 (`ReturnFold`), with A2 as a genuinely tempting runner-up if we only cared about `facade::mirror` and `jj-waltz` counts.**
  - *Why A1 beats A2:* A2 fixes `facade::mirror` and deletes `jj-waltz`'s pre-seal `AtomicU64` counters with zero new traits, **but** A2 still hardcodes what a beside-writer reader can compute — blocking both per-selected-root explanation trees in `jj-waltz` and [`gpt63ax`'s *Clean-Input Static Publisher*](assessment-first-zoomed-out0.gpt63ax.md#a-publisher-whose-inputs-compare-clean) (building a search index beside a writer). Because `F = DefaultReturnFold` defaults cleanly, A1 buys generality at almost the exact implementation cost of A2.
  - *What A1 sacrifices:* A third type parameter on `SyncStream`.
  - *Uncertainty & flip condition:* When we wire `jj-waltz` onto `SelectionBuilder::preview` + per-root explanations, if routing ancestors (`CreateIfNeeded` above a selected root) make per-root attribution awkward inside a generic `ReturnFold`, I would switch to **A2** in `diff-dirs` and keep per-root explanation folding in `jj-waltz`.

---

### Front B · Physical Declining & `O(dirty)` Subtree Focus (`#iterative` + `#forward-looking` — Dual Immediate & Strategic Payoff)

- **Outcome offered:** Make narrow questions over large trees cost `O(admitted_work)` instead of `O(raw_tree)` — both within wide pruned directories and across 200k-file monorepos when an external dirty set or earlier pass has already localized the changed paths.
- **Competing Candidates:**
  - **Candidate B1 — Stateless Pre-Prune K-Way Sorted Merge + `DeclaredDirectory::Physical` in `DirectoryInput::Manifest`:** Run `ObservationPolicy::names()` on sorted `(OsString, Option<EarlyFacts>)` dirents *before* allocating `AcquisitionCell`s/`PathBuf`s, and add one `DeclaredDirectory::Physical` variant (~15 LOC) so `Manifest` walks can step through `Exact` clean routing ancestors and drop into full `Physical` scans only on dirty subtrees.
  - **Candidate B2 — Built-in Persistent Stat/Tree Cache in `diff-dirs`:** Persist last run's directory observations on disk so `diff-dirs` skips unchanged subtrees on its own.
  - **Candidate B3 — Substitutable Cached Subtree Returns in `Walker`** ([`gpt63ax` §"can a return replace a visit?"](assessment-first-zoomed-out0.gpt63ax.md#the-other-big-fork-can-a-return-replace-a-visit)): Add a core `Walker` hook letting callers inject a saved child accumulator instead of entering a child directory.
- **My Lean:** **Strongest conviction in the whole roadmap — do B1 early; reject B2; defer B3.**
  - *Why B1 wins:* `pruned-search` spending `8,154` heap allocations (`1.17 MB`) to observe `33` files is a concrete measured leak in [`cutover-log0.gem4nh.md`](../performance/cutover-log0.gem4nh.md) today, and fixing it speeds up *every* pruned 2-tree and N-tree walk with zero API complexity. Adding `DeclaredDirectory::Physical` (~15 LOC) keeps `diff-dirs` completely **stateless** (zero cache-coherency bugs!) while letting external owners that *already* track generations (`jj-lib` `TreeDiffIterator`, `btrfs subvolume find-new`, Watchman, or a Round-1 survey) achieve `O(dirty)` walks.
  - *What B1 sacrifices:* Standalone CLI runs without an external dirty-set producer still `readdir` every non-pruned directory.
  - *Flip condition for B3:* Only revisit B3 if two real read-only consumers (e.g., repeated multi-drive surveys + static-site generators without VCS/Btrfs journals) demonstrate an immutable directory-identity certificate that commutative user-code pruning cannot already express.

---

### Front C · Cross-Tree Correspondence & Multi-Tree Programs (`#net-new` + `#forward-looking` — Scope-Expanding Horizon)

- **Outcome offered:** Turn `diff-dirs` into a natural substrate for programs that read 3–20 trees *together* (*Pick Two* field-drive planner, *Directory Linker* collision analyzer, N-way drift/dedup matrices) and emit compact decision tables plus residual file lists for `seed_leaves` / `Manifest`.
- **Competing Candidates:**
  - **Candidate C1 — Specimen-Gated Minimal Core (`ObservedGroup::correspondences` + `Walker::bind_peers` + external `CoordinateFold`):** Build *Pick Two* and sparse *Directory Linker* as runnable examples against `0.13.0` first; promote only the zero-alloc slot-backed `correspondences` cursor (`0..slots.len()`), peer-only `bind_peers` (no dummy donor probe), and an external `CoordinateFold` helper.
  - **Candidate C2 — Rich Multi-Tree Engine:** Bake `Step::CoordinateFinish` into `Walker`, add peer-to-peer live comparators across target lanes, chunk-lockstep `ceil(k/q) B` userspace readers, and dual-mask branch-and-bound helpers.
  - **Candidate C3 — Stay Strictly 1-Donor-to-N-Receivers (Zero New Core APIs):** Treat N-tree correspondence as an advanced user-space recipe over `Walker` + `ObservedLane`, changing nothing in `tree/inspect` or `tree/compare`.
- **My Lean:** **Lean toward C1 (specimen-first gate, expecting `bind_peers` and slot-backed `correspondences` to earn promotion while keeping `CoordinateFold` external) — and explicitly lean AGAINST C2.**
  - *Why C1 over C2 and C3:* Inside [`ObservedGroup`](/tree/inspect/src/observation.rs#L823-L830), `slots: Vec<LiveEntrySlot>` already aligns all participating lanes by shared `slot_idx`. Hiding that alignment forces sparse peer consumers (*Directory Linker*) into awkward merge loops or fake carrier lanes, whereas exposing `correspondences(&lanes)` takes ~80 LOC with **zero allocations, zero string comparisons, and zero penalty to 2-tree callers**. Conversely, C2 drags speculative complexity into `Walker` and `recipe_acquire.rs` before a single external user exists.
  - *Honest priority check vs. Fronts A & B:* Front C is **intellectually the coolest idea on the table**, *and* it currently has **zero live production consumers** (whereas `jj-waltz` is live today). That is why C1 starts with a small runnable specimen gate rather than preempting Front A or Front B.
  - *Flip condition toward C3:* If the Slice 0 *Pick Two* and *Directory Linker* specimens turn out clean and readable in ~80 lines over today's `0.13.0` API (needing only `bind_peers` to avoid a dummy donor path), I will happily drop `correspondences` and `CoordinateFold` and ship the examples as pure architectural recipes!

---

### Front D · Extended File/Storage Fidelity (`xattr` & Sharing) and `listed` Physical Consolidation (`#net-new` / `#iterative` — Split Urgency!)

In [`correspondence-and-returns-rfc2.gem4ch.md`](correspondence-and-returns-rfc2.gem4ch.md), Pillar 4 (`xattr` + Btrfs sharing) and Pillar 5 (`PhysicalDirKernel` under `listed/walker.rs`) sat side by side in Slice 4. Looking harder at the measured numbers, **my lean splits sharply between the two**:

#### D-1: `diffdir-tree-xattr` & Btrfs `SharingVerdict` (On the Board — Build via Lazy Auxiliary Slots)
- **Candidates:**
  - **D1a — Lazy auxiliary slots on `AcquisitionCell` / `ObservedLane` / `EnrichableLane`:** Keep `Comparison` strictly about logical file/symlink/dir equivalence; query `xattrs(namespace_filter)` or `sharing_verdict()` lazily on demand (`0` syscalls when undemanded; `Equal` + `Independent` lowers cleanly to `RenewOwned` without falsifying `Comparison::Equal`).
  - **D1b — Expand `ComparisonRecipe` and `Comparison` variants:** Fold `xattr` and extent-sharing directly into `ComparisonRecipe::evaluate()`.
- **My Lean:** **Strong lean toward D1a whenever you want to pull `diffdir-tree-xattr` off the Beads board.** D1b conflates *"bytes changed"* with *"bytes match, xattr or Btrfs extent sharing differs,"* breaking audit/explanation clarity.

#### D-2: Refactoring `listed/walker.rs` Onto Shared `PhysicalDirKernel` (RE-EVALUATED — Defer Full Refactor!)
- **Candidates:**
  - **D2a — Full `PhysicalDirKernel` unification now:** Rewrite `ListedScope` (~500 LOC touched in a 1,983-line file) to replace per-directory `tempfile::TempDir` staging with `StreamScope`'s direct `O_CREAT | O_EXCL`, `WriteAccess`, and `ParallelLeafWorkers`.
  - **D2b — Tiny surgical safety patch now (~15 LOC), defer full `TempDir` refactor until post-JJ-batching benchmarks:** Swap `ListedScope`'s `AbsentOnly` `symlink_metadata` + `fs::rename` check-then-rename for `platform::atomic_noreplace_rename` (closing the TOCTOU gap), and **leave `ListedScope`'s staging architecture alone** until `jj-waltz` eliminates its `1,500 ms` JJ subprocess bottleneck.
- **My Lean:** **Lean strongly toward D2b (CHANGED from RFC2's initial table!).**
  - *Why the numbers changed my mind:* In the Slice 5B release benchmarks, `tracked_install_ms` for 514 tracked reflinks across 2 receivers took **`103 ms` out of `1,843 ms` total wall time (5.6%)**. Even cutting `tracked_install_ms` in half right now saves ~50 ms while risking regressions across 25 subtle manifest-ownership and partial-retirement invariants — whereas [`jw-native-evidence-rfc0.gem4nh.md`](jw-native-evidence-rfc0.gem4nh.md) targets **`1,000–1,500 ms`**!
  - *Flip condition toward D2a:* Once `jj-waltz` lands `OperationSnapshot` / `embedded-jj-read` (dropping total `reseed` from `~1,800 ms` to `~150–300 ms`) *or* on a 50k-tracked-file monorepo `jw add` benchmark where `reconcile_listed` `TempDir` churn visibly dominates wall time, D2a immediately earns its keep.

---

## 3. Summary of My Recommended Ordering & Tactical First Moves

Rather than one monolithic `0.14` bundle, here is the **exact priority order I lean toward**, separating immediate high-certainty wins from gated explorations:

| Priority | Move | Front | Horizon / Role | Concrete Deliverable & Gate |
| --- | --- | --- | --- | --- |
| **1 (Do now — hygiene)** | **Recover `recipe_tests` & clean `0.12` doc/example residue** | Ground | Protects existing `0.13` claims | Port `2e2ec856~1:tree/inspect/src/recipe_tests.rs` invariants onto `observe_group`; update/archive the 4 excluded `0.12` examples & crate READMEs; swap `ListedScope` `AbsentOnly` rename to `atomic_noreplace_rename` (~15 LOC). |
| **2 (Do now — consumer ROI)** | **Consumer track: `jj-waltz` `0.13` polish uptake + JJ `OperationSnapshot` batching** | Consumer + Front A | Puts `0.13` to full use (`~1,000+ ms` target) | In `~/src/jj-waltz`: consume `SelectionBuilder::preview` + `donor_paired_listings` + `175c9c22` `0550` fix, restore `WorkspaceClearObs` `dev()` guard, replace `jw add` `IgnoreRules` git subprocess with `FrozenIgnore`, and execute [`jw-native-evidence-rfc0.gem4nh.md`](jw-native-evidence-rfc0.gem4nh.md) Slice 1. |
| **3 (Do next in `diff-dirs`)** | **Pre-prune k-way sorted merge + `DeclaredDirectory::Physical` + `SyncStream` `ReturnFold`** | Fronts B & A | Immediate alloc/facade win + unlocks `O(dirty)` | Cut `pruned-search` `8,154` allocs via pre-prune sorted merge; add `DeclaredDirectory::Physical` (~15 LOC); land `ReturnFold` so `facade::mirror` recovers full `Report` parity and `jj-waltz` drops pre-seal atomics. |
| **4 (Gate by specimen)** | **Run *Pick Two* & *Directory Linker* specimens → promote `bind_peers` & `correspondences`** | Front C | Tests & unlocks multi-tree identity | Build both specimens in `experiments/` first; promote `Walker::bind_peers` and zero-alloc `ObservedGroup::correspondences` (plus external `CoordinateFold` if sparse linker needs it) only after measuring against 2-tree `stream-guard` controls. |
| **5 (Pull when wanted)** | **`diffdir-tree-xattr` (+ Btrfs `SharingVerdict`) via lazy auxiliary cells** | Front D-1 | Net-new capability (`diffdir-tree-xattr` bead) | Implement isolated lazy xattr slot on `AcquisitionCell` / `EnrichableLane` + `StreamScope` xattr preservation (`0` syscalls when undemanded). |
| **6 (Defer until hot)** | **Full `PhysicalDirKernel` refactor under `listed/walker.rs`** | Front D-2 | Preserved option | Hold until post-JJ-batching monorepo benchmarks show `tracked_install_ms` (>100 ms) is a top-2 bottleneck. |
