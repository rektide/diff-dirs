---
type: Handoff
title: "Slice 5B Handoff: Cutting jj-waltz over to diff-dirs 0.13.0"
description: Verified diff-dirs 0.13.0 provider contract, current-to-target JW migration map, Astra's 4-step native batching sequence, and ready-to-paste kickoff prompt for Slice 5B in ~/src/jj-waltz.
resource: /design/architecture/assessment-first-handoff1-jw.gem4nh.md
status: ready
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-14" }
sources:
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    revision: 58b853b7
    title: Canonical RFC1 specification, four integrated acceptance witnesses, and locked operator decisions.
  - resource: /design/architecture/assessment-first-annealing0.gpt63a.md
    revision: 8e3f705e
    title: Pre-Slice-4 review, real JW selector invariants, and 4-step native transition batching sequence.
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: 3687a7b3
    title: Measured Entry 0–8 baselines and stream-guard SOP across Bucket A, Slice 4, and Slice 5A.
  - resource: /doc/architecture/README.md
    revision: 3687a7b3
    title: Maintained diff-dirs 0.13.0 architecture after retiring all 8 legacy schedulers.
  - resource: /tree/api/src/lib.rs
    revision: 3687a7b3
    title: Exact diff-dirs-tree-api 0.13.0 public exports.
  - resource: /transfer/sync/src/lib.rs
    revision: 3687a7b3
    title: Exact diff-dirs-transfer-sync 0.13.0 public exports.
---

# Slice 5B Handoff: Cutting `jj-waltz` over to `diff-dirs` `0.13.0`

**Provider state (`~/src/diff-dirs` at `lmwptmnq` / `3687a7b3`, version `0.13.0`):**
Slices 1–4, Bucket A hardening, opt-in escape hatches, and **Slice 5A** (complete `diff-dirs` whole-engine cutover and legacy retirement, `-24,809` net lines, `0` remaining legacy schedulers) are complete, verified offline, and committed locally in `~/src/diff-dirs` (unpushed).

**Remaining work (Slice 5B, in `~/src/jj-waltz`):**
Migrate `~/src/jj-waltz` onto `diff-dirs` `0.13.0`, execute the ambitious multi-workspace `jw add` + batched native `reconcile_listed` refactor, verify real `PLANNED` / observed drift / would-apply previews, and run all **four integrated acceptance witnesses** against revision-pinned external controls on disposable Btrfs fixtures.

---

## 1. Reading Guide

1. [RFC1 (`assessment-first-rfc1.gem4nh.md`)](assessment-first-rfc1.gem4nh.md) — Section 3 (Current vs. Future JW), Section 5.3 (Four Integrated Witnesses), Section 5.4 (Locked Operator Decisions).
2. [Astra Assessment (`assessment-first-annealing0.gpt63a.md`)](assessment-first-annealing0.gpt63a.md#jw-is-the-best-design-test--bring-it-forward) — Three real JW invariants vs. simplified fixtures, preview semantics, and the 4-step JJ native batching sequence.
3. [Cutover Performance Log (`cutover-log0.gem4nh.md`)](../performance/cutover-log0.gem4nh.md) — Entry 0–8 provider numbers and measurement discipline (observer-off release timings, separate allocator/syscall runs, never summing gains from separate experiments).
4. [Maintained Architecture (`/doc/architecture/README.md`)](/doc/architecture/README.md) — Current `diff-dirs` `0.13.0` module layout.
5. Reference test in `diff-dirs`: [`thin_real_jw_selector_refuses_vcs_inside_selected_preserves_unqualified_search_and_shares_mount_guard`](/transfer/sync/tests/streaming_sync.rs) — working `0.13.0` example of JW's `Search → SelectedMirror` observation + slot-bound effect split.

---

## 2. Exact `diff-dirs` `0.13.0` Provider Surface (Verified at `3687a7b3`)

Update exact path dependency pins in `~/src/jj-waltz` from `=0.12.0` → **`=0.13.0`**.

- **`diff-dirs-tree-api` (`0.13.0`):**
  - Core observation & pull traversal: `ObservationPolicy`, `RootBinding`, `RootAdmission`, `NameAdmission`, `SidePresence`, `EarlyHints`, `EarlySidePresence`, `ShapeInput`, `ShapeDecision`, `ChildDescent`, `Sides`, `DirectoryInput`, `DeclaredEntry`, `DeclaredDirectory`, `ObservedLane`, `EnrichableLane`, `EntrySummary`, `EntryView`, `SideView`, `Available`, `SourceObservation`, `Assessment` (top-level, zero shadowed names), `AdmittedRoute`, `RouteValidation`, `RouteValidator`, `Comparison`, `ComparisonRecipe`, `StatChecks`, `StatComparator`, `Kind`, `Shape`, `SourceSession`, `ObservationResources`.
  - Unified walker: `Walker`, `WalkerConfig` (with `with_prefetch` / `with_prefetch_in_pool` / `with_target_prefetch_sealed` under `parallel`, `phases` under `phase-diagnostics`), `LaneSpec`, `Step::{Group, Finish, Cleanup}`, `GroupVisit`, `DirFinish`, `CleanupFrame`, `CommitPlan`, `LaneCommit`, `ChildChoice`, `Coverage`, `LaneOutcome`, `LaneError`, `WalkerMetrics`, `ParallelLimits`.
  - Removed: `Policy`, `Visitor`, `Action`, `Container`, `InspectionEpoch`, `DeclaredSelection`, `DirectoryAdmission`, `ObservationProfile`, `Coordinated`, `Parts`, `PolicyWalk`, `PlanWalk`, `audit_with_visitor`, `ParallelWalk*`.
- **`diff-dirs-transfer-sync` (`0.13.0`):**
  - Streaming sync: `SyncStream`, `SyncStreamConfig` (`walker`, `fail_policy`, `retain_finished_paths`, `allow_overlapping_roots`, `follow_root_symlinks`, plus `ParallelLeafWorkers::{Sequential, Pool, Bounded}` under `parallel`), `StreamLaneSpec` (`writer`, `create_only`, `clear`, `read_only`), `WriteOperation::{Mirror, CreateOnly, Clear}`, `LaneMode::{ReadOnly, Writer(ScopeOptions)}`, `ScopeOptions` (`copy_policy`, `publication`, `replace_mode`, `faults`), `PublicationPolicy::{VisibleDirect, PreferPrivate, RequirePrivate}`, `ReplaceMode::{DirectReplace, AtomicStagedReplace}`, `CreateMode::{VisibleDirect, PrivateStaged, RequirePrivate}`, `FailPolicy::{ContinueOtherLanes, SoftFailFast}`, `EffectPolicy`, `SelectionBuilder`, `MirrorEffectPolicy`, `StreamSyncReport`, `StreamLaneReport`, `ScopeAccounting`, `EffectError`, `EffectErrorKind`, `SyncStream::abort_and_drain`, `SyncStream::prune_pending_children`.
  - Listed manifest renewal (now `Walker`-backed and decoupled from `InspectionEpoch`/`Action`): `reconcile_listed`, `seed_leaves`, `PreparedLeafList`, `OwnedLeafSet`, `DesiredLeaf`, `ListedTarget`, `ListedGuard`, `NoListedGuard`, `ListedCandidate`, `ListedEntryCandidate`, `ListedRouteCandidate`, `ListedObserved`, `ListedSideFacts`, `ListedFacts`, `ListedIntent::{RefreshOwned, RenewOwned, CreateAbsent}`, `RetainedAttributes::ManifestExecutable`, `ManifestCoverage`, `ListedReport`, `ListedOutcome`, `ListedError`, `EffectBinding`, `Postcheck` (`InstallPostcheck`), `TargetId`.
  - Convenience facades: `mirror`, `mirror_checked`, `mirror_in_pool`, `mirror_checked_in_pool`, `update`, `clear`, `clear_with_policy`, `CopyPolicy`, `Progress`, `Report`, `Failure`.
  - Removed: `Applier`, `RunScope`, `SyncCursor`, `SyncParts`, `opaque::*`, `FullPolicy`, `AuditReport`, `AuditFailure`.

---

## 3. Ready-to-Paste Handoff Prompt (for a Session in `~/src/jj-waltz`)

> You are executing **Slice 5B** — cutting `~/src/jj-waltz` over to `~/src/diff-dirs` **`0.13.0`** (already landed at `lmwptmnq` / `3687a7b3`, where all 8 legacy schedulers are retired and `-24.8k` lines deleted).
>
> **Start by reading:**
> 1. `/home/rektide/src/diff-dirs/design/architecture/assessment-first-handoff1-jw.gem4nh.md` (exact `0.13.0` API exports & reading guide)
> 2. `/home/rektide/src/diff-dirs/design/architecture/assessment-first-rfc1.gem4nh.md` (Sections 3, 5.3, 5.4 — locked operator decisions & 4 integrated witnesses)
> 3. `/home/rektide/src/diff-dirs/design/architecture/assessment-first-annealing0.gpt63a.md` (`## JW is the best design test — bring it forward`)
> 4. `/home/rektide/src/diff-dirs/design/performance/cutover-log0.gem4nh.md` (measurement rules & Entry 0–8 provider numbers)
>
> **Locked Operator Direction (DO NOT backtrack on these):**
> - **Whole-replacement cutover, forward-only, zero migration code:** Retire JW's `LegacyFull` `Auxiliary` visitor, `SyncCursor`/`SyncParts v5`, and per-directory `serde_json` + SHA-256 `seal()` completely. No compatibility shims or selectable old engine.
> - **Soft, low-obligation fail-fast only:** Use `FailPolicy::SoftFailFast` (directory-interleaved group-boundary stop + `Step::Cleanup` unwind) or report-at-end — do NOT chase heavy cross-thread cancellation signalling. Deliberately update any old test (such as `streaming.rs:1243-1270`) that assumed subtree-serialized opaque application across lanes.
> - **Low-overhead happy path + Tier 1/2 `PreferPrivate` default-on:** Use `CopyPolicy::ReflinkRequired`, `PublicationPolicy::PreferPrivate` (Tier 1 `0700` sibling + Tier 2 `0700` wrapper for `umask 0022` / nested `0755` parents, falling back pre-start to fast `VisibleDirect` when ineligible, NEVER `PublishThenRestrictRoot`), and `ReplaceMode::DirectReplace` default on ordinary reseed (with `AtomicStagedReplace` opt-in if any specific path requires it).
> - **Ambitious Slice 5 scope — go all the way:**
>   1. **Unify `jw add` and `jw reseed` onto `JwOrdinaryObservation` + mode-specific `JwOrdinaryEffect`:**
>      - Move pattern/link-prefix non-descending checks into zero-alloc borrowed `ObservationPolicy::names()` so unrelated tracked dirs (`src/`, `docs/`, etc.) incur **0 child stats**.
>      - Preserve real JW invariants: `.jj`/`.git` **skipped** in `Search` and **refused** inside `SelectedMirror`; vanished donor root in `Search` does NOT authorize deleting receiver payload; inside `SelectedMirror`, source absence authorizes deletion; keep JW's mount/device guard (`st_dev` + topology/bind-mount checks) running in a shared pure post-fact hook for BOTH read-only assessors and writers; preserve `jw add`'s frozen root proof, no-match success, create-only obstruction refusal, and outer rollback boundary.
>      - Enable `ParallelLeafWorkers` (caller-owned pool) for fresh absent/private payload creation in `jw add` where configured.
>   2. **Multi-workspace `jw add` creation reorder:** Register rollback ownership as each sparse JJ workspace is created *before* running a single multi-receiver `reconcile_listed` + `SyncStream` cohort so `jw add w1 w2` shares donor acquisition across workspaces (and test outer rollback after a later receiver's link failure).
>   3. **Batched JJ native transitions for multi-receiver tracked `reconcile_listed` (follow Astra's 4-step pin-recheck sequence!):**
>      - Freeze old tips **O**, source **S**, desired **D**, manifests, and link/ignore inputs once.
>      - Establish each eligible receiving child serially (keeping route-specific checks), then **after the last JJ operation** revalidate shared **S** and every participating child/registration before running **one multi-target `reconcile_listed` call** (do NOT hoist pin checks before JJ ops that can rewrite history).
>      - Record every lane result before propagating the first error; gate each adoption on success **and** complete `ManifestCoverage` (including `RetainedAttributes::ManifestExecutable` and retired obsolete **O** paths).
>      - On a lane-local native failure, finish already-covered still-valid peers to a verified state if shared **S**/history remains valid; stop on shared failure; never start the ordinary cohort after native failure.
>      - Include Astra's decisive test: A and B have **different O**, share **S**, **D ≠ S**; A retains a stat-equal tracked executable needing correction; B has an unowned local below a would-be collapse; verify coverage, preserved local, adoption, identities, and reverse receiver order `[B, A]`.
>   4. **Honest `PLANNED` / dry-run preview:** Keep cheap declaration `PLANNED` fast, and support live **observed drift** / **would-apply** inspection using `JwOrdinaryObservation` (+ pure `EffectPolicy` without executing writes) clearly stating which world it observed.
>   5. **Small, logical commits (`jj commit`, NEVER push!)** as you go across: (1) `0.13.0` dependency bump + `JwOrdinaryObservation`/`JwOrdinaryEffect` + `reseed` ordinary cohort, (2) `jw add` cutover + `PreferPrivate` + multi-workspace reorder + rollback tests, (3) batched multi-receiver native tracked `reconcile_listed` + decisive `A/B different-O` test, (4) `PLANNED` / preview + docs + **all 4 Integrated Acceptance Witnesses** measured on disposable Btrfs fixtures (fresh `jw add` under `umask 0077` & `0022`, clean & mixed N1/N2 `jw reseed`, tracked manifest renewal, publication/collision/rollback matrix, observer-off release timings vs. revision-pinned pre-cutover JW control!).
>
> **Working discipline:** Check `jj status` and existing tests in `~/src/jj-waltz` first. Stay 100% offline where possible, verify `cargo test` + `cargo clippy --all-targets -- -D warnings`, report wall/user/system time, listings, route checks, retained resources, and actual effects separately, and surface any place where real JW code exposes a friction in `diff-dirs` `0.13.0`.
