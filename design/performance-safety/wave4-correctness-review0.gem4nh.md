---
type: CorrectnessReview
title: "Wave 4 — Independent correctness review (Reviewer G)"
description: "Adversarial correctness and failure-safety verification of the frozen diff-dirs (2b44690e) + jj-waltz (f60e978d) candidate pair across Waves 1–3."
resource: /design/performance-safety/wave4-correctness-review0.gem4nh.md
status: draft
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-22" }
sources:
  - resource: "agy://66eb7505-c2bd-4d06-ba5f-1c7a4cc04845"
    title: "Wave 4 coordinator assignment and frozen candidate pair specification."
  - resource: "agy://fc6031b3-9589-4b29-a3dc-28f3ad40888a"
    title: "Independent Reviewer G verification runs, live Btrfs/strace adversarial probes, and report authorship."
  - resource: /design/performance-safety/README.md
    revision: 2b44690e
    title: "Wave 1–4 shared rules, baseline pair, and correctness boundaries."
  - resource: /design/performance-safety/wave4-validation0.gpt63a.md
    revision: 2b44690e
    title: "Wave 4 Reviewer G challenge matrix and joint decision format."
  - resource: /design/overnight-review/workspace0.gpt63a.md
    revision: 2b44690e
    title: "Prior serial workspace failures and umask 077/022 reproduction baseline."
  - resource: /transfer/sync/src/kernel.rs
    revision: 2b44690e
    title: "Shared aliased-inode refusal in conform_retained_executable."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 2b44690e
    title: "Route-only directory actions, preview, and shared equal-file sharing decisions."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 2b44690e
    title: "DirectReplace early donor open, Collapse pre-staging, failure dispositions, and post-repair verification."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: 2b44690e
    title: "SyncStream execution, collapse authority gate, snapshot folding, and cleanup unwinding."
  - resource: /transfer/sync/src/stream/checkpoint.rs
    revision: 2b44690e
    title: "Forward-only PartsV7 persistence and changed-policy/input rejection."
  - resource: /tree/inspect/src/observation.rs
    revision: 2b44690e
    title: "DeclaredDirectory::Focused duplicate conflict rejection and unrestricted collapse authority."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: f60e978d
    title: "JwOrdinaryEffect routing, sharing integration, and cohort preview/execution."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs"
    revision: f60e978d
    title: "Reseed command orchestration (resolve, preview, execute_handoff) where --no-default-features sharing refusal is missing pre-mutation."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/tests/command.rs"
    revision: f60e978d
    title: "Pre-existing embedded-jj baseline test failure at line 414/475."
verification:
  scope: "Linux x86_64 Btrfs (/dev/nvme0n1p6), rustc 1.102.0-nightly (0d885462f 2026-12-07), cargo 1.102.0-nightly (17f7fa48a 2026-12-05), cargo-nextest 0.9.122, strace + chattr +C + setfattr live probes."
  method: "Offline (--offline --locked) product suites (backend-off and all-features), standalone examples, serial all-features workspace runs under umask 077 and 022, jj-waltz default and --no-default-features suites, and independent disposable adversarial probes in Rust and bash/strace."
---

# Wave 4 Correctness Review (Reviewer G — "Try to break the promises")

## Overall Verdict

**Conditional pass with 1 blocking defect in `jj-waltz` (`f60e978d`) on `--no-default-features` builds, plus 3 non-blocking gaps (2 in `diff-dirs` `2b44690e`, 1 in `jj-waltz` `f60e978d`).**

All Waves 1–3 core library guarantees in **`diff-dirs` (`kvzswomm` / `2b44690e`)** and all **default-build** sharing/routing/tracked-refresh guarantees in **`jj-waltz` (`untpwtqw` / `f60e978d`)** held under independent adversarial testing (including live Btrfs `chattr +C` incompatible clones, `setfattr` xattr controls, `chmod 0000` donor-open failures, `0550` partial collapse failures, `PartsV7` cut replays, and `strace` `FS_IOC_FIEMAP` counts). Zero regressions were introduced across the 357-test serial `diff-dirs` workspace suite (45 new Wave 1–3 tests all pass under both `umask 077` and `umask 022`).

However, independent adversarial testing of **Challenge Row 5** disproved the pre-mutation refusal claim for **`jj-waltz` compiled with `--no-default-features`**:

- **Blocking Defect `G-B1` (`jj-waltz` `f60e978d`, Challenge 5):** `jw reseed` does **not** check `pair_sharing_backend_available()` during `ResolvedCommand::resolve`, `preview`, or before `native::establish_batch`. On a `--no-default-features` build:
  1. With `--copy-ignored cache --sharing ensure-private-shared` against a receiver behind the donor on tracked commits, `jw reseed` runs `Phase::Preserve` and `native::establish_batch` — **reflinking tracked files, overwriting `tracked.txt` on disk, adopting source state, and reparenting `@` in `jj`** — *before* failing in `Phase::Ordinary`.
  2. With `--no-copy-ignored --sharing ensure-private-shared` (empty ordinary patterns), `Phase::Ordinary` is skipped and `jw reseed` **exits `0` (`"status": "complete"`)** despite requesting strict sharing on a build lacking `file-comparison`.
  3. With `--dry-run` (without `--inspect`) and `--sharing ensure-private-shared`, `jw reseed` exits `0` (`PLANNED`).

All 3 non-blocking gaps (`G-N1`, `G-N2`, `G-N3`) preserve filesystem safety (zero wrong writes, zero false clean claims) and are documented below for follow-up polish.

---

## Frozen Candidate Pair, Environment, and Feature Graph

| Item | Value |
|---|---|
| Starting reference pair | `diff-dirs` `8a5ca92ccd48` (tree matching `7298dd65d3e6`) + `jj-waltz` `d7de022a156d` (plus pre-existing embedded-jj commits `8d6f5397`, `f390bc0c`) |
| Frozen candidate `diff-dirs` | `kvzswommtuqp` (`2b44690e1a6d`, 21 commits above `8a5ca92ccd48`; working copy `@` = `urulnxko` empty) |
| Frozen candidate `jj-waltz` | `untpwtqw` (`f60e978d`, workspace package version `0.13.0`) |
| Resolved path deps (`jj-waltz`) | `diff-dirs-tree-api`, `diff-dirs-tree-inspect`, `diff-dirs-transfer-sync` all resolve to `/home/rektide/src/diff-dirs/...` (`v0.13.0`) |
| Toolchain | `rustc 1.102.0-nightly (0d885462f 2026-12-07)`, `cargo 1.102.0-nightly (17f7fa48a 2026-12-05)`, `cargo-nextest 0.9.122` |
| Filesystem & tools | Live Btrfs (`/dev/nvme0n1p6`, `chattr +C`, `setfattr`/`getfattr`, `strace` ptrace active); default shell umask `0000`, explicitly tested under `077` and `022` |

### Verified Cargo Feature Graphs (`--locked --offline`)

```text
# jj-waltz default:
cargo tree --locked --offline -p jj-waltz -e normal -i diff-dirs-tree-inspect -f '{p} features=[{f}]'
-> diff-dirs-tree-inspect v0.13.0 (/home/rektide/src/diff-dirs/tree/inspect) features=[file-comparison]
   wired through diff-dirs-{transfer-sync,tree-api,tree-compare} and jj-waltz{,-refill-engine,-transfer-workspace,-workspace-lifecycle}

# jj-waltz --no-default-features:
cargo tree --locked --offline -p jj-waltz --no-default-features -e normal -i diff-dirs-tree-inspect -f '{p} features=[{f}]'
-> diff-dirs-tree-inspect v0.13.0 (/home/rektide/src/diff-dirs/tree/inspect) features=[]

# diff-dirs targeted backend-off (-p diff-dirs-transfer-sync):
-> diff-dirs-tree-inspect v0.13.0 (/home/rektide/src/diff-dirs/tree/inspect) features=[]

# diff-dirs whole workspace (confirms perf/comparison activates file-comparison):
-> diff-dirs-tree-inspect v0.13.0 (/home/rektide/src/diff-dirs/tree/inspect) features=[file-comparison,parallel]
   via diff-dirs-perf-comparison and diff-dirs-perf-operation
```

---

## Challenge Matrix Verdicts

### Row 1 · Ordinary search & tracked refresh with hardlinked names; no-match `**/cache`

- **Verdict:** **PASS** (1 non-blocking accounting quirk `G-N3` in `jj-waltz`).
- **Adversarial cases verified (disposable trees under `.test-agent/w4g/`):**
  1. **Tracked refresh (`reconcile_listed` + `RetainedAttributes::ManifestExecutable`) with hardlinked `b_tool` (`0644` vs donor `0755`)** aliased to: (a) unselected donor name, (b) unselected target sibling, and (c) outside file, preceded by an independent `a_early` (`0644 -> 0755`):
     - Refuses `b_tool` **before `chmod`** (`EffectErrorKind::Refused` / `Failure::refused`); unselected alias and `b_tool` remain `0644`.
     - Earlier legitimate correction on `a_early` succeeds (`0755`) and remains credited (`retained_permissions_set == 1`).
     - `coverage.complete == false`, blocking JW `accept_lane` adoption (`native_guard_and_lane_acceptance_refuse_aliased_retained_executable_and_keep_controls` also passed in `jj-waltz-refill-engine --lib`).
  2. **No-op hardlink control** (donor `0755`, target hardlink already `0755`): succeeds with `coverage.complete == true` and `retained_permissions_set == 0` (zero `chmod`, zero extra stats).
  3. **Streaming `ConformXattrs` hardlink refusal** (`MirrorEffectPolicy` + `XattrSyncPolicy::BestEffort(UserOnly)`): hardlinked equal file with drifted `user.tag` refuses before modifying the unselected alias (`user.tag` remained `keep-me`).
  4. **Ordinary search with `**/cache` no-match and existing/missing routes (`JwOrdinaryEffect` + `preview_cohort_with_options` + `sync_cohort_with_options`)**:
     - Receiver workspace root and `pkg/` tagged `user.review=keep`, donor untagged, pattern `**/cache`, donor has `pkg/other.txt` and `absent_pkg/other.txt` (zero matches).
     - Preview: `would_conform_xattrs == 0`, `would_create_dirs == 0`.
     - Execution: `satisfied == true`; receiver root and `pkg/` **retain** `user.review=keep`; `absent_pkg/` is **not** created on disk (`completed.directories_created == 0`).
- **Non-blocking quirk `G-N3` (`jj-waltz/transfer/workspace/src/streaming.rs:700-703`):** On the unmatched `absent_pkg/` route, `JwOrdinaryEffect::select` increments `st.planned` and sets `group_had_effect = true` immediately upon calling `builder.create_route_if_needed(...)`, reporting `totals.planned == 1`, `totals.applications == 1` even when `0` directories were created (whereas `preview_cohort_with_options` and `diff-dirs` `SelectionReceipt` leave `CreateRouteIfNeeded` uncounted until materialized). No filesystem impact.

### Row 2 · Combined requests in both orders; type change above a protected descendant

- **Verdict:** **PASS on execution/filesystem safety** (1 non-blocking preview discrepancy `G-N1` in `diff-dirs`).
- **Adversarial cases verified:**
  1. **Combined `FocusedEntry::route_only("pkg", true, true)` + `FocusedEntry::endpoint("pkg", true, true)` in BOTH orders (`[route_only, endpoint]` and `[endpoint, route_only]`):**
     - Rejected deterministically in **both** `Walker` preview and `SyncStream` execution with `InvalidInput("conflicting duplicate declared entry for basename")` (`tree/inspect/src/observation.rs:3288-3320`).
     - Receiver files (`pkg/a.txt = "target-orig"`, `pkg/unlisted.txt = "keep-unlisted"`) remain completely untouched on disk.
  2. **Type change (`Collapse`: donor file `"pkg"` replacing target dir `"pkg/"`) above a narrowed descendant (`"" -> Focused([endpoint("pkg")])`, `"pkg" -> PhysicalSubtree`, `"pkg/sub" -> Focused([endpoint("keep.txt")])`):**
     - `SyncStream` refuses pre-mutation (`EffectErrorKind::Refused`: `"refusing directory-to-leaf collapse under narrowed manifest focus"`).
     - Final bytes verified on disk: `pkg/sub/keep.txt == "protected-bytes"`, `pkg/sub/other.txt == "other-bytes"`.
  3. **Unrestricted control (`"" -> Focused([endpoint("pkg")])`, `"pkg" -> PhysicalSubtree`, no narrowed descendant):**
     - `SyncStream` completes (`LaneOutcome::Completed`); `"pkg"` becomes a regular file with exact final bytes `"donor-file-bytes-unrestricted"`.
- **Non-blocking discrepancy `G-N1` (`transfer/sync/src/stream/policy.rs:2261` vs `stream/mod.rs:913-927`):** `SelectionBuilder::preview` returns `Ok(LanePreview { ops: [(0, PlannedAction::Collapse)], ... })` on the narrowed collapse manifest because `input.allows_unrestricted_subtree_collapse(collapse_rel)` is enforced in `SyncStream::step_once_inner`, not in `SelectionBuilder::collapse`. Execution never deletes without authority, but read-only preview predicts a `Collapse` that execution will refuse.

### Row 3 · Donor-open, late clone, partial removal, rename, and post-publication cleanup failures

- **Verdict:** **PASS** (every failure mode confirmed on live Btrfs + `chmod 0000` + `chattr +C` + fault injection).
- **Adversarial cases verified:**
  1. **Unreadable donor (`chmod 0000` regular file, non-root user) on `DirectReplace`:**
     - Fails with `FailureSide::Donor`, `FailureDisposition::PreRetirement`.
     - Old receiver file **survives with identical inode and bytes** (`old-target-survives`), `files_removed == 0`, 0 stage residue.
  2. **Real incompatible live Btrfs clone (`chattr +C` NOCOW donor, 64 KiB, `CopyPolicy::ReflinkRequired`, kernel `EINVAL` from `ioctl(FICLONE)`):**
     - `AtomicStagedReplace`: fails with `FailureDisposition::PreRetirement`; old receiver file **survives with identical inode and bytes**; 0 `.diff-dirs-*` stage residue.
     - `DirectReplace`: old receiver was retired after donor open succeeded; fails with `FailureDisposition::RetiredUnfilled`; partial file cleaned up (0 residue).
     - `Collapse` (donor `+C` file replacing target directory `pkg/`): pre-staged sibling clone fails **before** removing anything inside `pkg/`; fails with `FailureDisposition::PreRetirement`; `pkg/keep1.txt` and `pkg/sub/keep2.txt` survive intact; 0 stage residue.
  3. **Partial removal failure during `Collapse` inside a `0550` directory (injected write error on 2nd interior file `pkg/b_second.txt`):**
     - 1st file (`pkg/a_first.txt`) removed and credited (`files_removed == 1`, `visible_completed == 1`); 2nd file (`pkg/b_second.txt`) survives.
     - Unpublished staged sibling leaf is cleaned up (**0 stage residue**) and **not** credited (`files_copied == 0`).
     - Surviving directory `pkg/` has its **`0550` mode restored**.
  4. **`Collapse` Phase 4 publish failure (`inject_publish_error("pkg")` after subtree removal):**
     - Fails with `FailureDisposition::RetiredUnfilled`; removal credit preserved (`files_removed == 1`, `directories_removed == 1`, `files_copied == 0`); staged leaf cleaned up (0 residue).
  5. **Post-publication Tier 2 wrapper cleanup failure (`PrivateStaged` + `RequirePrivate` + `inject_wrapper_cleanup_error("sub")`):**
     - Fails with `FailureDisposition::PublishedCleanupFailed`; preserves `published_roots == 1`, `visible_completed >= 2`, and published bytes `sub/file.txt == "published-bytes"`.

### Row 4 · Paired reader & writer, repeated snapshots, legal pauses (`PartsV7`), and fresh-process resume

- **Verdict:** **PASS** (1 non-blocking partiality-on-error gap `G-N2` in `diff-dirs`).
- **Adversarial cases verified:**
  1. **Paired reader & writer (`collect_observed_summary: true`) under focused manifest (`docs -> Focused([endpoint("a.txt")])` while receiver also has `docs/local.txt`):**
     - Both reader and writer report `observed.scoped == true`, `observed.is_clean() == false`, and exact `comparator == Some(ComparisonRecipe::stat_key().identity())`.
     - Mixed recipe policy (`stat_key` + `exact_bytes`) withholds single identity (`observed.comparator == None`).
  2. **Repeated `report_snapshot()` calls on live materialized lazy parent (`route` via `CreateRouteIfNeeded`) before `Step::Finish`:**
     - Two consecutive `report_snapshot()` calls AND terminal `into_report()` all agree: `lazy_ancestors_materialized == 1`, `materialized_lazy_ancestors == ["route"]`, equal `directories_created` (no consumption, no double-counting).
  3. **Immediate finish-error settlement across repeated snapshots:**
     - Immediately after wrapper cleanup failure on `sub`, two consecutive `report_snapshot()` calls and terminal `into_report()` all agree on `LaneOutcome::Failed`, `visible_completed`, and `published_roots == 1`.
  4. **Legal `PartsV7` pauses across multiple cuts (`cut_after = 1..6`) + changed-policy rejection:**
     - Every resumed run preserves `observed.scoped == true` and `is_clean() == false` (pausing never upgrades coverage or hides `a_focused/local_unseen.txt`).
     - Changing `DirectoryInput`, `ObservationPolicy`, `EffectPolicy`, or `policy_identity` is rejected before touching disk (`CheckpointError::PolicyMismatch`).
  5. **Standalone examples:**
     - `examples/correspondence`: `cargo run` exit `0` + `13 passed, 0 failed`.
     - `examples/reconcile` (`tests/process.rs`): `8 passed, 0 failed` (fresh-process pause/resume, hard step budget, busy pinned region cursor supersession, caller-prune survival, v5/v6 rejection, mutated `observation_policy` rejection pre-mutation).
- **Non-blocking gap `G-N2` (`transfer/sync/src/stream/mod.rs:1278-1318`):** When a lane fails *inside* a focused directory before `Step::Finish`, `Step::Cleanup` pops the frame without folding `focused_scope` into `summary.scoped`, yielding `state = ScanState::Failed`, `scoped = false`, `is_clean() = false`. Because `state` is `Failed`, it never falsely claims clean, but folding `focused_scope` on `Step::Group` or `Step::Cleanup` would keep `scoped` consistent on error paths.

### Row 5 · Disabled, unavailable (`--no-default-features`), and enabled sharing through `jw`

- **Verdict:** **FAIL (Blocking Defect `G-B1`) on `--no-default-features` `jw`; PASS on default-build `jw` and `diff-dirs` library.**
- **Default-build `jw` (`file-comparison` enabled) verified live with `strace -f -e trace=ioctl` on Btrfs:**
  - Fixture: `cache/indep.bin` (64 KiB random independent copy, distinct inodes `417366516` vs `417366517`, `nlink=1`) + `cache/hlink.bin` (64 KiB random hardlink, shared inode `417366518`, `nlink=2`).
  - **Disabled (default, no `--sharing`):** `FS_IOC_FIEMAP` ioctls = **`0`**; JSON `status = "complete"`, `sharing` field omitted (`None`).
  - **Enabled Run 1 (`--sharing ensure-private-shared`):** `FS_IOC_FIEMAP` ioctls = **`7`**; `observation_probes = 2`, `observed_fully_shared_files = 1 (65536B)`, `observed_not_fully_shared_files = 1 (unshared: 65536B)`, `observed_same_inode_files = 1`, `privacy_renewals_installed = 1`, `sharing_renewals_installed = 1`, `sharing_repairs_verified = 2`, `sharing_verification_unmet = 0`, `repair_verification_probes = 2`. After run: `indep.bin` reflinked to private inode `417377508` (`nlink=1`); `hlink.bin` privatized to distinct inode `417377507` (`nlink=1`, donor `nlink=1`).
  - **Enabled Run 2 (`--sharing ensure-private-shared`):** `FS_IOC_FIEMAP` ioctls = **`4`** (observation only); `observed_fully_shared_files = 2 (131072B)`, `privacy_renewals_attempted = 0`, `sharing_renewals_attempted = 0`, `repair_verification_probes = 0`.
  - Best-effort vs strict + `InstalledVerificationUnmet` also verified in `jj-waltz --test reseed` (`55 passed`).
- **Blocking Defect `G-B1` on `--no-default-features` `jw` (`jj-waltz/refill/engine/src/engine/command.rs`):**
  - **Reproduction (Case A):** JJ-only repo (`jj git init --no-colocate`), donor at Commit B (`tracked.txt = "v2-NEW-TRACKED-FROM-DONOR"`), `worker_a` at Commit A (`tracked.txt = "v1-old-tracked"`, `@ = 4ecad274`). Command:
    `jw reseed worker_a --from repo2 --copy-ignored cache --allow-unbookmarked --sharing ensure-private-shared --format json`
    - **Before:** `worker_a/tracked.txt = "v1-old-tracked"`, `@ = 4ecad274 (parent bc6813f1)`.
    - **After:** Exit code `1` at `phase: "ordinary"`, **but** `worker_a/tracked.txt` was overwritten to **`"v2-NEW-TRACKED-FROM-DONOR"`**, `native.state == "established"` (`files_reflinked: 2`, `source_state_adopted: true`), and `@` was reparented to **`d6ff9c99 (parent 1cde3313)`**!
  - **Reproduction (Case B):** Same repo, `worker_b` at Commit A, with `--no-copy-ignored --sharing ensure-private-shared`:
    - **After:** Exit code **`0`**, JSON `"status": "complete"`, `"sharing": "ensure-private-shared"`, `"ordinary": {"state": "disabled"}`, `worker_b/tracked.txt = "v2-NEW-TRACKED-FROM-DONOR"`.
  - **Reproduction (Case C):** `--dry-run` (without `--inspect`) + `--sharing ensure-private-shared` exited **`0`** (`PLANNED`).
  - **Root cause:** `validate_sharing_policy` is only called in `JwOrdinaryEffect::select` (`transfer/workspace/src/streaming.rs:663`), never in `ResolvedCommand::resolve` or `execute_handoff` before `Phase::Source`/`Phase::Preserve`/`native::establish_batch`.

---

## Exact Test Suite Totals (`--offline --locked`)

| Suite / Command | Passed | Failed | Skipped / Ignored | Unrun | Notes |
|---|---:|---:|---:|---:|---|
| `diff-dirs` backend-off targeted (`-p diff-dirs-{tree-observe,tree-inspect,tree-compare,tree-api,transfer-sync,app-cli}`) | **231** | 0 | 0 | 0 | `diff-dirs-tree-inspect features=[]` |
| `diff-dirs` backend-on + parallel (`--all-features`, same 6 packages) | **280** | 0 | 0 | 0 | Includes `file-comparison`, `parallel`, `phase-diagnostics` |
| `examples/correspondence` (`cargo run` + `cargo test`) | **13** | 0 | 0 | 0 | `cargo run` exit `0` |
| `examples/reconcile` (`cargo test`) | **8** | 0 | 0 | 0 | Fresh-process `PartsV7` tests |
| `diff-dirs` serial workspace (`umask 077`, `cargo nextest run --workspace --all-features --no-fail-fast -j 1`) | **354** | **3** | 0 | 0 | All 3 are pre-existing baseline failures (0 candidate regressions; all 45 new Wave 1–3 tests pass under `077`) |
| `diff-dirs` serial `umask 022` rerun of the 3 workspace failures | **1** | **2** | 354 | 0 | `annealing1_p2b_lazy_ancestor...` passes under `022`; 2 tooling baseline failures persist |
| `diff-dirs-transfer-sync` serial (`umask 022`, `--all-features`, `-j 1`) | **151** | 0 | 0 | 0 | 100% pass under `umask 022` |
| `jj-waltz-transfer-workspace` (default, `file-comparison` on) | **59** | 0 | 0 | 0 | Adapter sharing & routing suites |
| `jj-waltz-transfer-workspace` (`--no-default-features`) | **56** | 0 | 0 | 0 | Pre-mutation refusal holds at adapter boundary |
| `jj-waltz-refill-engine --lib` | **24** | 0 | 0 | 0 | Includes `NativeGuard` aliased-inode tests |
| `jj-waltz --bin jw --test reseed` (default, `file-comparison` on) | **117** | 0 | 0 | 0 | 62 unit (`--bin jw`) + 55 integration (`--test reseed`) |
| `jj-waltz --no-default-features --test reseed reseed_without_file_comparison_rejects_sharing_before_mutation` | **1** | 0 | 0 | 53 filtered | Passes only because fixture has no tracked delta (see `G-B1`) |
| `jj-waltz-refill-engine --test command` | **22** | **1** | 1 ignored | 0 | Pre-existing baseline failure at `command.rs:414` (called from `:475`) |

### Baseline Failure Attribution (Explicitly Separated from Candidate)

1. `diff-dirs-perf-operation::phase_rows::diagnosed_instrument_emits_valid_schema_two_rows` — fails under both `077` and `022` (`events_recorded == 0`); pre-existing since `cf5dadf5` (see [`workspace0.gpt63a.md`](../overnight-review/workspace0.gpt63a.md)).
2. `diff-dirs-perf-runner::retirement::supported_tree_and_cli_are_native_and_historical_csv_still_reports` — fails under both `077` and `022` (`perf/experiments/routes/run-jw.py`); pre-existing since `f0c6a150`.
3. `diff-dirs-transfer-sync::streaming_sync::annealing1_p2b_lazy_ancestor_under_readonly_parent_relaxes_lazily_and_restores_with_zero_cost_when_unmatched` — fails under `umask 077` (`4 vs 2` `directory_permissions_set`), **passes** under `umask 022`; pre-existing mask-sensitive assertion documented in [`workspace0.gpt63a.md`](../overnight-review/workspace0.gpt63a.md).
4. `jj-waltz-refill-engine::command::preview_is_planned_and_read_only_including_prepare_and_pending_assertion` — panics at `refill/engine/tests/command.rs:414` (from line `475`, `bytes_under(&f.temp.path().join("config"))` when `config/` does not exist); pre-existing from embedded-jj migration (`8d6f5397`/`f390bc0c`).

No host-lock contention occurred during the serial workspace run.

---

## Per-Promise Correctness Recommendations (Joint Decision Input)

| Promise and affected caller | Control → candidate evidence | Cost / risk note (correctness view) | Remaining limit | Recommendation |
|---|---|---|---|---|
| Retained executable & xattr aliased-inode refusal (`reconcile_listed`, `SyncStream`, `jw` native refresh) | Linked donor/sibling/outside names left `0644` (and xattrs intact); incomplete coverage blocks JW adoption; earlier valid correction credited; no-op hardlinks succeed with 0 writes | Zero writes on no-op; reuses prepared target metadata | Stable non-hostile tree assumption (no race defense against concurrent `link(2)` mid-op) | **default** |
| Route-only traversal (`traverse_dir`, `create_route_if_needed`) & `KeepDir` xattr preview (`diff-dirs`, `jw` ordinary search) | Unselected root and `pkg/` retain `user.review=keep` on `**/cache` no-match and match; missing routes do not materialize on no-match | Minor non-blocking `JwOrdinaryEffect` `planned`/`applications` overcount on unmatched absent route (`G-N3`) | Fix `G-N3` accounting if strict telemetry parity is needed | **default** |
| Combined `route_only` + `endpoint` rejection & narrowed collapse guard (`diff-dirs`) | Conflicting duplicates rejected in both orders (preview + exec); narrowed collapse refused pre-mutation; unrestricted `PhysicalSubtree` collapse succeeds | Non-blocking preview discrepancy: `SelectionBuilder::preview` still emits `PlannedAction::Collapse` on narrowed manifest (`G-N1`) | Enforce `allows_unrestricted_subtree_collapse` inside `SelectionBuilder::collapse` for preview/exec parity | **default** (follow up `G-N1`) |
| `DirectReplace` early donor open (`diff-dirs`, `jw`) | Unreadable `0000` donor preserves old inode and bytes (`PreRetirement`, `FailureSide::Donor`); late live Btrfs `+C` clone accurately reports `RetiredUnfilled` with 0 partial residue | Single donor open reused for clone/copy/fallback | Late post-unlink clone/copy/xattr failure can still retire old name (`RetiredUnfilled`); non-Linux path-only clone cannot reuse open handle | **default** |
| `Collapse` pre-staging & incremental removal with `0550` restoration (`diff-dirs`, `jw`) | Live Btrfs `+C` clone fails pre-retirement leaving target subtree intact; 2nd-file removal failure credits 1st removal, restores `0550`, leaves 0 stage residue | Staging cost is local to directory-to-leaf collapses | Post-removal rename failure still leaves `RetiredUnfilled` (honestly reported, 0 residue) | **default** |
| `AtomicStagedReplace` (`diff-dirs`, `jw`) | Preserves old inode and bytes on live Btrfs `+C` clone and strict pre-publish verification failure (`PreRetirement`, 0 residue) | Per-file sibling staging overhead (refer to Reviewer H for pricing) | Requires parent directory writability for sibling slot | **opt-in** |
| Unified observation reporting, snapshots & forward-only `PartsV7` (`diff-dirs`, `examples/reconcile`) | Paired reader/writer fold `scoped = true`; mixed recipes withhold comparator; repeated snapshots agree on finish errors and lazy-parent credit without double-counting; all `PartsV7` cuts preserve partiality and reject policy/input drift | Non-blocking `Step::Cleanup` omits `scoped = true` on failed focused dir (`G-N2`, never claims clean) | Forward-only `PartsV7` intentionally rejects v5/v6 without migration | **default** (follow up `G-N2`) |
| Opt-in sharing observation, `BestEffortShared`, and strict `EnsureShared` (`diff-dirs`, `jw` default build) | Default `jw` `strace` confirms 0 FIEMAP ioctls when disabled, 7 on Run 1 (`ensure-private-shared`), 4 on Run 2 (0 repeat writes, 0 verify probes); separates hardlink vs independent copy and best-effort vs strict | Opt-in only; zero probes when disabled | Inline/compressed extents stay `Unknown` under conservative FIEMAP | **opt-in** |
| Unavailable-backend (`--no-default-features`) sharing refusal in `jw` CLI (`jj-waltz`) | Adapter (`jj-waltz-transfer-workspace`) refuses pre-mutation, **but `jw reseed` mutates tracked files/jj state before failing (`G-B1` Case A) and exits `0` with `--no-copy-ignored` (`G-B1` Case B)** | Blocking correctness defect for `--no-default-features` builds | Must add pre-resolution/pre-mutation `pair_sharing_backend_available()` check in `ResolvedCommand::resolve` (+ regression test with tracked delta and `--no-copy-ignored`) | **revise** (before claiming unavailable-build pre-mutation refusal) |

## Smallest Remaining Decision

1. **Must-fix before accepting the unavailable-build refusal claim:** Fix `G-B1` in `jj-waltz/refill/engine/src/engine/command.rs` (`ResolvedCommand::resolve`) so any non-`None` `request.sharing` rejects immediately when `!diff_dirs_sync::pair_sharing_backend_available()` (before `preview()`, `Phase::Source`, `Phase::Preserve`, `native::establish_batch`, and regardless of whether `--copy-ignored` patterns are empty), and add a `--no-default-features` regression test with a real tracked commit delta plus `--no-copy-ignored`.
2. **Optional small follow-ups (non-blocking):** Mirror `allows_unrestricted_subtree_collapse` in `SelectionBuilder::collapse` (`G-N1`), preserve `summary.scoped = true` when failing inside a focused dir (`G-N2`), and defer `JwOrdinaryEffect` `planned`/`applications` credit for `CreateRouteIfNeeded` (`G-N3`).
