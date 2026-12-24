---
type: Specification
title: diff-dirs-transfer-sync
description: Streaming Walker-driven filesystem synchronization, slot-bound EffectPolicy, explicit copy/publication/replacement/sharing policies, listed manifest execution, and forward-only PartsV7 quiescent continuation.
resource: /transfer/sync/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-18 }
updated: { by: "model:google/gemini-4-neon#high", at: 2026-12-24 }
sources:
  - resource: "agy://425bb18e-e3ea-4340-a9d2-4ee926570865"
    title: Updated SharingPolicy (EnsurePrivateInode, atomic select_equal_file_sharing, VerifyRepairedShared), experimental-continuation feature gate and fallible pause, and v1.0 tightened surface
  - resource: "agy://66eb7505-c2bd-4d06-ba5f-1c7a4cc04845"
    title: "Wave 4 coordinator integration and maintained crate contract sync on diff-dirs 9344c7a3."
  - resource: "agy://0206d7f1-fa76-41cf-8d41-a9eab7113b8a"
    title: "Synced transfer/sync README with verified Wave 1–4 behavior (PartsV7, aliased-inode guards, route-only traversal, DirectReplace/Collapse safety, and SharingPolicy)."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    title: "Wave 4 joint correctness/performance decision and verified contract recommendations."
  - resource: "agy://8df9e1dc-f0a0-409f-ae4c-84a2368c8e28"
    title: Documented truthful stream publication receipts, facade Report parity, and listed AbsentOnly vs. ReplaceLeaf publication boundary
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: Updated crate specification for 0.13.0 SyncStream, EffectPolicy, SelectionBuilder::preview, QuiescentSync (PartsV6), facade helpers, and Walker-backed reconcile_listed
  - resource: "opencode://ses_e5009bd83ffehhoGoyVjYkbBmu"
    title: Established finite per-entry comparison recipes and postcheck binding
  - resource: "opencode://ses_e74387c29ffep4tyaHAb72eQ86"
    title: Added listed-only retained executable metadata updates
  - resource: "opencode://ses_e744de129ffeJFNaoEhNajEXMV"
    title: Added RefreshOwned StatChecks heuristic and optional installation postcheck
  - resource: "opencode://ses_e9d314c29ffeboK450qrHM3qhF"
    title: Relocated synchronization and direct inspection/comparison crate ownership
  - resource: /transfer/sync/src/stream/mod.rs
    title: Unified SyncStream engine, WriteOperation, LaneMode, StreamLaneSpec, and ParallelLeafWorkers
  - resource: /transfer/sync/src/stream/policy.rs
    title: Slot-bound EffectPolicy, MirrorEffectPolicy, SelectionBuilder::preview, PublicationPolicy, ReplaceMode, SharingPolicy, and FailPolicy
  - resource: /transfer/sync/src/stream/checkpoint.rs
    title: Forward-only QuiescentSync and PartsV7 continuation
  - resource: /transfer/sync/src/facade.rs
    title: Convenience mirror, mirror_checked, mirror_in_pool, update, and clear entrypoints over SyncStream
  - resource: /transfer/sync/src/listed.rs
    title: Complete desired/owned manifest reconciliation (reconcile_listed)
  - resource: /README.md#unified-observation--streaming-execution-0130
    title: Governing 0.13.0 observation and streaming execution split
---

# diff-dirs-transfer-sync

Optional filesystem synchronization built directly on
[`diff-dirs-tree-compare`](/tree/compare/README.md)'s unified [`Walker`](/tree/compare/src/walker.rs)
and [`diff-dirs-tree-inspect`](/tree/inspect/README.md)'s neutral
[`ObservationPolicy`](/tree/inspect/src/observation.rs). The read-only inspection
and comparison crates never depend on this crate. Ordinary execution requires no
Rayon; feature `parallel` adds caller-pool leaf workers and pool facade helpers.

## Convenience entrypoints

For common single-target operations, the facade module wraps [`SyncStream`](src/stream/mod.rs):

```rust,no_run
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use diff_dirs_transfer_sync::{CopyPolicy, mirror, update};

let report = mirror("original", "target", CopyPolicy::Copy)?;
println!("copied {} files", report.completed.files_copied);

let updated = update("original", "other-target", CopyPolicy::ReflinkOrCopy)?;
println!("reflinked {} files", updated.completed.files_reflinked);
# Ok(()) }
```

Available facade functions:

- `mirror(original, target, copy_policy)` — mirror source into an existing real
  directory or validated absent target placement (parent must exist).
- `mirror_checked(original, target, copy_policy, check)` — mirror with a
  read-only `Check` guard.
- `mirror_in_pool` / `mirror_checked_in_pool` (feature `parallel`) — mirror
  using a caller-owned `rayon::ThreadPool` and `ParallelLimits`.
- `update(original, target, copy_policy)` — create/update source-present entries
  while preserving target-only subtrees.
- `clear(target, scope, check)` / `clear_with_policy(...)` — explicitly remove
  non-preserved contents inside an existing real target directory without
  requiring a donor root or removing the bound container itself.
- `seed_leaves(source, target, leaves, copy_policy, check)` — install a declared
  list of normal relative leaf paths (`ListedIntent::CreateAbsent`) without
  enumerating unlisted source directories.

Every regular file copy requires an explicit `CopyPolicy` (no silent default):

- `CopyPolicy::Copy` — ordinary byte copy, no CoW/reflink promise.
- `CopyPolicy::ReflinkRequired` — real clone or error; **never silently falls
  back**. Linux uses whole-file `FICLONE` on held descriptors; other platforms
  use `reflink-copy`.
- `CopyPolicy::ReflinkOrCopy` — reports actual `files_reflinked` vs.
  `files_copied`. `NotFound`, `PermissionDenied`, and `AlreadyExists` do not
  fall back.

Symlinks are native literal links, never followed or normalized. Symlink
metadata is not mirrored. Existing symlink roots are rejected by default.

## Streaming synchronization (`SyncStream` and `EffectPolicy`)

[`SyncStream<P, E>`](src/stream/mod.rs) drives a single `Walker` across one or
more receiver lanes — including mixed `LaneMode::ReadOnly` observers and
`LaneMode::Writer(ScopeOptions)` writers sharing the same donor directory
listings in one pass:

- **Zero queued future batches:** `peak_live_batches <= 1` and
  `peak_queued_prepared == 0`. Each `Step::Group` lowers live borrowed entries
  through a pure slot-bound [`EffectPolicy`](src/stream/policy.rs) into a sealed
  selection, applies immediate effects in place, and commits child descents to
  `Walker` before dropping the group.
- **Explicit write operations:** [`StreamLaneSpec`](src/stream/mod.rs) binds
  `WriteOperation::{Mirror, CreateOnly, Clear}` per writer lane so an absent or
  unselected side never silently becomes deletion authority (`StreamLaneSpec::writer`,
  `create_only`, `clear`, `read_only`).
- **Orthogonal publication and replacement policies:**
  - `PublicationPolicy::{VisibleDirect, PreferPrivate, RequirePrivate}` governs
    absent directory root creation independently of `CopyPolicy`. `VisibleDirect`
    (default) creates leaves with `O_CREAT | O_EXCL` and normal directories in
    place (finalizing genuinely read-only donor modes on postorder
    `Step::Finish`). `PreferPrivate` and `RequirePrivate` use two-tier private
    `0700` staging (Tier 1 sibling or Tier 2 wrapper) plus verified
    `renameat2(RENAME_NOREPLACE)`.
  - `ReplaceMode::{DirectReplace, AtomicStagedReplace}` governs changed leaf
    replacement. `DirectReplace` (default) opens the donor regular file before
    unlinking the existing target leaf so donor-open errors preserve the old
    inode and bytes (`FailureSide::Donor`, `FailureDisposition::PreRetirement`),
    while late post-unlink clone/copy failures report
    `FailureDisposition::RetiredUnfilled` with zero partial residue. Opt-in
    `AtomicStagedReplace` stages in a private sibling slot and renames
    atomically so late clone/copy or strict pre-publish verification failures
    preserve the old leaf untouched (`FailureDisposition::PreRetirement`).
  - `CreateMode::{Default, VisibleDirect, PrivateStaged, RequirePrivate}` allows
    per-directory overrides inside `EffectPolicy`.
  - `SharingPolicy::{Disabled, EnsurePrivateInode, BestEffortShared, VerifyRepairedShared}` (default
    `Disabled`: zero `FIEMAP` ioctls and zero heap allocations) opts into
    equal-file inode-privacy and pairwise Btrfs extent-sharing observation and
    repair on `Comparison::Equal` regular files (newly created, mismatched, or
    type-changing files follow the ordinary writer path), recording structured
    [`SharingAccounting`](src/stream/policy.rs) (`observation_probes`,
    verdict/unknown breakdowns, privacy vs. sharing renewals, and post-repair
    verification counts). Custom `EffectPolicy` selectors bind equal-file
    sharing atomically through `SelectionBuilder::select_equal_file_sharing`
    (there is no two-step `decide_equal_file_sharing` binding API).
    - `EnsurePrivateInode` performs pure-metadata, zero-`FIEMAP` inode-privacy
      inspection and repair on Unix under any `CopyPolicy` without requiring
      `file-comparison`; it is refused pre-mutation on non-Unix targets where
      inode-privacy evidence is unavailable (`inode_privacy_backend_available()`).
    - `BestEffortShared` probes equal-length files and attempts
      `CopyPolicy::ReflinkRequired` renewals without post-repair re-probing
      (`sharing_repairs_verified == 0`).
    - `VerifyRepairedShared` re-probes ONLY repaired pairs via
      `probe_pair_sharing_verify_repaired` — running a fresh target
      `FIEMAP_FLAG_SYNC` probe compared against the directory group's cached
      `Ready` donor extent map while the donor `ObjectStamp` holds under the
      stable-layout assumption (callers needing an uncached two-sided probe
      should call `probe_pair_sharing_fresh`) — before crediting
      `sharing_repairs_verified`, failing explicitly on unmet verification
      obligations. Pre-mutation `validate_sharing_policy` /
      `pair_sharing_backend_available()` reject active extent-sharing policies
      when the `file-comparison` backend is absent or `CopyPolicy` is not
      `ReflinkRequired`.
- **Conditional routing, transitions, failure provenance, and failure policies:**
  - `SelectionBuilder::traverse_dir` and `SelectionBuilder::create_route_if_needed`
    traverse or lazily materialize unselected routing-only ancestor directories
    without acquiring or modifying donor permissions or extended attributes
    (preserving unselected ancestor tags and enforcing `DeclaredRole::RouteOnly`
    boundaries). `SelectionBuilder::keep_dir` and `create_if_needed` manage
    explicit directory modes and opt-in `XattrSyncPolicy` on selected
    directories.
  - Directory↔leaf transitions (`Expand` and `Collapse`) run inside the same
    streaming state machine: `Expand` stages non-destructively; `Collapse`
    enforces unrestricted recursive subtree authority (refusing narrowed
    manifests in both preview and execution with `EffectErrorKind::Refused`),
    preflights the target subtree read-only via `Walker`, pre-stages the
    incoming leaf outside the doomed subtree before destructive removal,
    credits incremental removals, and restores `0550` directory modes on
    partial removal failure.
  - Failures distinguish `FailureSide::{Donor, Target}` and
    `FailureDisposition::{PreRetirement, RetiredUnfilled, PublishedCleanupFailed}`,
    preserving `published_roots` and visible progress when post-publication
    wrapper cleanup fails, and preserving `observed.scoped = true` across both
    `Step::Finish` and `Step::Cleanup` when failing inside a focused directory.
  - `FailPolicy::ContinueOtherLanes` (default) unwinds only the failed lane
    through `Step::Cleanup` while healthy peer lanes finish;
    `FailPolicy::SoftFailFast` invokes `walker.abort_all()` at step boundaries.
  - Optional `ParallelLeafWorkers` (feature `parallel`) executes disjoint
    sibling `CreateLeaf` writes across a bounded worker pool.
  - `Postcheck::Mtime` (via `ScopeOptions` or `EffectBinding::with_postcheck`)
    optionally verifies exact mtime read-back before publication; default is
    `Postcheck::None`.

  - **Tightened `1.0` public surface:** Configuration structs
    (`SyncStreamConfig`, `ScopeOptions`) are `#[non_exhaustive]` with
    `Default` + builder setters (e.g., `.with_copy_policy(...)`,
    `.with_publication(...)`, `.with_fail_policy(...)`, `.with_walker(...)`).
    Projected failure receipts (`IssueReceipt`) serialize primary and secondary
    paths losslessly across non-UTF-8 Unix bytes and Windows wide paths. The
    checked-in [v1.0 public API export inventory](/doc/api/v1-surface.txt)
    records the exact exports across all six library crates.

```rust,no_run
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use diff_dirs_tree_inspect::ObserveAll;
use diff_dirs_transfer_sync::{
    CopyPolicy, MirrorEffectPolicy, ScopeOptions, StreamLaneSpec, SyncStream, SyncStreamConfig,
};

let opts = ScopeOptions::default().with_copy_policy(CopyPolicy::Copy);

let stream = SyncStream::bind(
    ObserveAll::including_one_sided(),
    MirrorEffectPolicy::default(),
    "source",
    vec![
        StreamLaneSpec::writer("target-a", opts.clone()),
        StreamLaneSpec::read_only("observer-b"),
    ],
    SyncStreamConfig::default(),
)?;
let report = stream.run_to_completion()?;
println!("lanes: {}", report.lanes.len());
# Ok(()) }
```

### Read-only dry-run lowering (`SelectionBuilder::preview`)

[`SelectionBuilder::preview(lane, &effect_policy)`](src/stream/policy.rs) (and
[`SelectionBuilder::preview_with_options`](src/stream/policy.rs) when binding
`ScopeOptions`-level `XattrSyncPolicy` / `CopyPolicy`) runs the exact same
`EffectPolicy::select` lowering against an `EnrichableLane` without touching the
target filesystem, returning a [`LanePreview`](src/stream/policy.rs) containing
the validated `(entry_index, PlannedAction)` list, committed `PlannedDescent`s,
`SharingValidation`, and optional `SharingAccounting`. Preview enforces the same
`DeclaredRole::RouteOnly` and narrowed-manifest `Collapse` authority checks as
live `SyncStream` execution.

## Quiescent continuation (`QuiescentSync` and `PartsV7`)

**Feature gate:** `QuiescentSync`, `PartsV7`, `PauseStatus`, `CheckpointError`,
and their companion checkpoint types are gated behind the opt-in
**`experimental-continuation`** Cargo feature on `diff-dirs-transfer-sync` (not
enabled in default builds).

[`QuiescentSync`](src/stream/checkpoint.rs) wraps `SyncStream` for opt-in
cross-process continuation while imposing zero checkpoint overhead on in-process
`SyncStream` callers. See the [continuation reading guide](/doc/continuation/README.md)
and runnable [`examples/reconcile`](/examples/reconcile/README.md) consumer.

- **Forward-only `PartsV7` (`PARTS_V7_VERSION == 7`):** `PartsV7::validate()`
  and `QuiescentSync::resume(...)` require `version == 7`, rejecting `v3`/`v5`/`v6`
  checkpoints with `CheckpointError::UnsupportedVersion` and rejecting
  `DirectoryInput`, observation-recipe, `EffectPolicy` descriptor, or
  `policy_identity` drift before touching disk (`CheckpointError::PolicyMismatch`).
- **Quiescent-only boundaries:** Live metadata, `AcquisitionCell`s,
  `StreamScope`s, `AdmittedRoute`s, open file descriptors, `ExpandStage`s,
  `LazyAncestor` chains, `RemoveDir`s, and unfinalized `CreateDir`s never cross
  a checkpoint boundary, while accumulated partiality (`observed.scoped`,
  `caller_pruned_children`), `primary_effect_error`, and
  `materialized_lazy_ancestors` survive pause/resume intact.
  - `pause() -> Result<PauseStatus<P::Context>, CheckpointError>` validates that
    all bound roots are absolute (returning `Err(CheckpointError::InvalidState)`
    otherwise) and returns `Ok(PauseStatus::Paused(PartsV7))` at quiescent
    boundaries or `Ok(PauseStatus::BusyPinnedRegion)` with zero extra writes
    when a lane holds a pinned staging/removal/unfinalized region.
  - `drain_and_pause() -> Result<PartsV7<P::Context>, CheckpointError>` validates
    bound roots and settles active pinned regions through their closing
    `Step::Finish` before emitting `PartsV7`.
  - `resume(parts, ...)` validates `PartsV7`, checks policy/input compatibility,
    binds fresh policies, and re-admits all active-ancestry routes afresh in a
    new `Walker`.

## Complete desired and owned manifests (`reconcile_listed`)

[`reconcile_listed(source_session, desired, targets)`](src/listed.rs) reconciles
explicitly declared desired leaves (`PreparedLeafList::from_specs`) against
independently declared previously owned leaves (`OwnedLeafSet`) across ordered
`ListedTarget` lanes in one grouped call backed by `Walker`:

- `ListedIntent::CreateAbsent` — installs declared desired leaves only when the
  target coordinate is absent; ignores `OwnedLeafSet` and never replaces or
  removes occupied paths (used by `seed_leaves`).
- `ListedIntent::RenewOwned` — installs every desired leaf, permitting
  replacement of occupied supported leaves only at exact `OwnedLeafSet` paths,
  and retires obsolete exact owned leaves.
- `ListedIntent::RefreshOwned(StatChecks)` — retains compatible owned leaves
  that compare equal under the explicit `StatChecks` heuristic (regular files
  by selected metadata mask; symlinks by literal target), installing missing or
  changed desired leaves and retiring obsolete exact owned leaves. Equality
  never confers ownership.
- `RetainedAttributes::ManifestExecutable` opts into conforming Unix `0o111`
  executable bits in place on retained regular leaves that declared an exact
  executable expectation (`RetainedAttributes::Preserve` leaves them untouched).
  Before `chmod`, `conform_retained_executable` refuses any aliased target
  inode (`st_nlink > 1` or same `(dev, ino)` as the donor) with
  `EffectErrorKind::Refused` so unselected hardlinked aliases are never
  modified, while already-matching no-op hardlinks succeed with zero writes
  (same aliased-inode refusal applies to streaming `ConformXattrs`).
- A pure [`ListedGuard`](src/listed.rs) can inspect route and entry facts and
  refuse invalid candidates, without dropping obligations or widening authority.
- [`ListedReport`](src/listed.rs) returns independent per-lane `ListedOutcome`s
  and [`ManifestCoverage`](src/listed.rs) (`desired`, `installed`, `retained`,
  `owned_obsolete`, `owned_retired`, `complete`). Callers must require both a
  successful lane outcome and `coverage.complete == true` before adopting state.
- **Publication boundary (`AbsentOnly` vs. `ReplaceLeaf`):**
  - When publishing into an absent or freshly cleared destination (`CreateAbsent`,
    an absent desired leaf, or post-clear `Expand`/`Collapse`), `ListedScope::publish`
    uses the verified kernel non-overwriting atomic rename primitive
    (`renameat2(RENAME_NOREPLACE)` on Linux, `renameatx_np(RENAME_EXCL)` on macOS):
    an existing collider returns an invalid-publication failure without overwriting
    or modifying the collider's bytes.
  - Only when the OS or filesystem returns `Unsupported` for kernel no-replace
    rename does listed `AbsentOnly` publication fall back to the named stable-tree
    `symlink_metadata` absence check followed by `fs::rename` (this fallback relies
    explicitly on the caller-owned stable-tree contract below and does not claim
    kernel atomicity against concurrent external writers; strict private root
    publication under `PublicationPolicy::RequirePrivate` continues to refuse when
    kernel no-replace rename is unavailable).
  - For an occupied owned leaf (`ReplaceLeaf`), `ListedScope::publish` validates
    the admitted parent route and expected leaf kind before performing an atomic
    overwriting `fs::rename`.

## Safety boundary and verification

All synchronization APIs assume **caller-owned stable, nonhostile trees**:
no-follow route checks defend against accidental symlink traversal and
overlapping/nested roots, not adversarial concurrent mutation or mount-topology
sandboxing. Failed operations report honest partial progress and secondary
cleanup errors without claiming rollback or transactional crash durability.

Tests live in [`streaming_sync.rs`](tests/streaming_sync.rs),
[`facade_and_semantics.rs`](tests/facade_and_semantics.rs), and
[`listed.rs`](tests/listed.rs).
