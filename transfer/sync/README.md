---
type: Specification
title: diff-dirs-transfer-sync
description: Streaming Walker-driven filesystem synchronization, slot-bound EffectPolicy, explicit copy/publication policies, listed manifest execution, and forward-only PartsV6 quiescent continuation.
resource: /transfer/sync/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-18 }
updated: { by: "model:google/gemini-4-carbon#high", at: 2026-12-15 }
sources:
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
    title: Slot-bound EffectPolicy, MirrorEffectPolicy, SelectionBuilder::preview, PublicationPolicy, ReplaceMode, and FailPolicy
  - resource: /transfer/sync/src/stream/checkpoint.rs
    title: Forward-only QuiescentSync and PartsV6 continuation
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
    replacement (`DirectReplace` default; `AtomicStagedReplace` stages in a
    private sibling slot and renames atomically so preparation failure leaves
    the old leaf untouched).
  - `CreateMode::{Default, VisibleDirect, PrivateStaged, RequirePrivate}` allows
    per-directory overrides inside `EffectPolicy`.
- **Conditional routing, transitions, and failure policies:**
  - `PlannedAction::CreateIfNeeded` descends source-only directories lazily,
    materializing pending ancestor chains only when a descendant actually needs
    a namespace write and applying directory modes in postorder.
  - Directory↔leaf transitions (`Expand` and `Collapse`) run inside the same
    streaming state machine: `Expand` stages non-destructively; `Collapse`
    preflights the affected target subtree read-only via `Walker` before
    dismantling.
  - `FailPolicy::ContinueOtherLanes` (default) unwinds only the failed lane
    through `Step::Cleanup` while healthy peer lanes finish;
    `FailPolicy::SoftFailFast` invokes `walker.abort_all()` at step boundaries.
  - Optional `ParallelLeafWorkers` (feature `parallel`) executes disjoint
    sibling `CreateLeaf` writes across a bounded worker pool.
  - `Postcheck::Mtime` (via `ScopeOptions` or `EffectBinding::with_postcheck`)
    optionally verifies exact mtime read-back before publication; default is
    `Postcheck::None`.

```rust,no_run
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use diff_dirs_tree_compare::WalkerConfig;
use diff_dirs_tree_inspect::ObserveAll;
use diff_dirs_transfer_sync::{
    CopyPolicy, MirrorEffectPolicy, ScopeOptions, StreamLaneSpec, SyncStream, SyncStreamConfig,
};

let mut opts = ScopeOptions::default();
opts.copy_policy = CopyPolicy::Copy;

let stream = SyncStream::bind(
    ObserveAll::including_one_sided(),
    MirrorEffectPolicy::default(),
    "source",
    vec![
        StreamLaneSpec::writer("target-a", opts.clone()),
        StreamLaneSpec::read_only("observer-b"),
    ],
    WalkerConfig::default(),
    SyncStreamConfig::default(),
)?;
let report = stream.run_to_completion()?;
println!("lanes: {}", report.lanes.len());
# Ok(()) }
```

### Read-only dry-run lowering (`SelectionBuilder::preview`)

[`SelectionBuilder::preview(lane, &effect_policy)`](src/stream/policy.rs) runs
the exact same `EffectPolicy::prepare` lowering against an `EnrichableLane`
without touching the target filesystem, returning a [`LanePreview`](src/stream/policy.rs)
containing the validated `(entry_index, PlannedAction)` list and committed
`PlannedDescent`s. Callers can inspect planned work directly inside a custom
`Walker` loop without constructing a writer scope or mutating target paths.

## Quiescent continuation (`QuiescentSync` and `PartsV6`)

[`QuiescentSync`](src/stream/checkpoint.rs) wraps `SyncStream` for opt-in
cross-process continuation while imposing zero checkpoint overhead on in-process
`SyncStream` callers. See the [continuation reading guide](/doc/continuation/README.md)
and runnable [`examples/reconcile`](/examples/reconcile/README.md) consumer.

- **Forward-only `PartsV6` (`PARTS_V6_VERSION == 6`):** `PartsV6::validate()`
  and `QuiescentSync::resume(...)` require `version == 6` and reject any other
  version cleanly with `CheckpointError::UnsupportedVersion` (no legacy v3/v5
  migration code).
- **Quiescent-only boundaries:** Live metadata, `AcquisitionCell`s,
  `StreamScope`s, `AdmittedRoute`s, open file descriptors, `ExpandStage`s,
  `LazyAncestor` chains, `RemoveDir`s, and unfinalized `CreateDir`s never cross
  a checkpoint boundary.
  - `pause()` returns `PauseStatus::Paused(PartsV6)` at quiescent boundaries or
    `PauseStatus::BusyPinnedRegion` with zero extra writes when a lane holds a
    pinned staging/removal/unfinalized region.
  - `drain_and_pause()` settles active pinned regions through their closing
    `Step::Finish` before emitting `PartsV6`.
  - `resume(parts, ...)` validates `PartsV6`, binds fresh policies, and
    re-admits all active-ancestry routes afresh in a new `Walker`.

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
