---
type: ExecutionFindings
title: "Wave 2 correspondence specimens on diff-dirs 0.13.0: friction, measurements, and API promotion evidence"
description: "Concrete ergonomics, borrow-checker findings, dense-vs-sparse wide-absent measurements, Round 1 vs Round 2 residual-query savings, and evidence-gated recommendations for Waves 3 and 5 from building Pick Two and Directory Linker strictly against diff-dirs 0.13.0."
resource: /design/execution/correspondence-013-findings0.gem4cm.md
status: draft
generated: { by: "model:google/gemini-4-carbon#medium", at: "2026-12-14" }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: "Commissioned Wave 2 correspondence specimens and evidence-gathering pass against 0.13.0."
  - resource: "agy://2cb2c4a3-ae8f-4486-9781-76c2409565b0"
    title: "Implemented examples/correspondence (Pick Two, Directory Linker, user-space RowCursor), ran offline tests/clippy, and captured all reported counts."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Accepted five-wave build plan and binding refinements gating Wave 2, Wave 3, and Wave 5."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    title: "Pick Two, Directory Linker, post-unplug seed_leaves, and decisive-unknown multi-round specification."
  - resource: /design/architecture/post-013-fronts-response0.gpt63a.md
    title: "Missing-member completeness semantics, 20-tree probe-ratio question, and independent API promotion criteria."
  - resource: /tree/compare/src/walker.rs
    title: "0.13.0 Walker, GroupVisit, Step::Finish ordering, and bind_roots_with_config source_root probe."
  - resource: /tree/inspect/src/observation.rs
    title: "0.13.0 ObservationPolicy, DirectoryInput, ObservedLane, and ObservationCounters."
  - resource: /transfer/sync/src/seed.rs
    title: "0.13.0 seed_leaves compatibility installer used for post-unplug supplement materialization."
verification:
  method: "Executed cargo test --offline (13/13 integration tests), cargo clippy --offline --all-targets -- -D warnings (0 warnings), and cargo run --offline on examples/correspondence/Cargo.toml with zero edits to tree/* or transfer/*."
  scope: "Logical I/O counters, admitted-entry counts, row-cursor head probes, and exact-byte comparison byte counts on deterministic temp-directory fixtures on Linux."
---

# Wave 2 Correspondence Specimens on `diff-dirs` `0.13.0`

Both **Pick Two** ([`examples/correspondence/src/pick_two.rs`](/examples/correspondence/src/pick_two.rs))
and **Directory Linker** ([`examples/correspondence/src/linker.rs`](/examples/correspondence/src/linker.rs))
built and passed all 13 integration tests strictly against unmodified `0.13.0`
public APIs (`diff-dirs-tree-api` with `file-comparison` and
`diff-dirs-transfer-sync::seed_leaves`).

---

## 1. Verdict on `GroupVisit` Lifetimes and Borrow-Checker Ergonomics

**No fundamental borrow-checker conflict exists in `GroupVisit` or `Step<'w, ...>`.**

Because [`GroupVisit::lane(&self, lane: usize)`](/tree/compare/src/walker.rs#L424-L426)
takes `&self`, a consumer can simultaneously hold `Vec<ObservedLane<'_, C>>`
across all participating lanes, run a multi-lane dense check or sparse row
merge, drop the immutable borrows, mutate `g.lane_acc_mut(CARRIER)`, and consume
`g.commit(...)` or `g.commit_default()`.

Two concrete lending-loop ergonomic edges surfaced in real user code:

1. **Aborting all lanes from inside `Step::Group`:** `GroupVisit` exposes
   `fail_lane`, not `abort_all`. In Rust, `while let Some(step) = walker.next_step()?`
   keeps the `?` `ControlFlow` temporary alive through the loop body, so calling
   `walker.abort_all(...)` inside `while let` triggers `E0499` even after
   `drop(g)`. Strict all-or-nothing consumers (such as *Pick Two* and Round 2
   walks) therefore use a `loop { let mut abort_msg = None; match walker.next_step()? { ... } if let Some(msg) = abort_msg { walker.abort_all(msg); } }`
   pattern. Adding `GroupVisit::abort_all` (or documenting the `loop` pattern)
   is an easy polish item, not a lifetime blocker.
2. **Cross-group scratch reuse for borrowed rows:** A user-space
   `Vec<RowMember<'a>>` (holding `EntryView<'a>`) cannot be allocated once
   outside the `walker.next_step()?` loop and reused across successive
   `Step::Group` steps because `'a` is bound to a single group borrow.
   Declaring `row_scratch` inside `Step::Group` still avoids per-row allocation
   within a directory, but pays one small `Vec` per visited directory. In
   contrast, a Wave 5 slot-ID cursor whose scratch holds lifetime-free integer
   indices (`Vec<usize>` or `Vec<(usize, usize)>`) **can** be reused across the
   entire walk with zero per-directory scratch allocation.

---

## 2. Concrete `0.13.0` API Friction Inventory

| Area | Friction observed on `0.13.0` | Consumer workaround used in Wave 2 | Evidence-gated recommendation |
| --- | --- | --- | --- |
| **Peer-only `TargetCensus` binding** | [`Walker::bind_roots_with_config`](/tree/compare/src/walker.rs#L746-L754) unconditionally accepts and probes `source_root` via `probe_root_optional`, even when every lane enters with `Sides::TARGET_ONLY` under `DirectoryInput::TargetCensus`. | Pass `&layers[0].root` as a dummy real directory `source_root` in [`linker.rs`](/examples/correspondence/src/linker.rs). Verified `donor_listings == 0` and `donor_metadata_acquisitions == 0`. | **Promote `Walker::bind_peers` in Wave 5.** A peer union has no donor; forcing callers to fabricate a dummy `source_root` is an honest API seam defect. |
| **Multi-lane sparse row merging** | `ObservedGroup` aligns names internally into sorted `slots`, but exposes only lane-local `ObservedLane` views. Consumers must write ~95 lines of borrowed k-way merge boilerplate (`RowCursor` in [`src/lib.rs`](/examples/correspondence/src/lib.rs)) and perform `O(K)` name-byte comparisons per row. | Implemented `RowCursor<'a, C>` with per-directory reusable `Vec<RowMember<'a>>`. | **Promote slot-ID `correspondences` in Wave 5**, backed by lifetime-free caller-reusable scratch and verified against the 20-disjoint vs. 20-identical probe ratio below. |
| **Joint postorder return (`CoordinateFold`)** | Dense *Pick Two* uses lane `0` as carrier with built-in `A = Option<Box<DirAcc>>`. *Directory Linker* emits all conflicts and claims live in `Step::Group` and needs no postorder fold. Sparse base-retiring *Pick Two* can retire lane `0` at an ancestor, so no single lane visits every master directory. | A **22-line** user-space `Vec<CoordFoldFrame>` DFS stack (`relative`, `remaining_lanes`, `acc`) relying on `Walker`'s deterministic DFS finish order. | **Keep `CoordinateFold` in example code (do NOT add to core in Wave 5).** Neither dense *Pick Two* nor *Directory Linker* needed it, and sparse *Pick Two* expressed it cleanly in 22 lines without enlarging `Step` or checkpoints. |
| **Per-lane identity in `ObservationPolicy::names`** | [`ObservationPolicy::names`](/tree/inspect/src/observation.rs#L282) takes `&Self::Context` without `lane: usize`, unlike `bind_root` and `shape`. | *Directory Linker* carries `type Context = usize` (initialized from `root.lane` in `bind_root`) solely to route per-layer exposure filters in `names()`. | Small ergonomics gap; document or pass `lane: usize` only if `ObservationPolicy` already changes, otherwise `Context` carries it cheaply. |
| **Missing-member completeness signaling** | A sparse merged row `{A}` looks identical whether layer `B` listed `lib/` completely with no `z` or had `lib/z` on disk and declined it in `names()`. | Track per-directory `obs.pruned_names() > 0` propagated down ancestor routes plus `LaneOutcome::Completed` on all required lanes to separate `UniqueInTrees` from `UniqueAmongExposedClaimsOnly`. | Preserved cleanly in application code using existing `ObservedLane::pruned_names()` and `Walker::outcomes()`. Wave 5's `correspondences` doc contract must explicitly preserve this distinction. |
| **Round 2 declared routing prefixes** | [`DirectoryInput::DeclaredExact`](/tree/inspect/src/observation.rs#L424) requires every ancestor prefix directory to be explicitly materialized in the `BTreeMap<PathBuf, Vec<DeclaredEntry>>` (`"" -> [north]`, `north -> [night]`) and cannot reopen a physical subtree beneath a routed prefix. | Wrote `build_declared_exact_map` (~30 lines in [`src/lib.rs`](/examples/correspondence/src/lib.rs)) for exact leaf Round 2 queries. | **Direct input for Wave 3 focused traversal (`DeclaredDirectory::Physical`):** exact leaf Round 2 already achieves 0 `readdir` listings; Wave 3 extends this same routing-prefix mechanism when a follow-up needs to reopen a physical subtree without confusing routing prefixes with deletion/replacement authority. |

---

## 3. Measured Results

### 3.1 Dense Carrier vs. Sparse Base-Retiring Reader (*Pick Two*)

Measured on two deterministic fixtures (zero retained names in `Save::QuoteOnly`):

| Fixture | Reader | `donor_listings` | `target_listings` | `groups_presented` | `admitted_lane_entries` | `comparisons_evaluated` | `comparison_bytes` | `retained_names` |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Wide absent demo** (`shared/keep` + `absent_wide` 10 subdirs × 20 files = 200 absent files on all 3 drives) | Dense carrier (`survey_dense`) | 13 | 6 | 13 | **639** | 3 | 24 | 0 |
| **Wide absent demo** (same fixture) | Sparse base-retiring (`survey_sparse`) | 13 | 6 | 13 | **219** | 3 | 24 | 0 |
| **Mixed absent test** (`shared` 5 files + `partial_no_b` 10 files missing on B + `absent_wide` 200 files / 10 subdirs missing on A, B, C) | Dense carrier (`survey_dense`) | 14 | 8 | 14 | **690** | 35 | 470 | 0 |
| **Mixed absent test** (same fixture) | Sparse base-retiring (`survey_sparse`) | 14 | 8 | 14 | **260** | 35 | 470 | 0 |

Key takeaways:

- `0.13.0` already shares `donor_listings` (`13` vs `13`, `14` vs `14`) and avoids
  target `readdir` calls on missing subtrees (`target_listings` identical) because
  both readers descend missing branches with `Sides::SOURCE_ONLY`.
- Retiring impossible bases in `survey_sparse` cuts `admitted_lane_entries` by
  **65.7%** (`639 -> 219`) on the 3-drive wide-absent demo and by **430 entries
  (62.3%)** (`690 -> 260`) on the mixed partial + wide-absent fixture, scaling
  linearly as `(N - 1) / N` with candidate drive count `N`.
- In Wave 3, per-admitting-target early admission will further reduce wasted
  cell construction when a drive has many unrequested extra siblings that
  `names()` prunes before `lstat`.

### 3.2 "Second Question on the First Answer" (Round 1 vs. Round 2)

#### Program 1 — *Pick Two* Decisive-Unknown Round 2

| Scenario | Round 1 `comparisons` / `bytes` | Winner settled after Round 1? | Decisive unknowns sent to Round 2 | Round 2 `donor_listings` / `target_listings` | Round 2 `comparisons` / `bytes` | Total savings vs. full survey (`10` cmp / `104B`) |
| --- | --- | --- | ---: | --- | --- | --- |
| Full survey baseline (`6` master files, `3` drives) | `10` / `104B` | Yes | `0` | — | — | baseline |
| Withhold `(A, north/night)` — `FreeMixing` (`k=2`) | `9` / `92B` | **Yes (`AC`, exact `1B`)** | `0` | — | `0` / `0B` | `-1` cmp, `-12B` (never read `A:north/night`) |
| Withhold `(A, north/night)` — `OneBasePerProject` (`Lexicographic`) | `9` / `92B` | **Yes (`AB`, exact `6B`)** | `0` | — | `0` / `0B` | `-1` cmp, `-12B` (never read `A:north/night`) |
| Withhold `(A, north/night)` — `OneBasePerProject` (`PreferDrive("C")`) | `9` / `92B` | No (`AC=[6,12]` rivals `AB=[6,6]`) | `1` (`A:north/night`) | `0` / `0` | `1` / `12B` | `0` readdir in Round 2; settles `AB` (`6B`) |
| Withhold `(A, north/night)` + `(A, south/day)` — `FreeMixing` (`k=2`) + spool | `8` / `78B` | No (`AC=[1,8]`, `AB=[6,13]`, `BC=[8,8]`) | `1` (`A:south/day` only) | `0` / `0` | `1` / `14B` | `-1` cmp, `-12B`; `A:north/night` stays unread even for supplement construction |

#### Program 2 — *Directory Linker* Contested-Only Round 2

| Fixture | Round 1 `donor_listings` / `comparisons` / `bytes` | Single-owner leaves (never opened) | Contested regular files | Round 2 pairs walked | Round 2 `donor_listings` / `target_listings` | Round 2 `comparisons` / `bytes` |
| --- | --- | ---: | ---: | ---: | --- | --- |
| **Demo** (`sdk` + `compiler` + `sysroot`, `1` shadow conflict on `include`) | `0` / `0` / `0B` | `3` | `2` (`libz.so`, `libstdc++.so`) | `2` | `0` / `0` | `2` / `72B` |
| **Contested-only test** (`50 × 4 KiB = 204,800B` unique files + `3` contested files incl. 3-way `share/license.txt`) | `0` / `0` / `0B` | `50` (`204,800B` untouched) | `3` (`4` pair checks) | `3` | `0` / `0` | `4` / `108B` |

### 3.3 20-Tree Sparse vs. Dense Row-Cursor Probe Ratio

Measuring the user-space linear-head `RowCursor` on `20` peer layers (`10` files
each under `pkg/`, plus root directory row `pkg`):

| Control | Layers | `rows_visited` | `emitted_row_members` | `row_head_probes` | Probes per emitted member |
| --- | ---: | ---: | ---: | ---: | ---: |
| **20 identical trees** | 20 | 11 | 220 | 220 | **1.00** |
| **20 disjoint trees** | 20 | 201 | 220 | 2,120 | **9.64** |

On 20 identical trees, every scan of 20 lane heads emits all 20 members (`1.00`
probes/member). On 20 disjoint trees, scanning all active lane heads on every
emitted row degrades to `9.64` probes/member (and grows as `O(K)` with active
layer count `K`). Because `ObservedGroup` already assigns monotonically
increasing integer `slot_idx` values to every lane's entries, Wave 5's
`correspondences` cursor can merge by integer slot ID (or use a small min-heap /
indexed bucket over caller-reusable scratch) and directly beat this `9.64`
probes/member baseline on sparse high-`K` workloads while keeping zero per-row
allocation.

---

## 4. Direct Handoff for Waves 3 and 5

- **For Wave 3 (Early Admission & Focused Traversal):**
  - Keep `DirectoryInput::DeclaredExact`'s zero-`readdir` guarantee (`donor_listings == 0`, `target_listings == 0`) intact while adding `DeclaredDirectory::Physical` for callers that need to route through prefixes and then reopen a physical subtree.
  - Keep routing prefixes distinct from requested endpoints so routing through `north/` or `lib/` never authorizes deleting unlisted siblings or replacing a blocking leaf.
- **For Wave 5 (Evidence-Gated API Promotion):**
  - **Promote `Walker::bind_peers`** — removes the dummy `source_root` workaround demonstrated in *Directory Linker*.
  - **Promote slot-ID-merged `correspondences` with lifetime-free caller-reusable scratch** — eliminates the ~95-line user-space `RowCursor`, eliminates per-directory scratch allocation, and targets the measured `9.64` probes/member regression on 20 disjoint trees.
  - **Do NOT promote `CoordinateFold` into core** — leave the 22-line DFS fold stack in `examples/correspondence/src/pick_two.rs` unless a future consumer proves a need that cannot be satisfied cleanly outside `Walker`.
