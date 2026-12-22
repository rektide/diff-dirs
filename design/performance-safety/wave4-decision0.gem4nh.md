---
type: DecisionSummary
title: "Wave 4 — Joint correctness, performance, and baseline decision"
description: "Joint synthesis of Wave 4 independent correctness (G) and performance (H) reviews, post-review corrections (H-R1, G-B1, G-N1, G-N2, G-N3), H-R1 recheck receipts, and per-promise recommendations on diff-dirs 9344c7a3 + jj-waltz b328ba13."
resource: /design/performance-safety/wave4-decision0.gem4nh.md
status: proposed
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-22" }
sources:
  - resource: "agy://66eb7505-c2bd-4d06-ba5f-1c7a4cc04845"
    title: "Wave 4 coordinator orchestration, review join, post-review fix commission, and baseline framing."
  - resource: "agy://0206d7f1-fa76-41cf-8d41-a9eab7113b8a"
    title: "Executed post-review corrections (H-R1, G-B1, G-N1, G-N2, G-N3), ran serialized ABBA 12k-file H-R1 recheck, authored joint decision, and synced maintained docs."
  - resource: /design/performance-safety/wave4-validation0.gpt63a.md
    title: "Wave 4 independent review brief and joint decision table contract."
  - resource: /design/performance-safety/wave4-correctness-review0.gem4nh.md
    revision: 60bda99f
    title: "Independent Reviewer G adversarial correctness report identifying G-B1, G-N1, G-N2, and G-N3."
  - resource: /design/performance-safety/wave4-perf-review0.gem4nh.md
    revision: 1b11a220
    title: "Independent Reviewer H release ABBA timing, allocator census, type-size audit, and strace report identifying H-R1."
  - resource: /tree/inspect/src/acquire.rs
    revision: 9344c7a3
    title: "Lazily boxed AcquisitionCell comparison memo (H-R1 fix, 496 B align 16 -> 216 B align 8)."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 9344c7a3
    title: "SelectionBuilder::collapse narrowed-manifest authority enforcement (G-N1 fix)."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: 9344c7a3
    title: "Step::Cleanup and Step::Finish focused_scope preservation into observed.scoped (G-N2 fix)."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs"
    revision: b328ba13
    title: "ResolvedCommand::resolve pre-mutation unavailable sharing backend refusal (G-B1 fix)."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: b328ba13
    title: "Deferred CreateRouteIfNeeded planned/applications accounting in JwOrdinaryEffect (G-N3 fix)."
verification:
  method: "Independent Reviewer G & H reports on frozen reviewed pair (diff-dirs 2b44690e + jj-waltz f60e978d), followed by separate reviewable correction commits, full offline test/clippy suites with and without file-comparison, rustc -Zprint-type-sizes, and serialized 4-round ABBA 12,000-file jw add/clean/mixed release recheck on local Btrfs."
  scope: "Linux 7.3.0 x86_64 Btrfs (/dev/nvme0n1p6, compress=zstd:5, umask 0022), rustc 1.102.0-nightly (0d885462f 2026-12-22/12-07), final verified pair diff-dirs wpokurmt (9344c7a3) + jj-waltz oumqkukm (b328ba13)."
---

# Wave 4 — Joint correctness, performance, and baseline decision

**Recommended next baseline pair:** `diff-dirs` **`wpokurmt` (`9344c7a3`)** + `jj-waltz` **`oumqkukm` (`b328ba13`)** (with this decision & doc sync layered directly above `diff-dirs` `9344c7a3`).

Both independent Wave 4 reviews ran on the frozen candidate pair (`diff-dirs` `kvzswomm` / `2b44690e` + `jj-waltz` `untpwtqw` / `f60e978d`) before any fixes were applied:

- **Reviewer G ([`wave4-correctness-review0.gem4nh.md`](wave4-correctness-review0.gem4nh.md), `urulnxko` / `60bda99f`):** Confirmed all Wave 1–3 core library guarantees and all default-build `jj-waltz` guarantees, while surfacing **1 blocking defect (`G-B1`)** on `--no-default-features` `jw` builds and **3 non-blocking gaps (`G-N1`, `G-N2`, `G-N3`)**.
- **Reviewer H ([`wave4-perf-review0.gem4nh.md`](wave4-perf-review0.gem4nh.md), `zovxoqxp` / `1b11a220`):** Confirmed unrelated `diff-dirs` work is faster or flat with strictly fewer allocations on all 19 arms and exact per-operation pricing for Wave 2–3 safeguards, while exposing **1 compile-time layout regression (`H-R1`)**: enabling `file-comparison` widened `AcquisitionCell` from `208 B` (align 8) to `496 B` (align 16), adding `+6.77%` on `12,000`-file `jw add` and `+6.3%` (`+78 ms`) `ordinary_ms` on `12,000`-file `mixed` reseed even with sharing disabled.

All five findings (`H-R1`, `G-N1`, `G-N2`, `G-B1`, `G-N3`) have now been fixed in separate reviewable commits, verified offline under both default and `--no-default-features` / `--all-features` builds, and rechecked with a matched serialized ABBA `12,000`-file release run confirming the `H-R1` tax is eliminated (`+0.20%` `add`, `-0.05%` `mixed` `ordinary_ms`).

---

## Joint per-promise decision table

| Promise and affected caller | Control → candidate evidence | Cost and denominator | Remaining limit | Recommendation |
| --- | --- | --- | --- | --- |
| **Retained executable & xattr aliased-inode refusal** (`reconcile_listed`, `SyncStream`, `jw` native refresh) | Linked donor/sibling/outside names remain untouched (`0644` / `user.tag=keep-me`) with `EffectErrorKind::Refused`; earlier valid correction credited; incomplete coverage blocks JW native adoption (`native_guard_and_lane_acceptance_refuse_aliased_retained_executable_and_keep_controls`); no-op hardlinks succeed with 0 writes. | **0 extra syscalls / 0 writes on no-op**; reuses already prepared target metadata (`stream-guard` clean/refresh unchanged). | Stable nonhostile tree assumption (no race defense against concurrent `link(2)` mid-op). | **default** |
| **Route-only traversal (`traverse_dir`, `create_route_if_needed`) & `KeepDir` xattr preview** (`diff-dirs`, `jw` ordinary search) | Unselected workspace root and `pkg/` retain `user.review=keep` on `**/cache` match and no-match; missing routes do not materialize on no-match; `G-N3` fixed in `b328ba13` so unmatched absent routes report `0` planned and `0` applications (`unmatched_route_only_search_reports_zero_planned_and_applications`). | **≤ 0 net cost**: 0 attribute/xattr acquisition on route ancestors; `pruned-slope` holds 0 extra stats across `reject_64..4096`. | Materialized lazy routes still create umask-respecting directories without donor mode/xattr mirroring (intentional route-only contract). | **default** |
| **Combined `route_only` + `endpoint` rejection & narrowed-manifest `Collapse` guard** (`diff-dirs`) | Conflicting duplicate entries rejected deterministically in both orders (`InvalidInput`); narrowed-manifest `Collapse` refused pre-mutation with `EffectErrorKind::Refused` in **both** `SelectionBuilder::preview` and `SyncStream` (`G-N1` fixed in `9344c7a3`); unrestricted `PhysicalSubtree` control collapses cleanly in both. | **0 overhead on `DirectoryInput::Physical`** (1 branch skips manifest loop; 0 bytes added to `LiveEntrySlot`). | Preview does not run `check_collapse_descendant` target subwalks on unrestricted collapses (mount/device guard violations inside unrestricted target dirs remain execution-time refusals). | **default** |
| **Unified observation reporting, repeated snapshots, and forward-only `PartsV7`** (`diff-dirs`, `examples/reconcile`) | Paired reader & writer fold `observed.scoped = true`; mixed recipes withhold single comparator; repeated `report_snapshot()` calls agree on finish errors and lazy-parent credit without double-counting; all `PartsV7` cuts preserve partiality and reject v5/v6 and policy/input/recipe drift (`examples/reconcile` 8/8); `G-N2` fixed in `9344c7a3` so `Step::Cleanup` and finish errors inside focused dirs preserve `observed.scoped = true`. | **≤ 0 net cost** on default `parallel` build (`clean-wide` −6.0% wall / −1.44 MB bytes; `fresh-absent` −4.1% wall / −4,353 alloc reqs); 0 checkpoint overhead for in-process callers. | Forward-only `PartsV7` (`PARTS_V7_VERSION = 7`) intentionally rejects v5/v6 without migration. | **default** |
| **Wave 2 `DirectReplace` early donor open before `unlink` + `FailureSide` / `FailureDisposition`** (`diff-dirs`, `jw`) | Unreadable `0000` donor preserves old inode and bytes (`FailureSide::Donor`, `FailureDisposition::PreRetirement`); live Btrfs `chattr +C` late clone reports `FailureDisposition::RetiredUnfilled` with 0 partial residue; Tier 2 wrapper cleanup error reports `PublishedCleanupFailed` preserving `published_roots == 1`. | **0 extra syscalls, 0 extra FDs, ≤ 0 wall delta** (`dirty-replace` ABBA `36.92 → 36.19 ms`, −1.99%, −513 alloc reqs / −2.0 reqs per replaced file). | Late post-unlink clone/copy/xattr failure can still retire old name (`RetiredUnfilled`); non-Linux path-only clone cannot reuse open donor handle. | **default** |
| **Wave 2 `AtomicStagedReplace`** (opt-in `ReplaceMode::AtomicStagedReplace`) | Preserves old inode and bytes through live Btrfs `chattr +C` clone failure and strict pre-publish verification failure (`PreRetirement`, 0 `.diff-dirs-*` residue). | **`+13.9–22.0 µs` / replaced file** (`+9.8%` to `+11.6%` write-heavy wall, `+6.6%` mostly-clean; `+1` alloc req / `+138–143 B` total across 256 files; `−256 unlink`, `+256 rename`, `+256 getpid`). | Costs ~10–12% on every replaced file; requires parent writability for sibling slot; not `fsync` crash-durable. | **opt-in** (keep `DirectReplace` default) |
| **Wave 2 pre-staged dir-to-file `Collapse` + incremental removal + `0550` restore** (`diff-dirs`, `jw`) | Live Btrfs `chattr +C` clone fails pre-retirement leaving target subtree intact; 2nd-file removal error inside `0550` dir credits 1st removal, restores `0550`, and leaves 0 stage residue; Phase 4 publish failure reports `RetiredUnfilled` with 0 residue. | **`~479 µs` / collapsed directory** (`30.67 [29.83–32.41] ms` for 64 dirs × 4 children → files = 384 visible ops, `~80 µs`/vis op); 0 cost outside dir→file type changes. | Post-removal rename failure still leaves `RetiredUnfilled` (honestly reported, 0 residue). | **default** |
| **Wave 3 `file-comparison` compiled into `jw` by default + `--no-default-features` refusal** (`jj-waltz` CLI) | `H-R1` fixed in `24bd36ee` (`AcquisitionCell` `496 B align 16 → 216 B align 8`); 12k-file ABBA recheck confirms tax gone (`add +0.20%`, `mixed ord −0.05%`); `G-B1` fixed in `b328ba13` so `--no-default-features` rejects any non-`None` `--sharing` in `ResolvedCommand::resolve` before preview, preservation, or tracked writes across all 3 counterexamples. | **`+8 B` / `AcquisitionCell`**, **0 heap allocs**, **0 extra syscalls**, **within noise (`−0.05%` to `+0.22%`)** on 12k-file `add`/`clean`/`mixed` with `--sharing none`. | Runtime Btrfs/reflink capability on `file-comparison`-enabled builds is still validated at execution admission rather than static resolve. | **default** (upgraded from *revise* after `H-R1` + `G-B1` fixes & recheck) |
| **Wave 3 `--sharing best-effort-*`** (`SharingPolicy::BestEffortShared`, opt-in `jw reseed`) | Probes equal regular files via Btrfs `FIEMAP`, privatizes hardlinks and reflinks unshared copies (`512/512` on 64 KiB incompressible), keeps inline/compressed `Unknown` by default without failing; `0` FIEMAP ioctls when disabled. | **`~61.5 µs` / file** (already-shared probe, `3` ioctls/probed file); **`~194 µs` / file** (probe + `FICLONE` renewal); **`~50 µs` / file** (`+204 ms` / `6.3×` `ord_ms`) wasted on 4,096 small Btrfs inline files with 0 repairs. | Does not re-verify repairs (`sharing_repairs_verified == 0`); 3 ioctls per probed file; no benefit on Btrfs inline/compressed extents. | **opt-in** (never default) |
| **Wave 3 `--sharing ensure-*`** (`SharingPolicy::EnsureShared`, opt-in `jw reseed`) | Freshly re-probes ONLY repaired pairs (`probe_pair_sharing_fresh`) before crediting `sharing_repairs_verified`, failing explicitly on `InstalledVerificationUnmet`; quiet repeat drops to observation-only (`0` repairs, `0` verify probes); `0` FIEMAP ioctls when disabled. | **`+90.8 µs` / repaired file** above `best-effort` (`+46.5 ms` for 512 × 64 KiB repairs; `1,024` extra FIEMAP + `2,048` extra `FS_INFO`/`GET_SUBVOL_INFO` ioctls). | Re-probes donor once per repaired receiver (`2N` vs `N`) and issues `FS_INFO` + `GET_SUBVOL_INFO` per probed FD; inline/compressed extents stay `Unknown`. | **opt-in** (never default) |

---

## Post-review correction receipts

All five findings from Reviewers G and H were resolved in three separate reviewable commits layered cleanly on top of the frozen reviewed pair:

| ID | Repo & Commit | Trigger | Fix & Verification Receipt |
| --- | --- | --- | --- |
| **`H-R1`** | `diff-dirs` `wmukyont` (`24bd36ee`) | Inline `Mutex<recipe_acquire::Memo>` widened `AcquisitionCell` from `208 B` (align 8) to `496 B` (align 16) under `file-comparison`, regressing 12k-file `jw add` (`+6.77%`) and `mixed` `ordinary_ms` (`+6.3%`). | Moved comparison memo behind `Option<Arc<Mutex<Memo>>>` inside `CellState` via `AcquisitionCell::comparison_memo()` (never holding `CellState` lock across I/O). Release `-Zprint-type-sizes` confirms **`216 B` (align 8)** (`-280 B`, `-56.5%`, `+8 B` over `208 B` default). Added `acquisition_cell_stays_compact_and_align_8` unit test; `cargo test --offline -p diff-dirs-tree-inspect -p diff-dirs-tree-compare -p diff-dirs-transfer-sync --all-features` and `clippy -D warnings` passed. |
| **`G-N1`** | `diff-dirs` `wpokurmt` (`9344c7a3`) | `SelectionBuilder::preview` emitted `PlannedAction::Collapse` on narrowed manifests where `SyncStream` refused pre-mutation. | Carried `allows_unrestricted_subtree_collapse` on `LiveEntrySlot` (O(1) `true` on `DirectoryInput::Physical`, zero bytes added), exposed `slot_allows_unrestricted_subtree_collapse` on `ObservedLane`/`EnrichableLane`, and enforced it inside `SelectionBuilder::collapse`. Verified with `g_n1_preview_and_execution_agree_on_narrowed_manifest_collapse`. |
| **`G-N2`** | `diff-dirs` `wpokurmt` (`9344c7a3`) | Failing inside a focused directory before `Step::Finish` left `observed.scoped == false` on `Step::Cleanup`. | Propagated `observation.group.is_focused()` to open frame lanes immediately upon observing a focused group, exposed `CleanupFrame::is_focused_scope()`, and folded `focused_scope` into `observed.scoped` on `Step::Cleanup` and `Step::Finish` errors. Verified with `g_n2_step_cleanup_preserves_focused_scope_when_lane_fails_inside_focused_dir`, full `diff-dirs-transfer-sync` default + `--all-features`, `examples/reconcile` (8/8), and `clippy -D warnings`. |
| **`G-B1`** | `jj-waltz` `oumqkukm` (`b328ba13`) | **Blocking:** On `--no-default-features` builds, `jw reseed` mutated tracked files and `@` commit before failing in `Phase::Ordinary`, exited `0` with `--no-copy-ignored --sharing ...`, and exited `0` with `--dry-run --sharing ...`. | Added pre-resolution check in `ResolvedCommand::resolve` rejecting any non-`None` `request.sharing` when `!diff_dirs_sync::pair_sharing_backend_available()` (citing `file-comparison` unavailability) before `Resolution::capture`, preview, `Phase::Preserve`, or `native::establish_batch`. Expanded `reseed_without_file_comparison_rejects_sharing_before_mutation` to verify all 3 live counterexamples under `--no-default-features`. |
| **`G-N3`** | `jj-waltz` `oumqkukm` (`b328ba13`) | `JwOrdinaryEffect::select` incremented `st.planned` and `group_had_effect` on `CreateRouteIfNeeded`, inflating `totals.planned == 1` / `applications == 1` on unmatched `**/cache` searches over absent routes. | Stopped pre-crediting `CreateRouteIfNeeded` in `select()`, folding `lane.materialized_lazy_ancestors.len()` into `totals.planned` in `project_stream_report`. Verified with `unmatched_route_only_search_reports_zero_planned_and_applications`, `jj-waltz-transfer-workspace` (60 default / 57 no-default), `jj-waltz-refill-engine --lib` (24), `jj-waltz --bin jw --test reseed` (62 + 55), and strict `clippy -D warnings` under both feature graphs. |

---

## `H-R1` performance recheck on the fixed pair (`9344c7a3` + `b328ba13`)

Release binaries built offline on the fixed pair (`diff-dirs` `9344c7a3` + `jj-waltz` `b328ba13`, `rustc 1.102.0-nightly`, local Btrfs `compress=zstd:5`, `umask 0022`):

- `jw-fixed-default` (`[default, file-comparison]`): SHA-256 `052a577b0fde489972303704986001d31834d366c129adbb7304eff90e2a8e66`
- `jw-fixed-nofc` (`--no-default-features`): SHA-256 `d27fcc3c6a0c10895e69e2ffb0c8c643f209e8ada004c83ea278a1c961ec6ff9`

Matched serialized ABBA comparison (`nofc, fc | fc, nofc | nofc, fc | fc, nofc` = 4 rounds/binary) on Reviewer H's exact `12,000`-file workload (`1,500 pkgs × 8 leaves`, `N=2` receivers = `24,000` receiver files, `--sharing none`, `mixed` = `12,001` reflinked / `1` removed, exact outcome verification outside timing):

| Metric (`jw-large-12000`, `N=2`, `--sharing none`) | Before `H-R1` (`2b44690e` + `f60e978d`, `496 B` cell) | After `H-R1` (`9344c7a3` + `b328ba13`, `216 B` cell): `nofc` med [min–max] | After `H-R1`: `fc` med [min–max] | After `H-R1`: paired med Δ (`fc` vs `nofc`) | Raw within-round deltas (`fc − nofc`) |
| --- | --- | ---: | ---: | ---: | --- |
| `add` wall (`N=2`) | **`+6.77%`** (`4/4` slower) | 2,972.7 [2,893.3–3,025.4] ms | 2,965.1 [2,895.5–3,065.0] ms | **`+0.20%`** (`-0.26%` med Δ; `2/4` faster) | `[-78.8, -27.1, +92.8, +39.6] ms` |
| `clean` wall (`N=2`) | `+0.64%` | 634.5 [621.2–670.2] ms | 625.8 [620.5–637.4] ms | **`-0.88%`** (`-1.38%` med Δ) | `[-42.4, +2.5, -6.1, -5.1] ms` |
| `clean` `ordinary_ms` | `[-26, +16, +6, +12]` ms | 236.0 [224–251] ms | 226.0 [222–230] ms | **`-4.77%`** (`-4.24%` med Δ) | `[-18, +6, -26, -5] ms` |
| `mixed` wall (`N=2`) | **`+4.33%`** (`4/4` slower) | 1,585.9 [1,546.1–1,595.5] ms | 1,596.3 [1,552.8–1,625.9] ms | **`+0.22%`** (`+0.65%` med Δ; `2/4` faster) | `[+16.6, -29.1, +79.8, -9.5] ms` |
| `mixed` `ordinary_ms` | **`+6.3%` / `+78 ms`** (`4/4` slower) | 1,181.0 [1,150–1,196] ms | 1,190.5 [1,146–1,219] ms | **`-0.05%`** (`-0.5 ms` paired med; `2/4` faster) | `[+19, -30, +69, -20] ms` |

**Result:** Boxing `AcquisitionCell::comparison` completely eliminated the compile-time `file-comparison` overhead on sharing-disabled workloads, justifying keeping `file-comparison` enabled by default in `jj-waltz`.

---

## Open owner choices and deferred follow-ups

The operator owns accepting these defaults and baseline pair (`diff-dirs` `9344c7a3` + `jj-waltz` `b328ba13`):

1. **Defaults proposed for acceptance:**
   - Keep `DirectReplace` (now with early donor open before `unlink`) as default and `AtomicStagedReplace` as opt-in (`+10–12%` per replaced file).
   - Keep `file-comparison` compiled into `jj-waltz` by default (`--sharing` runtime opt-in, never default on ordinary reseeds).
   - Keep `PartsV7` forward-only without v5/v6 migration.
2. **Deferred opt-in performance optimizations (not blocking baseline acceptance):**
   - **Per-device/subvol caching of `BTRFS_IOC_FS_INFO` + `BTRFS_IOC_GET_SUBVOL_INFO`** in [`tree/observe/src/layout.rs`](/tree/observe/src/layout.rs) (would eliminate ~2/3 of sharing ioctls during opt-in `--sharing` runs).
   - **Donor extent-map reuse across multi-receiver `EnsureShared` repair verification** in [`tree/inspect/src/sharing.rs`](/tree/inspect/src/sharing.rs) (would cut post-repair verification probes from `2N` to `N` on `N>1` cohorts).
   - **Cache `std::process::id()` once per `StreamScope`** in [`transfer/sync/src/stream/scope.rs`](/transfer/sync/src/stream/scope.rs) (removes 1 `getpid()` per file under opt-in `AtomicStagedReplace`).
3. **Pre-existing baseline failures outside Waves 1–4 (unchanged, tracked separately):**
   - `diff-dirs-perf-operation::phase_rows::diagnosed_instrument_emits_valid_schema_two_rows` (`events_recorded == 0`, pre-existing since `cf5dadf5`).
   - `diff-dirs-perf-runner::retirement::supported_tree_and_cli_are_native_and_historical_csv_still_reports` (pre-existing since `f0c6a150`).
   - `diff-dirs-transfer-sync::streaming_sync::annealing1_p2b_lazy_ancestor_under_readonly_parent_relaxes_lazily_and_restores_with_zero_cost_when_unmatched` (mask-sensitive assertion under `umask 077`; passes under `umask 022`).
   - `jj-waltz-refill-engine::command::preview_is_planned_and_read_only_including_prepare_and_pending_assertion` (`refill/engine/tests/command.rs:414`, pre-existing from embedded-jj migration `8d6f5397`/`f390bc0c`).
