---
type: ArchitectureAudit
title: "Slices 2–3 Intent-vs-Implementation Audit and Forward Roadmap (Slices 4–5 & Post-Cutover)"
description: Code-grounded audit of Slices 2 and 3 (kllnosom, zzotsvuv) against RFC1 intents, concrete code gaps prioritized by slice, exact legacy retirement inventory, and locked forward specification for Slices 4, 5, Frontier re-attachment, and diffdir-tree-xattr.
resource: /design/architecture/assessment-first-audit0.gem4nh.md
status: maintained
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-12" }
sources:
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    revision: mytkusrs
    title: Canonical RFC1 whole-replacement architecture specification and locked operator decisions.
  - resource: /tree/inspect/src/observation.rs
    revision: zzotsvuv
    title: Production ObservationPolicy, DirectoryInput, ObservationCounters, EnrichableLane, and observe_group.
  - resource: /tree/inspect/src/epoch.rs
    revision: zzotsvuv
    title: Active-ancestry AdmittedRoute stack, RouteValidation, RouteValidator, and legacy InspectionEpoch.
  - resource: /tree/inspect/src/shared.rs
    revision: zzotsvuv
    title: Legacy shared inspector with eager unentered-child seeding removed.
  - resource: /tree/inspect/src/acquire.rs
    revision: zzotsvuv
    title: AcquisitionCell with isolated metadata/link slots.
  - resource: /tree/compare/src/walker.rs
    revision: zzotsvuv
    title: Unified lending pull Walker, Step::{Group, Finish, Cleanup}, and snapshot/resume hooks.
  - resource: /tree/compare/src/walk.rs
    revision: zzotsvuv
    title: Walker-backed Walk and transitional legacy PlanWalk/PolicyWalk.
  - resource: /tree/compare/src/audit.rs
    revision: zzotsvuv
    title: Walker-backed audit/audit_scoped and transitional legacy audit_with_visitor.
  - resource: /transfer/sync/src/stream/mod.rs
    revision: zzotsvuv
    title: Streaming SyncStream driver over Walker::next_step().
  - resource: /transfer/sync/src/stream/policy.rs
    revision: zzotsvuv
    title: Pure EffectPolicy, finite EffectAction vocabulary, MirrorEffectPolicy, FailPolicy, CreateMode, ReplaceMode.
  - resource: /transfer/sync/src/stream/scope.rs
    revision: zzotsvuv
    title: Streaming StreamScope, LazyAncestor, ExpandStage, Collapse preflight/remove, and direct leaf creation.
  - resource: /transfer/sync/src/stream/checkpoint.rs
    revision: zzotsvuv
    title: Opt-in forward-only quiescent continuation (QuiescentSync / PartsV6).
  - resource: /transfer/sync/src/listed/walker.rs
    revision: zzotsvuv
    title: Walker-backed reconcile_listed replacing listed/runner.rs.
  - resource: /transfer/sync/tests/streaming_sync.rs
    revision: zzotsvuv
    title: Slice 3 integration tests covering mixed walks, cleanup, Expand, Collapse, ReplaceMode, VisibleDirect, and PartsV6.
---

# Slices 2–3 Intent-vs-Implementation Audit & Forward Roadmap

This document provides:
1. **Part I:** An independent, code-grounded audit of **Slice 2 (`kllnosom`)** and **Slice 3 (`zzotsvuv`)** against every stated architectural intent in [RFC1](assessment-first-rfc1.gem4nh.md), surfacing real code bugs, wiring gaps, schedule shifts, and the exact remaining legacy inventory.
2. **Part II:** The locked forward specification for **Slice 4**, **Slice 5**, **`Frontier` re-attachment**, **`diffdir-tree-xattr`**, and future revisitable modes.

---

## Part I — Intent-vs-Implementation Audit (Slices 1–3)

### 1. Executive Intent-vs-Implementation Matrix

| # | Stated Architectural Intent | Status | Code-Grounded Evidence & Caveats |
| --- | --- | --- | --- |
| **1** | **Whole-replacement direction (8 schedulers → 1 `Walker`)** | **Partially Wired** | **2 of 8 retired & deleted** in Slice 3 (`opaque/cohort.rs`, `listed/runner.rs`). `Walk` (`walk()`/`walk_checked()`/`walk_scoped()`) and `audit()`/`audit_scoped()` now run on `Walker` (`walk.rs:42-447`, `audit.rs:52-303`). **6 transitional legacy schedulers/shims remain** for Slice 4–5 (`Frontier`, `PolicyWalk`/`PlanWalk`, `Coordinated`, `audit_with_visitor`, `SyncCursor`, `opaque.rs::LaneCall`). |
| **2** | **D1 · Sync-free `ObservationPolicy` + Lending Pull `Walker`** | **Verified** *(minor caveats)* | `tree/inspect/Cargo.toml` and `tree/compare/Cargo.toml` have **zero dependency** on `transfer/sync`. `ObservationPolicy` (`observation.rs:255-270`) has explicit `bind_root`, borrowed `names()`, post-kind `shape()` with `ComparisonRecipe` (including `file-comparison` via `recipe_acquire::assess` at `observation.rs:2007`), `SideDemands`, `default_descent`. `Walker` (`walker.rs:291-538`) implements 3-variant `Step::{Group, Finish, Cleanup}`, walker-owned `S`/`A`, uncommitted `GroupVisit` drop (`active_live_batches -> 0`, `peak_live_batches <= 1`, `peak_queued_prepared == 0`), and isolated `AcquisitionCell`s (`observation_tests.rs:110-350`). **Caveats:** `slot.rel: PathBuf` is allocated before `names()` prunes entries (`observation.rs:1511-1515`); `observe_group` does not yet wire `phase-diagnostics`. |
| **3** | **"Nothing in the way" source-only creation happy path** | **Verified** | Descending with `Sides::SOURCE_ONLY` (`source: true, target: false`) skips target `readdir` (`observation.rs:1403-1406`), target `lstat` (`L1829-L1830`), and leaf comparisons (`L1884-L1885`, `L2030-L2031`), while sharing the single donor listing + `lstat` with paired peer lanes (`walker_tests.rs:24-125`, `streaming_sync.rs:93-171`). |
| **4** | **D2 · Streaming `EffectPolicy`, `StreamScope`, Direct Writes, Coupled Ops, Finish vs. Cleanup, Soft Fail-Fast** | **Gap / Drift Found** | Core architecture is solid: pure `EffectPolicy::prepare` (`policy.rs:192-201`), all 12 `EffectAction` variants (`policy.rs:112-167`), `VisibleDirect` + `DirectReplace` defaults (`policy.rs:228-237`), zero `0700` `chmod` churn on normal owner-writable dirs (`scope.rs:1024-1050`), `CreateIfNeeded` lazy materialization (`scope.rs:173-203`), non-destructive `Expand` (`scope.rs:603-631, 849-875`), read-only `Walker`-preflight `Collapse` (`scope.rs:1263-1386`), `FailPolicy::{ContinueOtherLanes, SoftFailFast}` (`policy.rs:16-24`, `stream/mod.rs:534-536`). **Real bugs found (Section 2):** collider deletion on `O_CREAT \| O_EXCL` `AlreadyExists`, dropped secondary cleanup errors, Windows symlink removal panic, `MirrorEffectPolicy` treating `Unsupported`/`Unresolved` as `ReplaceLeaf`, double-counted `renewed_owned` in stages, and `CreateIfNeeded` under `0550` existing parent. |
| **5** | **D3 · Active-ancestry `AdmittedRoute` stack & no eager child seeding** | **Verified** *(1 resume gap)* | Eager unentered-child seeding deleted from `tree/inspect/src/shared.rs` in `kllnosom`. Parent-linked `AdmittedRoute` (`epoch.rs:89-289`) verifies 1 component on entry (`L130-L167`), keeps `peak_route_nodes` strictly `O(depth)` (`walker_tests.rs:402-447`), splits route-kind from volatile attributes via `RouteValidation::{ScopeStable, RevalidateOnChildMutation}` (`epoch.rs:20-31, 283-288`), and `StreamScope` calls `note_child_mutation()` on real filesystem mutations (`scope.rs:194, 520, 546, 609, 675, 685, 700, 724, 759, 763, 861, 894, 903, 1476`). **Gap:** `Walker::resume_from_snapshot` (`walker.rs:786-808`) re-admits each resumed frame with `admit_root` (`parent: None`) instead of chaining `admit_child`, breaking ancestor invalidation propagation after resume. |
| **6** | **Manifest / Listed Tracked Renewal on `Walker`** | **Partially Wired** | `listed/runner.rs` is deleted and `reconcile_listed` runs on `Walker::next_step()` via `DirectoryInput::Manifest` (`Exact` + `TargetCensus` for `Collapse`) preserving `SourceObservation::NotRequested` (`0` donor lookups), `ManifestCoverage`, `ListedIntent`, `ManifestExecutable`, `ListedGuard`, and all 24 `tests/listed.rs`. **Drift:** `listed/walker.rs:410` still instantiates a legacy `InspectionEpoch::new()` and bridges into legacy `kernel::DirectoryScope` staging arenas and `Action`/`DeclaredChoice` (1,802 LOC), bypassing `Walker`'s `AdmittedRoute` and `StreamScope`. |
| **7** | **Quiescent-only continuation (`PartsV6`) — forward-only, zero migration** | **Gap / Drift Found** | Opt-in `QuiescentSync` (`checkpoint.rs:342-625`) adds zero cost and zero `Arc<DirectorySelection>` to in-process `SyncStream`. `pause()` returns `BusyPinnedRegion` inside `CreateDir`/`CreateIfNeeded`/`Expand`/`RemoveDir`/`PrivateStage` (`scope.rs:402-404`, `checkpoint.rs:388-393`), `drain_and_pause()` settles through closing `Finish` (`L398-L405`), and `resume()` strictly requires `version == 6` (`L302-L308`). **Real bug found:** `StreamScope::is_pinned()` returns `false` for `Visible` frames with `relaxed_permissions.is_some()` or `desired_mode.is_some()`, silently dropping permission restoration across pause/resume. |

---

### 2. Concrete Code-Review Findings (Prioritized)

#### Priority 1 — Must-Fix Before (or at the Start of) Slice 4

1. **CRITICAL — `install_leaf_direct` deletes pre-existing colliders on `O_CREAT | O_EXCL` failure**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L1126-L1154`](/transfer/sync/src/stream/scope.rs#L1126-L1154)
   - **Defect:** `install_file_direct` opens `dst` with `.create_new(true)` (`O_CREAT | O_EXCL`), which fails with `AlreadyExists` if a collider already exists at `dst`. However, its caller `install_leaf_direct` wraps the entire call with:
     ```rust
     let res = install_file_direct(...);
     if res.is_err() {
         let _ = fs::remove_file(dst);
     }
     ```
     When `create_new(true)` fails with `AlreadyExists`, `install_leaf_direct` **deletes the pre-existing file at `dst`** even though `diff-dirs` never created it.
   - **Required fix:** Move `let _ = fs::remove_file(dst);` inside `install_file_direct` strictly *after* `create_new(true)` succeeds (and on non-Linux only after `reflink`/`reflink_or_copy` actually created `dst`).

2. **HIGH — `StreamScope::is_pinned()` misses relaxed or `desired_mode` paired directories, leaking permissions across `PartsV6` pause/resume**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L402-L404`](/transfer/sync/src/stream/scope.rs#L402-L404), [`transfer/sync/src/stream/checkpoint.rs#L496-L511`](/transfer/sync/src/stream/checkpoint.rs#L496-L511)
   - **Defect:** `StreamScope::is_pinned()` only checks `!matches!(self.kind, ScopeKind::Visible { .. })`. If an existing read-only paired directory was temporarily relaxed via `ensure_writable()` (`self.relaxed_permissions.is_some()`) during `Step::Group`, OR opened with `ScopeKind::Visible { desired_mode: Some(mode) }`, `pause()` treats it as quiescent and emits `PartsV6`. On `resume()`, `StreamScope::visible_at` reconstructs `relaxed_permissions: None, desired_mode: None`, permanently leaving the directory with loose `0700`/`0755` permissions.
   - **Required fix:** Treat `self.relaxed_permissions.is_some()` and `matches!(self.kind, ScopeKind::Visible { desired_mode: Some(_) })` as pinned in `StreamScope::is_pinned()` so `pause()` returns `BusyPinnedRegion` and `drain_and_pause()` restores/finalizes permissions before emitting `PartsV6`.

3. **HIGH — Cross-platform panic on Windows symlink removal/replace/expand/collapse in `StreamScope`**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L723`](/transfer/sync/src/stream/scope.rs#L723), [`L781`](/transfer/sync/src/stream/scope.rs#L781), [`L855`](/transfer/sync/src/stream/scope.rs#L855), [`L1474`](/transfer/sync/src/stream/scope.rs#L1474); [`transfer/sync/src/platform.rs#L50-L56`](/transfer/sync/src/platform.rs#L50-L56)
   - **Defect:** `platform::remove_leaf` on Windows unwraps `metadata.expect("platform execution inputs checked")` whenever `kind == Kind::Symlink` to distinguish `symlink_dir` vs `symlink_file`. All four `StreamScope` call sites pass `None`. Linux tests pass because Unix ignores `metadata`, but Windows symlink removal/replacement will panic.
   - **Required fix:** Carry optional target `Arc<Metadata>` on `RemoveLeaf`, `ReplaceLeaf`, `RenewOwned`, `Expand`, and `collapse_remove_on_walker` when `cfg!(windows) && old_kind == Kind::Symlink` (matching `listed/walker.rs:266-268`), or inspect `symlink_metadata` on Windows when `None`.

4. **MEDIUM-HIGH — Secondary cleanup errors silently dropped in three paths**
   - **Locations:**
     - [`transfer/sync/src/stream/mod.rs#L420-L455`](/transfer/sync/src/stream/mod.rs#L420-L455): Intra-group failure cleans up not-yet-committed sibling child scopes, collects `intra_group_cleanup_errors`, and then drops them via `let _ = intra_group_cleanup_errors;` (those child scopes were never pushed to `Walker`, so `Step::Cleanup` never sees them).
     - [`transfer/sync/src/stream/mod.rs#L486-L495`](/transfer/sync/src/stream/mod.rs#L486-L495): When `scope.finalize()` fails on `Step::Finish`, `let _ = scope.cleanup_on_failure(parent_for_cleanup);` discards any cleanup error returned for that frame (especially critical if `is_root == true`, where no subsequent `Step::Cleanup` runs).
     - [`transfer/sync/src/stream/scope.rs#L961`](/transfer/sync/src/stream/scope.rs#L961), [`L972`](/transfer/sync/src/stream/scope.rs#L972), [`L981`](/transfer/sync/src/stream/scope.rs#L981): `cleanup_on_failure` ignores permission-restoration errors with `let _ = ...` on `VisibleDirect`, `LazyConditional`, `Visible`, and `RemoveDir` scopes.
   - **Required fix:** Allow `GroupVisit::fail_lane` and `DirFinish::fail_finalization` (or a `record_secondary_error` hook on `Walker`) to attach secondary cleanup errors immediately, and propagate `cleanup_on_failure` permission errors instead of swallowing them.

5. **MEDIUM-HIGH — `MirrorEffectPolicy::prepare` silently lowers `Unsupported`/`Unresolved`/`NotAssessed` comparisons to `ReplaceLeaf`**
   - **Location:** [`transfer/sync/src/stream/policy.rs#L367-L388`](/transfer/sync/src/stream/policy.rs#L367-L388)
   - **Defect:** For two compatible leaves, `MirrorEffectPolicy::prepare` checks `if summary.comparison == Comparison::Equal { ... } else { EffectAction::ReplaceLeaf { .. } }`. Any `Comparison::Unsupported`, `Comparison::Unresolved`, or `Comparison::NotAssessed` (for example from a `file-comparison` recipe when `file-comparison` is disabled or encounters an unresolvable/changing file) is silently treated as `Different` and overwritten instead of failing closed.
   - **Required fix:** Match `summary.comparison` explicitly: `Comparison::Equal` → `Keep` / `RenewOwned`, `Comparison::Different` → `ReplaceLeaf`, and `Unsupported | Unresolved | NotAssessed` → return `Err(EffectError::new("prepare", rel, ...))`.

---

#### Priority 2 — Fix During Slice 4

6. **Slice 3 `PrivateStage` finalize placeholder uses forbidden `exists()` + `fs::rename`**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L518-L542`](/transfer/sync/src/stream/scope.rs#L518-L542), [`L876-L898`](/transfer/sync/src/stream/scope.rs#L876-L898)
   - **Status:** Expected Slice 3 hook, not yet production Slice 4 publication. Currently only creates `PrivateStageLayout::Sibling` (no Tier 1/2 parent-mode eligibility checks, no `PublicationPolicy::{VisibleDirect, PreferPrivate, RequirePrivate}`) and uses `if stage.final_path.exists() { ... } fs::rename(...)` (which RFC1 D4 explicitly forbids in favor of verified `atomic_noreplace_rename`). Replace completely in Slice 4.

7. **`AtomicStagedReplace` sibling slot reservation is non-atomic check-then-create**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L784-L800`](/transfer/sync/src/stream/scope.rs#L784-L800), [`L1102-L1113`](/transfer/sync/src/stream/scope.rs#L1102-L1113)
   - **Defect:** `reserve_sibling_slot` probes `symlink_metadata(&candidate).is_err()` without retrying on `EEXIST` during actual file/symlink creation (racing under Slice 4 parallel sibling writes or external collisions), and does not handle Windows replacing an existing destination with `fs::rename`. Replace with an `EEXIST`-retrying creation loop (and verify collision-safe naming against observed directory entries).

8. **`record_mutation` double-counts `renewed_owned` inside `ExpandStage` / `PrivateStage`**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L458-L478`](/transfer/sync/src/stream/scope.rs#L458-L478), [`L873-L874`](/transfer/sync/src/stream/scope.rs#L873-L874), [`L896-L897`](/transfer/sync/src/stream/scope.rs#L896-L897)
   - **Defect:** Line 459 unconditionally adds `self.accounting.renewed_owned += renewed;` *and* lines 464/469 also add `stage.staged.renewed_owned += renewed;`. When `finalize` merges `stage.staged` into `self.accounting`, `renewed_owned` is counted twice (and is not zeroed on `cleanup_on_failure`). Move line 459 inside the `_ =>` arm.

9. **`CreateIfNeeded` under a read-only (`0550`) existing `Visible` parent fails with `EACCES`**
   - **Location:** [`transfer/sync/src/stream/scope.rs#L173-L203`](/transfer/sync/src/stream/scope.rs#L173-L203), [`L573-L600`](/transfer/sync/src/stream/scope.rs#L573-L600)
   - **Defect:** `open_conditional_child` rightly avoids calling `ensure_writable()` on the parent until materialization is needed, but `LazyAncestor::ensure_materialized` later runs `create_dir_direct` without relaxing a read-only existing `Visible` ancestor directory. Carry an optional lazy parent-relaxation hook (or relax the topmost existing parent before creating the first lazy ancestor and restore on parent `Finish`/`Cleanup`).

10. **`Walker::resume_from_snapshot` breaks parent-linked `AdmittedRoute` chains & `PartsV6::validate()` is minimal**
    - **Locations:** [`tree/compare/src/walker.rs#L786-L808`](/tree/compare/src/walker.rs#L786-L808), [`transfer/sync/src/stream/checkpoint.rs#L302-L327`](/transfer/sync/src/stream/checkpoint.rs#L302-L327)
    - **Defect:** `resume_from_snapshot` calls `route_validator.admit_root(...)` for every frame in `frames`, leaving `parent: None` on every resumed child frame. Under `RouteValidation::RevalidateOnChildMutation`, invalidating a resumed parent route will not propagate to already-open child frames. Chain `admit_child` across nested frames on resume instead. In addition, `PartsV6::validate()` should verify frame path nesting, writer `Sides::BOTH` invariants, and an optional caller policy/comparator identity check.

11. **Hot-path allocation, syscall, and diagnostics rough edges**
    - **Pre-prune `PathBuf` allocation (`tree/inspect/src/observation.rs#L1511-L1515`):** `observe_group_using` allocates `entry_rel: PathBuf` for every name in `union_map` *before* `policy.names()` prunes VCS/tracked siblings (`L1616-L1654`). Deferring `rel` construction until after `names()` admits an entry (or computing it lazily) will cut thousands of transient allocations on wide monorepo directories.
    - **Extra `lstat` after `mkdir` (`transfer/sync/src/stream/scope.rs#L1037-L1041`):** `create_dir_direct` avoids unnecessary `chmod` calls on normal dirs (`0755` under `umask 0022`), but issues a `symlink_metadata` check after every `mkdir` to detect umask masking. Evaluate caching/querying process umask or accepting a single cheap check once live Btrfs numbers are measured.
    - **Double root `lstat` in `walk_with_options_scoped` (`tree/compare/src/walk.rs#L51-L52` + `walker.rs#L582, L598`):** `bind_walk_root` and `Walker::bind_roots_with_config` both `symlink_metadata` both roots.
    - **`phase-diagnostics` wiring (`tree/inspect/src/observation.rs#L1255`):** `observe_group` constructs `Physical::new(&res_ref)` without propagating `PhaseContext`; wire optional `PhaseContext` into `WalkerConfig` before running instrumented Slice 4/5 comparisons.
    - **Minor inconsistency in `EnrichableLane` (`tree/inspect/src/observation.rs#L1095-L1103` vs `L1138-L1148`):** `enrich_donor_link_using` returns `Err(InvalidInput)` on `DonorSlot::NotRequested`, while `enrich_donor_attributes_using` silently returns `Ok(None)`. Also `collapse_remove_on_walker` (`scope.rs:1440-1448`) does not restore relaxed directory permissions if a nested unlink fails mid-removal.

---

#### Priority 3 — Clean Up in Slice 5 (Legacy Retirement)

12. **`listed/walker.rs` bridges through legacy `InspectionEpoch`, `kernel::DirectoryScope`, and `Action`/`DeclaredChoice`**
    - **Location:** [`transfer/sync/src/listed/walker.rs#L410`](/transfer/sync/src/listed/walker.rs#L410), [`L447-L1655`](/transfer/sync/src/listed/walker.rs#L447-L1655)
    - **Finding:** While `listed/runner.rs` (756 LOC) is deleted and `reconcile_listed` genuinely runs on `Walker::next_step()` via `DirectoryInput::Manifest`, `listed/walker.rs` (1,802 LOC) still creates a flat `InspectionEpoch::new()` (`L410`), ignores `Walker`'s active-ancestry `AdmittedRoute`, executes through legacy `kernel::DirectoryScope` per-directory staging arenas (`stage_slot`/`publish_leaf`), and depends on `tree/inspect::{Action, Container, DeclaredChoice, DeclaredEntryCandidate, DeclaredRouteCandidate}`.
    - **Additional listed edge cases:**
      - `listed_collapse_preflight_on_walker` (`L1471-L1476`) converts `Step::Cleanup` refusals from `ListedCensusPolicy::shape` into `Failure::io(..., PermissionDenied, ...)` instead of `Failure::checked` / `Error::Refused`.
      - `listed/walker.rs` shares donor lookups *within* one multi-target `reconcile_listed` call via `Walker` (`ObservedGroup`), and records counts to `source.record_declared_metrics(...)` (`L899-L904`), but does not read/write `SourceSession`'s cross-call cache across *separate* `reconcile_listed` calls (moot once Slice 5 batches JW multi-receiver `reconcile_listed` into one call).
    - **Slice 5 action:** Port `listed/walker.rs` directly onto `AdmittedRoute` + `StreamScope` primitives so deleting `InspectionEpoch`, `Action`, `DeclaredSelection`, and `kernel::DirectoryScope` staging arenas in Slice 5 leaves zero broken dependencies.

13. **Intentional Schedule Shifts vs. RFC1 Section 5.2 Stop Gates (Tracked Honestly)**
    - Re-attaching read-only `Frontier` prefetch was listed in RFC1's Slice 2 row; it remains on legacy `PolicyWalk`/`ParallelWalk` and is explicitly scheduled for **Slice 4** (so `Walk` with `Execution::Parallel` currently parallelizes within-group stat/comparison only, not cross-directory prefetch).
    - Deleting `RootGated`, `LegacyFull`, `opaque.rs::LaneCall`, and `SyncCursor` was deferred to **Slice 5** so existing tests, `examples/reconcile`, `perf/*`, and `~/src/jj-waltz` continue building until the whole-cutover slice lands.
    - Live clean-reseed route-read/CPU controls and fresh-process `PartsV6` transport tests are deferred to Slices 4–5 (Slice 3 verifies in-process JSON round-trip of `PartsV6` in `streaming_sync.rs:788-941`).

14. **Shadowed Type Names in `tree/inspect` Until Slice 5**
    - `Available<T>`, `SourceObservation<T>`, and `Assessment` exist in both legacy root exports (`tree/inspect::{acquire, selection, policy}`) and new `tree/inspect::observation::*`. Slice 5 removes the legacy variants and promotes `observation::*` cleanly.

15. **Transitional `SyncCursor::apply_many` Behavior After Deleting `opaque/cohort.rs`**
    - Deleting `transfer/sync/src/opaque/cohort.rs` (496 LOC) in Slice 3 switched legacy `SyncCursor::apply_many` (`transfer/sync/src/coordinated/mod.rs#L806-L810`) to loop per lane via `apply_ready_accounted`, relaxing 3 assertions in [`transfer/sync/tests/grouped.rs`](/transfer/sync/tests/grouped.rs) from `==` to `>=`. Multi-lane donor sharing now lives on `SyncStream` / `Walker` (`streaming_sync.rs`), and `SyncCursor` itself is deleted in Slice 5.

---

### 3. Exact 8-Scheduler Retirement & Remaining Legacy Inventory

#### The 8 Legacy Recursion / Scheduling Owners

| # | Legacy Owner | Location | Post-Slice-3 Standing | Target Slice |
| --- | --- | --- | --- | --- |
| 1 | `Walk` / `PlanWalk` / `PolicyWalk` | `tree/compare/src/walk.rs` | **`Walk` migrated onto `Walker`** (`L42-L447`); `PlanWalk` (`L492-L521`) & `PolicyWalk` (`L549-L722`) still standing | Delete `PlanWalk`/`PolicyWalk` in **Slice 5** |
| 2 | `Frontier` (+ `ParallelWalk`) | `tree/compare/src/frontier.rs`, `parallel.rs` | **Still standing** on legacy `PolicyWalk`/`ParallelWalk` | Re-attach onto read-only/sealed `Walker` in **Slice 4**; delete old wrappers in **Slice 5** |
| 3 | `Coordinated<C>` | `tree/compare/src/coordinated/mod.rs` | **Still standing** (deprecated shim; `Parts` v3) | Delete in **Slice 5** |
| 4 | `audit_with_visitor` | `tree/compare/src/audit.rs` | **`audit()`/`audit_scoped()` migrated onto `Walker`** (`L52-L303`); `audit_with_visitor` (`L311-L374`) still standing | Delete `audit_with_visitor` in **Slice 5** |
| 5 | `SyncCursor<C>` | `transfer/sync/src/coordinated/mod.rs` | **Still standing** (deprecated shim; `SyncParts` v5); replaced by `SyncStream` + `QuiescentSync` (`PartsV6`) | Delete in **Slice 5** |
| 6 | `LaneCall` | `transfer/sync/src/opaque.rs` | **Still standing** (deprecated shim for `Applier`/`SyncCursor`) | Delete in **Slice 5** |
| 7 | `opaque::cohort::apply_cohort` | `transfer/sync/src/opaque/cohort.rs` | **DELETED in Slice 3 (`zzotsvuv`)** (-496 LOC) | Done |
| 8 | `listed::runner::run` / `group` | `transfer/sync/src/listed/runner.rs` | **DELETED in Slice 3 (`zzotsvuv`)** (-756 LOC); replaced by `listed/walker.rs` on `Walker` | Remove legacy `InspectionEpoch`/`Action` bridge in **Slice 5** |

#### Remaining Legacy Files & Consumer Sites for Slice 5 Deletion / Migration

- **`tree/inspect`:** `policy.rs` (`Policy`, `FullVisitor`, `ObservationProfile::LegacyFull`, `Mirror`), `visitor.rs` (`Visitor`, `Action`, `Container`), `shared.rs` (`DirectoryAdmission::RootGated`, `inspect_group`), `declared.rs` (`DeclaredSelection`, `inspect_declared_group`), `prepared.rs`, `selection.rs` (legacy `DirectorySelection` / `InstallAuthority` / `RemovalAuthority` used only by `SyncCursor` / `listed/selection.rs`), `epoch.rs::InspectionEpoch` (`L357-L578`), `roots.rs`.
- **`tree/compare`:** `walk.rs` (`PlanWalk`, `PolicyWalk`), `pair.rs`, `audit.rs::audit_with_visitor`, `coordinated/` (`Coordinated`, `Parts` v3), `parallel.rs` (`ParallelWalk`/`ParallelPlanWalk`/`ParallelPolicyWalk` legacy wrappers).
- **`transfer/sync`:** `lib.rs::Applier` + `RunScope`, `apply.rs`, `opaque.rs`, `coordinated/` (`SyncCursor`, `SyncParts` v5), `visitor.rs` (`Steering`/`Update`/`Prune`/`Seed`), `authority.rs`, `listed/selection.rs` legacy `DeclaredSelection` impl, `kernel.rs` legacy `InspectionEpoch`/`DirectoryScope` arena methods.
- **Workspace consumers to migrate in Slice 5:**
  - `app/cli/src/main.rs` (already calls `diff_dirs_tree_api::walk()`, which runs on `Walker`! Verify zero legacy transitive paths).
  - `examples/reconcile/` (currently on `Coordinated` / `SyncCursor` / `Parts` v4–v5 → migrate to `SyncStream` + `QuiescentSync` `PartsV6` fresh-process transport).
  - `examples/assessment-first/` & `examples/assessment-lowering/` (evaluate retire vs. migrate).
  - `perf/comparison/src/inspect.rs` (currently imports `Coordinated`, `Bindings`, `DeclaredName` → migrate to `Walker` + `ObservationPolicy`).
  - `perf/operation/src/main.rs` (currently calls `Applier` / `mirror` / `mirror_in_pool` → migrate to `SyncStream` + Slice 4 parallel/private modes).
  - `~/src/jj-waltz` (`transfer/workspace/src/{streaming.rs, transfer.rs, lib.rs}`, `workspace/lifecycle/src/ignored.rs`, `refill/engine/src/engine/*`).

---

## Part II — Locked Forward Intents (Slices 4, 5 & Post-Cutover Roadmap)

### 4. Slice 4 — Decoupled Direct Writes, Two-Tier Private Publication, Parallel Absent Subtrees & `Frontier` Re-Attachment

Before starting new Slice 4 features, land the **Priority 1 fixes** from Section 2 (collider preservation on `EEXIST`, `is_pinned()` for relaxed/`desired_mode` dirs, Windows symlink metadata, preserved secondary cleanup errors, explicit `MirrorEffectPolicy` comparison matching).

#### 4.1 `PublicationPolicy` & Two-Tier Private Publication in `StreamScope`

Wire **`PublicationPolicy`** directly into `StreamScope` / `EffectAction::CreateDir`:

```rust
pub enum PublicationPolicy {
    /// Default fast visible construction (`O_CREAT | O_EXCL` leaves, direct target-mode
    /// normal dirs, zero unnecessary `0700` chmod churn). Works on every parent/root mode & OS.
    VisibleDirect,
    /// Prefer atomic root isolation (Tier 1 or Tier 2) when eligible; otherwise fall back
    /// pre-start to fast `VisibleDirect` (NEVER slow per-file staging, NEVER `chmod` parent,
    /// NEVER retry visibly after a failed publication attempt). Default for `jw add`.
    PreferPrivate,
    /// Require atomic Tier 1 or Tier 2 private publication; refuse pre-start if ineligible.
    RequirePrivate,
}
```

- **Tier 1 (`0700` sibling):** Eligible when immediate parent has `uid == euid && (mode & 0o7777) == 0o700`. Creates exclusive sibling `parent/.diff-dirs-stage-<id>` (`0700`), populates directly (`O_CREAT | O_EXCL`), finalizes modes postorder (**including `0550` payload root**), and publishes once via verified `atomic_noreplace_rename`.
- **Tier 2 (`0700` wrapper):** Eligible when immediate parent has `uid == euid && (mode & 0o022) == 0` (e.g., `0755`/`0750` under `umask 0022`) **AND** payload root is owner-writable (`donor_root_mode & 0o200 != 0`). Creates exclusive `0700` wrapper `parent/.diff-dirs-stage-<id>/root`. Interior `0550` subdirectories finalize cleanly inside the wrapper (not reparented). Finalized owner-writable root moves out via verified `atomic_noreplace_rename`, then empty wrapper is removed.
- **Ineligible cases:** Tier 2 parent + read-only (`0550`) payload root; group/world-writable parent (`0775`, `0777`, `/tmp`); foreign UID; or platform lacking a verified no-replace rename primitive. `RequirePrivate` refuses before effects; `PreferPrivate` selects fast **`VisibleDirect`** pre-start.
- **EXPLICITLY REJECTED:** `PublishThenRestrictRoot` (publishing a final name with loose permissions and calling `chmod` afterward) remains permanently forbidden.
- **Verified `atomic_noreplace_rename`:**
  - Linux: `renameat2(..., RENAME_NOREPLACE)`.
  - macOS: `renameatx_np(..., RENAME_EXCL)`.
  - Other platforms: explicit `Unsupported` error (NEVER emulate with `exists()` + `rename()`).
  - Late destination collision (`EEXIST`): preserve existing collider completely; clean up only our own stage (reporting `0` visible payload credit for that unpublished stage).
- **Stage name hygiene:** Reserve stage names against observed parent entries AND create exclusively (`mkdir` / `EEXIST` retry). Fix `AtomicStagedReplace` sibling slot reservation with the same `EEXIST`-retrying creation discipline.

#### 4.2 Multi-Root Crediting & Parallel Absent / Private Subtrees

- **Multi-root crediting:** Each absent selected root (`node_modules`, `.turbo`, `packages/*/node_modules`) owns its own `StreamScope` (`VisibleDirect` or `PrivateStage`) and credits visible progress upon its own publication (`Step::Finish`). A failure in root #2 leaves root #1's already-published visible credit intact and reports `0` credit for unpublished root #2.
- **Parallel leaf & subdirectory creation inside absent/private subtrees:**
  - Accept a caller-supplied thread pool (e.g., `&rayon::ThreadPool` behind `parallel` feature) for disjoint sibling leaf installations (`O_CREAT | O_EXCL` + `FICLONE`/copy, zero arena contention) and disjoint absent subdirectories.
  - **Soft drain on failure only:** Do NOT add heavy cross-thread cancellation signalling; stop admitting newly queued sibling items after a failure, join already-started child work before parent `Finish` or `Cleanup`, and collect deterministic primary + secondary cleanup errors.
  - Maintain strict `CopyPolicy` orthogonality (`ReflinkRequired`, `ReflinkOrCopy`, `Copy`).

#### 4.3 Re-Attaching `Frontier` Directly onto `Walker`

- Before deleting `PolicyWalk` in Slice 5, re-attach [`Frontier`](/tree/compare/src/frontier.rs)'s bounded **`J`/`K` admission budgets**, **`+1` demand-reserve slot**, and **divergence-seal** prefetch directly behind read-only / sealed-target `Walker::next_step()`.
- **Target-mutation seal rule:** Whenever a consumer mutates a target tree (`SyncStream` writer lane), target-side speculative prefetch MUST remain sealed against pending paths; read-only walkers (`Walk`, `PLANNED`, pure `ObservationPolicy` consumers) get full bounded multi-directory lookahead with deterministic native-name DFS `Step::Group` / `Step::Finish` delivery.

#### 4.4 Slice 4 Stop Gate

- All Priority 1 & Priority 2 audit items resolved with regression tests.
- Full publication matrix tested on real filesystems: `VisibleDirect`, Tier 1 (`umask 0077`), Tier 2 (`umask 0022`, nested `0755` parent), `0550` interior under `0755` root, `0550` root falling back to `VisibleDirect` under `PreferPrivate` and refused under `RequirePrivate`, `0775` fallback/refusal, late `EEXIST` collision preserving collider, multi-root failure after root #1 publishes, parallel direct `FICLONE`, `DirectReplace` vs `AtomicStagedReplace`, and secondary cleanup error preservation.
- Read-only `Walker` + `Frontier` passes J/K bounds, divergence-seal, completion-permutation, and `prune_top_children` tests.

---

### 5. Slice 5 — Full Ambitious `~/src/jj-waltz` Cutover & Complete Legacy Retirement

#### 5.1 Ambitious `~/src/jj-waltz` Cutover

- **Unified neutral observation + mode-specific effects:**
  - Replace JW's two legacy stacks (`transfer/workspace/src/streaming.rs` `SourceQualified` monolithic `Policy` + `transfer/workspace/src/transfer.rs` `LegacyFull` `Auxiliary` visitor) with **one `JwOrdinaryObservation`** (borrowed `&OsStr` pre-stat pruning of `.jj`/`.git`/non-matching search siblings/links; zero `PathBuf` clones on pruned subtrees; **delete per-dir SHA-256 `serde_json` `seal()`** completely; zero `SyncCursor`/`SyncParts v5` allocation).
  - Pair with mode-specific **`JwOrdinaryEffect`**:
    - `jw add`: `AddCreateOnly { publication: PublicationPolicy::PreferPrivate, copy: CopyPolicy::ReflinkRequired }` (fast `VisibleDirect` fallback when ineligible; occupied create-only roots fail cleanly).
    - `jw reseed`: `ReseedMirror { ensure_sharing, copy: CopyPolicy::ReflinkRequired }` (`CreateIfNeeded` lazy search ancestors; `Comparison::Equal` + non-shared lowered to explicit `RenewOwned` without falsifying `Comparison::Equal`; soft fail-fast or independent-lane completion per JW command policy).
    - `jw reseed --planned`: drives `JwOrdinaryObservation` directly on read-only `Walker` (`FrameState = ()`) to emit **real filesystem dry-run counts and drift diagnostics** with zero sync dependency.
- **Full multi-receiver donor sharing across BOTH ignored and tracked work:**
  - **Multi-workspace `jw add w1 w2`:** Reorder sparse workspace creation so all target roots exist before starting the shared multi-lane `SyncStream` cohort (1 donor listing + `lstat` shared across all receivers).
  - **Batched JJ native transitions for tracked `reconcile_listed`:** Batch JJ native setup/transitions around a single multi-receiver `reconcile_listed` call rather than interleaving JJ subprocesses per receiver, sharing donor lookups across N2 receivers.

#### 5.2 Workspace Migrations & Complete Legacy Deletion

- **Migrate workspace consumers:**
  - Migrate `examples/reconcile/` onto `SyncStream` + `QuiescentSync` (`PartsV6`) with fresh-process pause/drain/resume tests.
  - Migrate `perf/comparison/src/inspect.rs` onto `Walker` + `ObservationPolicy` and `perf/operation/src/main.rs` onto `SyncStream` (with `phase-diagnostics` threaded through `WalkerConfig`).
  - Decouple `transfer/sync/src/listed/walker.rs` from legacy `InspectionEpoch`, `kernel::DirectoryScope`, and `Action`/`DeclaredChoice`.
- **Delete ALL remaining legacy code (zero migration shims, zero selectable old engine):**
  - Delete `Policy`, `FullVisitor`, `ObservationProfile::LegacyFull`, `DirectoryAdmission::RootGated`, `InspectionEpoch` hot path, `PolicyWalk`/`PlanWalk`, `Coordinated`/`Parts` v3, `audit_with_visitor`, `SyncCursor`/`SyncParts` v5, `Applier`, `opaque.rs` recursion, and shadowed legacy `Available`/`SourceObservation`/`Assessment` types.

#### 5.3 Four Integrated Acceptance Witnesses (Slice 5 Stop Gate)

Execute and record all **4 Integrated Acceptance Witnesses** from [RFC1 Section 5.3](assessment-first-rfc1.gem4nh.md#53-the-four-integrated-acceptance-witnesses-whole-cutover-verdict) on disposable Btrfs fixtures against checked-in baseline controls with observer-off timings:
1. **One mixed walk:** Early-pruned entries incur zero child stats; A-missing and B-paired share 1 donor listing/dir; B owns its postorder result; A's late failure runs mandatory postorder `Cleanup` (including pre-opened pending siblings) and never manufactures a `Finish`; `peak_live_batches <= 1`, `peak_queued_prepared == 0`.
2. **One resource model:** Fresh `jw add`, clean and mixed 1-/2-receiver `jw reseed`, and tracked `reconcile_listed` through real command entry points. Report route reads, listings, peak retained bytes/handles, wall/user/system CPU, and actual filesystem ops separately against checked-in controls with observer-off timings (never sum speedups from separate experiments).
3. **One publication contract:** Tier 1 & Tier 2 placements, multiple selected roots, strict CoW (`ReflinkRequired`), late `EEXIST` collisions, `0550` interior subtree, Tier 2 refusal/fallback for `0550` payload root (`PreferPrivate` → `VisibleDirect`), injected failure after root #1 publishes, parallel cleanup, and JW link-setup failure after publication — verifying final names, modes, visible progress, and post-rollback workspace state separately.
4. **Actual retirement:** Trace read-only CLI, consumer-defined assessor, mirror, coordinated JW commands, `reconcile_listed`, and `PartsV6` checkpoint restore to their recursion owner. Every path lands on the single `Walker`; zero legacy schedulers, zero `LegacyFull`, zero `RootGated`, and zero selectable old-engine fallbacks remain.

---

### 6. Post-Cutover Roadmap

#### 6.1 Extended Attributes (`diffdir-tree-xattr`, P2 Feature)

Tracked on the Beads board as **`diffdir-tree-xattr`** (priority 2, parent `diffdir-tree`). Extended attribute support layers cleanly onto the unified RFC1 engine with **zero overhead on the default happy path**:

1. **Demand-shaped observation (`tree/observe` & `tree/inspect`):**
   - Extend `Demand` / `SideDemands` with opt-in `xattrs: XattrDemand` (default `None` — **zero `llistxattr`/`lgetxattr` syscalls when undemanded**).
   - Add an isolated `xattrs` slot to `AcquisitionCell` (`CellState`), obeying the exact same cross-lane isolation invariants as `metadata` and `literal_link`: a failed or enriched xattr read for Lane A never poisons or leaks into Lane B's masked view.
   - Strict no-follow semantics (`llistxattr` / `lgetxattr` on Linux; equivalent no-follow APIs on macOS/BSD).
   - Explicit namespace filtering (e.g., `user.*` default opt-in vs. explicit `system.*`/`security.*`/`trusted.*` inclusion or prefix filters) so callers avoid privileged/filesystem-internal attributes unless requested.
   - Explicit `ENOTSUP` / `EOPNOTSUPP` handling on filesystems without xattr support (distinguishing unsupported filesystem from absent xattrs and from I/O errors).
2. **Optional comparison & diffing (`ObservationPolicy` / `ComparisonRecipe`):**
   - Opt-in xattr comparison stage on `ComparisonRecipe` (never enabled by default `StatKey`) reporting xattr differences cleanly alongside `Comparison::{Equal, Different, Unsupported}`.
3. **Optional sync copy, preservation & in-place conformance (`transfer/sync`):**
   - Optional xattr copying/preservation on `CreateLeaf`, `ReplaceLeaf`, `RenewOwned`, and `CreateDir` (respecting namespace policy and explicit unsupported-filesystem error vs. skip policy).
   - Extend `EffectAction::ConformMetadata` for in-place xattr synchronization on retained files/directories without rewriting bytes.
4. **Verification:**
   - Tests on xattr-capable Linux tempdirs covering regular files, directories, symlinks (no-follow), missing/differing xattrs, namespace filtering, cross-lane isolation, and `ENOTSUP` behavior.

#### 6.2 Future Tunable / Revisitable Modes

- **Btrfs extent/checksum sharing repair:** Pair `ComparisonRecipe` layout/extent checks (`file-comparison`) with `EffectAction::RenewOwned` so `Comparison::Equal` + `ExtentSharing::NotShared` repairs unshared CoW extents without falsifying `Comparison::Equal`.
- **Parallel absent-subtree fan-out tuning:** Tune concurrency thresholds and queue bounds inside large absent `CreateDir` / `PrivateStage` subtrees strictly from measured Btrfs/NVMe controls rather than fixed guesses.
- **Bounded prepared-batch lookahead (`window > 0`):** Currently `peak_live_batches <= 1` and `peak_queued_prepared == 0` is the clean baseline. Only revisit bounded lookahead if future measurements on asymmetric or slow-receiver topologies prove that receiver lag stalls shared donor acquisition enough to justify bounded buffering.
