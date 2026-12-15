---
type: CrateGuide
title: Immediate tree inspection
description: Neutral, sync-free directory observation, active-ancestry routes, acquisition demands, and comparison recipes.
resource: /tree/inspect/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-22 }
updated: { by: "model:google/gemini-4-carbon#high", at: 2026-12-15 }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: Updated crate guide for 0.13.0 ObservationPolicy, observe_group, AdmittedRoute, DirectoryInput, and recovered recipe_observation_tests
  - resource: "opencode://ses_e5009bd83ffehhoGoyVjYkbBmu"
    title: Completes finite selected comparisons, guarded declared scheduling, compact facts and bounded call-local source evidence
  - resource: "opencode://ses_e744de129ffeJFNaoEhNajEXMV"
    title: Implements reusable selected stat comparison and compatible desired-leaf comparison for owned refresh
  - resource: "opencode://ses_e7a2771c3ffez3sv1oPgD5gPH4"
    title: Reviews and promotes the shared selection, contextual inspection and finite acquisition foundation while preserving traversal/executor handoff boundaries
  - resource: "opencode://ses_e7eb22fb2ffeH5O20EZV5nW4B5"
    title: Implemented and verified source-once inspection, original shared error causes, and already-admitted inspection without root-policy replay
  - resource: "opencode://ses_e9d314c29ffeboK450qrHM3qhF"
    title: Updated facade navigation after the final workspace relocation
  - resource: "opencode://ses_e9d737832ffeiy0f6OibOWOKSp"
    title: Extracted immediate inspection and added boundary verification
  - resource: "opencode://ses_e9d3bf383ffeIFJ9ghJT4v2a4w"
    title: Separated physical observation from inspection demands, preserving error causes and early-admission coverage
  - resource: /tree/inspect/src/observation.rs
    title: Neutral ObservationPolicy, observe_group, DirectoryInput, ObservedGroup, ObservedLane, and EnrichableLane
  - resource: /tree/inspect/src/epoch.rs
    title: Active-ancestry AdmittedRoute and on-demand RouteValidator
  - resource: /tree/inspect/src/recipe.rs
    title: Immutable ComparisonRecipe, strict semantic identity, RecipeComparator, and RecipeTerminal
  - resource: /tree/inspect/src/selection.rs
    title: Neutral leaf kind, expectation, manifest, and shape types
  - resource: /README.md#unified-observation--streaming-execution-0130
    title: Governing 0.13.0 observation and streaming execution split
---

# Immediate tree inspection

`diff-dirs-tree-inspect` owns neutral, sync-free immediate directory observation,
staged demand-driven acquisition, active-ancestry route validation, and finite
comparison recipes. It has zero dependency on `transfer/sync` or mutation types
and performs no recursive traversal or filesystem writes.

`DirDiff`, immediate counts, read-only `Check`/`Scope` adapters, and inspection
`Error`s share this owner. [Observation](../observe/README.md) owns directory
listings, early physical hints, platform backends, and explicit no-follow file
and layout primitives. [Comparison](../compare/README.md) owns the unified
pull-based [`Walker`](../compare/src/walker.rs) recursion engine.

## Neutral `ObservationPolicy` and `observe_group`

[`ObservationPolicy`](src/observation.rs) separates observation from effect
planning across four pure hooks:

1. `bind_root(RootBinding)` — explicit per-lane root admission before any
   directory listing, returning `RootAdmission::Enter { context, sides }` or
   `RootAdmission::Prune`.
2. `names(ctx, parent, name, SidePresence, EarlyHints)` — pre-stat admission on
   borrowed `&Path` and `&OsStr` (`NameAdmission::Observe` or
   `NameAdmission::Prune`), issuing zero `lstat` calls and zero relative-path
   allocations for pruned entries.
3. `shape(ctx, ShapeInput)` — post-kind selection returning a `ShapeDecision`:
   `Assessment::Compare(ComparisonRecipe)` or `Assessment::Omit`, explicit
   `SideDemands`, and an optional `ChildDescent { sides, context }`.
4. `validate_lane(&ObservedLane)` — optional post-observation per-lane read-only
   validation hook (used by `Walk` to run `Check` callbacks in parallel outside
   prefetch locks).

[`ObserveAll`](src/observation.rs) provides a zero-boilerplate default policy
(`ObserveAll::paired_only()` or `ObserveAll::including_one_sided()`, configurable
via `.with_recipe(ComparisonRecipe)`).

`observe_group` (and `observe_group_with_phases` when feature `phase-diagnostics`
is enabled) evaluates one immediate directory across all participating
`GroupLaneRequest`s:

- **Single shared donor listing:** Lists the donor directory at most once across
  all lanes with `sides.source == true`, accounting paired vs. opaque listings
  separately in [`ObservationCounters`](src/observation.rs).
- **One-sided isolation:** Lanes with `sides.target == false` issue zero target
  `readdir`, zero target `lstat`, and zero leaf comparisons.
- **Per-lane failure isolation:** A lane error returns in
  `GroupObservation::failed_lanes` (`GroupLaneFailure`) without poisoning healthy
  peer lanes.
- **Demand-masked views and late enrichment:** [`ObservedGroup`](src/observation.rs)
  holds call-local shared `AcquisitionCell`s. `ObservedLane` exposes strictly
  demand-masked `EntryView` / `SideView` projections with four-state
  `Available<T>` (`Present`, `Absent`, `NotRequested`, `Failed`) and
  `SourceObservation<T>` (`Observed`, `NotRequested` — never masquerading as
  `Absent`). Downstream layers can use [`EnrichableLane`](src/observation.rs)
  (`enrich_donor_link`, `enrich_donor_attributes`, `enrich_target_link`,
  `enrich_target_attributes`) on the live cells without leaking facts or errors
  into peer lanes.

## Unified `DirectoryInput` modes

`observe_group` supports four input modes through [`DirectoryInput`](src/observation.rs):

- `DirectoryInput::Physical` — physical union `readdir` on active sides.
- `DirectoryInput::DeclaredExact(BTreeMap<PathBuf, Vec<DeclaredEntry>>)` — direct
  no-follow lookups on declared basenames with zero `readdir` calls; entries with
  `source_requested == false` issue zero donor syscalls and expose
  `SourceObservation::NotRequested`.
- `DirectoryInput::TargetCensus` — complete target-only `readdir` with zero donor
  syscalls (`SourceObservation::NotRequested` on every slot).
- `DirectoryInput::Manifest(BTreeMap<PathBuf, DeclaredDirectory>)` — per-directory
  mix of `DeclaredDirectory::Exact` and `DeclaredDirectory::TargetCensus`.

## Active-ancestry routes and `SourceSession`

[`AdmittedRoute`](src/epoch.rs) and [`RouteValidator`](src/epoch.rs) maintain an
`O(depth)` active-ancestry stack of admitted no-follow directory routes under
explicit `RouteValidation` (`ScopeStable` vs. `RevalidateOnChild`). Routes are
call-local and never persist across process checkpoints.

[`SourceSession`](src/source.rs) provides bounded, opt-in cross-call retention of
successful donor listings and metadata (`SourceCacheLimits` defaults to 32 idle
batches / 8 MiB charged owned capacity; zero disables retention). Listing handles,
errors, and heavy file-comparison scratch never enter the retained cache.
`SourceSession::diagnostics()` attributes donor work across paired, opaque, and
declared paths.

## Comparison predicates and opt-in recipes

- `ComparisonRecipe::stat_key()` (default): regular files compare by
  `StatChecks::SIZE | StatChecks::MTIME`; symlinks always compare by literal
  target spelling. `StatComparator::new(StatChecks)` supports arbitrary masks
  (`size`, `mtime`, `mode` — Unix `0o7777` or non-Unix readonly); `StatKey` and
  `SizeAndLink` retain their public `Comparator` identities.
- `Comparison` distinguishes `Equal`, `Different`, `NotAssessed`,
  `Unsupported { code }`, and `Unresolved { code }`. Unsupported physical kinds
  (`Kind::Other`) report `Comparison::Unsupported` rather than silently comparing
  equal.
- The opt-in [selected comparison guide](comparison.md) documents
  `ComparisonRecipe` content/layout checks (`SampledHash`, `FullHash`,
  `ExactBytes`, `Direct`), `RecipeComparator`, `RecipeTerminal`, and the
  `file-comparison` feature backend.

## Features and boundaries

- `file-comparison`: enables content hashing (`xxhash-rust`), exact-byte
  comparison, and checked Linux Btrfs layout comparison. Without it, heavy
  recipes return `Comparison::Unsupported { code: BACKEND_UNAVAILABLE }` after
  cheap stat checks.
- `native-dirent`: forwards to `diff-dirs-tree-observe/native-dirent` (opt-in
  cached Linux `d_type`/inode hints; requires nightly `dirfd`).
- `parallel`: executes within-group slot evaluation on the current Rayon thread
  pool when `Execution::Parallel` is selected.
- `phase-diagnostics` / `phase-histograms`: enables explicit `PhaseRunRecorder`
  and `observe_group_with_phases` attribution.

The [`diff-dirs-tree-api` facade](../api/README.md) re-exports these public
types. Unit tests live in [`observation_tests.rs`](src/observation_tests.rs) and
[`recipe_observation_tests.rs`](src/recipe_observation_tests.rs), sharing only
the dependency-free fixture in [`tests/support/fixture.rs`](../../tests/support/fixture.rs).
