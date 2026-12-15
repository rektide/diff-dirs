---
type: ArchitectureStatement
title: Composable tree reconciliation
description: Delivered 0.13.0 RFC1 architecture (ObservationPolicy, lending pull Walker with Frontier prefetch, active-ancestry AdmittedRoute, streaming SyncStream/EffectPolicy, two-tier PublicationPolicy, Walker-backed reconcile_listed, and quiescent PartsV6) after retiring all 8 legacy traversal and sync schedulers.
resource: /doc/architecture/README.md
status: maintained
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-20 }
updated: { by: "model:google/gemini-4-carbon#medium", at: "2026-12-15" }
sources:
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: "Operator approved RFC2 acceptance plan and integrated Waves 1–5 into diff-dirs 0.13.0."
  - resource: "agy://70799d95-ee96-4029-af2d-abbcd2916bed"
    title: "Completed Wave 5 API promotions (Walker::bind_peers, sparse slot-cursor correspondences_with), upgraded examples/correspondence, recorded Entry 11 20-tree benchmarks, and updated maintained architecture docs."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Accepted five-wave RFC2 build plan and binding refinements."
  - resource: /design/execution/correspondence-013-findings0.gem4cm.md
    title: "Wave 2 empirical friction, probe-ratio, and evidence-gated API promotion verdicts."
  - resource: /design/performance/cutover-log0.gem4nh.md
    title: "Entries 0–11 stream-guard release timing, allocator census, and 20-tree correspondence probe ledger."
  - resource: "opencode://ses_d91e561fcffexje7cNrE7ZXVJa"
    title: "Review the pre-Slice-4 and post-Slice-5 implementations and connect measured JW adoption to the provider architecture."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: Canonical RFC1 whole-replacement architecture specification (D1–D4, five-slice workplan, and locked operator decisions)
  - resource: /design/architecture/assessment-first-audit0.gem4nh.md
    title: Slices 2–3 code-grounded audit, prioritized code findings, exact 8-scheduler retirement status, and forward roadmap (Slices 4–5 & diffdir-tree-xattr)
  - resource: "opencode://ses_e7a2771c3ffez3sv1oPgD5gPH4"
    title: Commissions and reviews the joined delivery, promotes verified selection, frontier and contextual effect ownership, and tracks grouped and manifest integration
  - resource: /design/architecture/delivery0.gpt6ax.md
    title: Active execution account and architectural review boundaries
  - resource: /design/architecture/execution0.sol61x.md
    title: Verified shared selections, common validation, staged facts, resource ownership and v2 unit-context migration
  - resource: /design/architecture/execution1.sol61x.md
    title: Delivered contextual planning, partial frames, initial execution demand and generic v2 data
  - resource: /design/architecture/execution2.sol61x.md
    title: Delivered contextual production effects, shared physical kernel, route epochs and fresh-process application continuation
  - resource: /design/architecture/execution3.sol61x.md
    title: Delivered grouped opaque source sharing, bounded retained observations and truthful schema3 accounting
  - resource: /design/architecture/execution4.sol61x.md
    title: Delivered inspect-owned declared acquisition and exact manifest-bound production renewal
  - resource: /design/performance/selection0.sol61x.md
    title: Exact small predecessor/current ownership measurement, including increased transient allocation and larger caller-held semantic views
  - resource: /design/performance/cache-charge1.sol61x.md
    title: Corrected conservative cache-index charge, with matched actual requested-byte evidence
  - resource: "opencode://ses_e7a559acfffeNLFScKfuc7htqW"
    title: Connects the human-directed architectural integration assessment and its proposed next-build ownership changes to the maintained architecture
  - resource: /design/architecture/annealing0.gpt6ax.md
    title: Proposed interleaving of shared inputs, immutable selection, inherited region context, comparison composition and whole-command delivery
  - resource: "opencode://ses_e7eb31c84ffev4GUeYjdmZO7mY"
    title: Integrates the coordinated rebuild and connects the subsequent consumer-led architecture/performance reassessment and library improvement requests
  - resource: /doc/consumer/jj-waltz.md
    title: Actual JW adoption, demonstrated help and prospective execution-shape improvements
  - resource: "opencode://ses_e7ea319dfffeZci454IqpWo77c"
    title: Implements coordinated memberships, independent lane returns, owned continuation and borrowed per-call policies
  - resource: "opencode://ses_e7eb22fb2ffeH5O20EZV5nW4B5"
    title: Implements shared source acquisition, original shared errors and validated-plan lowering
  - resource: "opencode://ses_e7e8964e7ffe0nSda1UFEvX5PL"
    title: Implements production sync continuation, exact decision refresh and the runnable fresh-process transport consumer
  - resource: /examples/reconcile/README.md
    title: Delivered start/resume consumer and fresh-process verification boundaries
  - resource: /design/architecture/rebuild0.gpt6a.md
    title: Current commission, corrected checkpoint scope, implementation decisions and verified checkpoints
  - resource: /tree/compare/README.md
    title: Delivered coordinated APIs, partial frontier, controls and restoration contracts
  - resource: /tree/inspect/README.md
    title: Delivered source-once immediate inspection and already-admitted refresh seam
  - resource: /design/architecture/draft2.gpt6a.md
    title: Accepted domain-grouped crate decomposition and path-derived names; implementation authorized through extraction and relocation before coordinated comparison
  - resource: "opencode://ses_e9e45e9f4ffeZUWoZCK5VDjJvv"
    title: Connected coordinated comparison and the accepted domain-owned crate decomposition with path-derived package names to the maintained architecture
  - resource: /design/architecture/draft1.gpt6a.md
    title: Coordinated comparison refinement with shared source acquisition, per-destination assessment and deterministic grouped traversal
  - resource: "opencode://ses_ea82cf969ffeAXqmUxHChTJar2"
    title: Integrated reviewed evidence and comparison, then connected the parent's detailed post-flight architecture draft and selected resource-control direction
  - resource: /design/architecture/draft0.gpt6a.md
    title: Parent's extensive technical design, including runtime resource ownership and separate dirent tuning/pool tickets
  - resource: /design/architecture/comparison0.gpt61sxh.md
    revision: 269b81f2
    title: Authorized final comparison with the early architectural stakes
  - resource: /design/architecture/statement1.gpt61sxh.md
    revision: 269b81f2
    title: Separate proposed amended architecture, not a silent replacement of earlier evidence
  - resource: /design/execution/walk0.gpt61sxh.md
    revision: b49cfc59
    title: Delivered component-built effectful specimen and focused process/feature verification
  - resource: /design/native/colocation0.gpt61sxh.md
    revision: 9b4fc6ec
    title: Ten bounded native creation and CoW/colocation cases
  - resource: /design/native/graph0.gpt61sxh.md
    revision: 204653e6
    title: One existing-colocated sparse-reset transition preserving native identity and local data
  - resource: /design/native/graph1.gpt61sxh.md
    revision: 730e53b0
    title: Truthful full-source cache adoption changes tracked membership and can remove a retained local
  - resource: "opencode://ses_ea7e3beebffeSBW1V9Q77Gjweu"
    title: Synthesized the independently returned architecture accounts into a maintained statement, bounded native claims with returned evidence, and scoped mechanism research
  - resource: /design/roadmap/brief0.gpt6a.md
    title: Commissioned scope and human constraints
  - resource: /design/architecture/structure0.gpt6am.md
    revision: e4eeb968
    title: Shared immediate inspection, component ownership and recursive surfaces
  - resource: /design/architecture/contracts0.gpt61sxh.md
    revision: 037b124a
    title: Interface authority, generated satisfaction, completion and continuation contracts
  - resource: /design/architecture/scenarios0.gpt6am.md
    revision: b046bbfb
    title: Ordinary copying, archive-derived workspaces and generated assessment continuation
  - resource: /design/native/metadata0.gpt6am.md
    revision: 014db6e3
    title: Versioned native metadata creation evidence and sparse-empty Git-index limitation
  - resource: /README.md
    title: Governing delivered read-only comparison and visitor specification
  - resource: /transfer/sync/README.md
    title: Governing delivered synchronization and failure specification
  - resource: /examples/cursor/README.md
    title: Delivered assessment-only continuation and generated-output boundaries
  - resource: /design/execution/flow0.gpt6a.md
    title: Established information, control and byte-transfer flows
  - resource: /design/execution/state0.gpt6a.md
    title: Established observation, traversal, runtime and native-state lifetimes
extensions:
  ticket: diffdir-tree-coordinated
  related_work: [diffdir-tree, diffdir-tree-architecture-statement]
verification:
  method: Parent source review and integration of named implementation returns; runtime checks are attributed in the rebuild account; explicit document checks
  result: Delivered comparison and production continuation passed final reported workspace/process checks; current maintained documents passed link, anchor and provenance checks
---

# Composable tree reconciliation

Tree reconciliation composes **neutral physical observation, pure decisions, one
lending pull traversal engine and optional streaming filesystem effects**.

## Current architecture (`0.13.0` unified RFC1 engine)

Following [RFC1](/design/architecture/assessment-first-rfc1.gem4nh.md), **Slices 2
through 5A** are complete across `diff-dirs` (`0.13.0`). **All 8 legacy traversal
and sync schedulers have been retired and deleted** (`PolicyWalk`, `PlanWalk`,
`Coordinated`/`Parts` v3, `audit_with_visitor`, `SyncCursor`/`SyncParts` v5,
`Applier`/`RunScope`, `opaque.rs::LaneCall` / `opaque/cohort.rs`, and
`listed/runner.rs`), along with `Policy`, `Visitor`/`Action`,
`ObservationProfile::LegacyFull`, `DirectoryAdmission::RootGated`, and flat
`InspectionEpoch`. One unified observation, traversal, and streaming-sync engine
serves every provider crate, CLI, benchmark, and fresh-process example. See the
[cutover performance ledger](/design/performance/cutover-log0.gem4nh.md) (Entries
0–8) for release timing, allocator census, and `strace` evidence.

| Delivered `0.13.0` RFC1 component | Owner & current standing |
| --- | --- |
| Neutral `ObservationPolicy` & `observe_group` | Delivered in `tree/inspect` (`observation.rs`): zero dependency on `transfer/sync` or mutation types; explicit `bind_root`, borrowed `&OsStr` pre-stat `names()`, post-kind `shape()` (`ComparisonRecipe` + `SideDemands` + `default_descent`), post-observation `validate_lane()` hook (for parallel read-only checks), isolated `AcquisitionCell`s, top-level `Available`/`SourceObservation`/`Assessment` (zero shadowed names), and `DirectoryInput::{Physical, DeclaredExact, TargetCensus, Manifest}`. |
| Unified lending pull `Walker` + `Frontier` prefetch | Delivered in `tree/compare` (`walker.rs`, `walker_prefetch.rs`): single source-to-many DFS engine yielding 3-variant `Step::{Group, Finish, Cleanup}`, walker-owned generic `S`/`A` frame state, uncommitted `GroupVisit` drop (`peak_live_batches <= 1`, `peak_queued_prepared == 0`), zero-target-I/O `Sides::SOURCE_ONLY` descent, optional bounded `J`/`K` + demand-reserve read-only directory prefetch with divergence & target-mutation sealing, and optional `phase-diagnostics` attribution. Public `Walk`, `PoolWalk`, and `audit()`/`audit_scoped()` all run directly on `Walker`. |
| Active-ancestry `AdmittedRoute` stack | Delivered in `tree/inspect` (`epoch.rs`): parent-linked `AdmittedRoute` (`O(depth)` live routes, 1-component entry check), `RouteValidation::{ScopeStable, RevalidateOnChildMutation}`, and stateless `RouteValidator`. |
| Streaming `SyncStream`, `EffectPolicy` & `PublicationPolicy` | Delivered in `transfer/sync` (`stream/`, `facade.rs`): pure slot-bound `EffectPolicy` lowering (`SelectionBuilder` → `SealedLaneSelection`) with zero-alloc `Keep`, explicit `WriteRootBinding` + receiver identity checks, lazy child scope opening, cached `WriteAccess`, `PublicationPolicy::{VisibleDirect, PreferPrivate, RequirePrivate}` (Tier 1 `0700` sibling + Tier 2 `0700` wrapper + verified `renameat2(RENAME_NOREPLACE)` / `EEXIST`-safe staging), bounded parallel absent/private sibling leaf writes, `DirectReplace`/`AtomicStagedReplace`, `CreateIfNeeded`, non-destructive `Expand`, read-only `Walker`-preflight `Collapse`, `FailPolicy::{ContinueOtherLanes, SoftFailFast}`, and mandatory postorder `Cleanup`. Public `mirror()`, `mirror_checked()`, `mirror_in_pool()`, `update()`, `clear()`, and `clear_with_policy()` all run directly on `SyncStream`. |
| `Walker`-backed `reconcile_listed` & `seed_leaves` | Delivered in `transfer/sync` (`listed/`, `seed.rs`): zero dependency on legacy `InspectionEpoch`, `Action`, or `DeclaredSelection`; manifest execution runs on `Walker` via `DirectoryInput::Manifest` (`Exact` + `TargetCensus`), preserving `SourceObservation::NotRequested`, `ManifestCoverage`, `ListedIntent`, `ManifestExecutable`, `ListedGuard`, and typed `Error::Refused` preflight mapping. |
| Opt-in quiescent continuation (`PartsV6`) | Delivered in `transfer/sync` (`stream/checkpoint.rs`): `QuiescentSync` wrapper adding zero overhead to in-process `SyncStream`, `pause()` → `BusyPinnedRegion` inside pinned scopes (including relaxed/pending-mode paired directories), `drain_and_pause()`, chained `admit_child` route restoration, and strict forward-only `version == 6` resume exercised by `examples/reconcile` (see [continuation guide](/doc/continuation/README.md)). |

**Slice 5B landed in `~/src/jj-waltz` through `286a7e63`.** See the
[consumer account](/doc/consumer/jj-waltz.md#current-contextual-adoption)
for the actual ordinary, tracked and preview paths. The
[post-cutover review](/design/architecture/assessment-first-annealing1.gpt63a.md)
distinguishes successful integration from remaining gaps in checked collapse,
permission restoration and reporting. [Measured command costs](/perf/results/assessment-first-013/README.md)
show different outcomes for small and large ignored trees.

### Post-`0.13` RFC2 extensions (Waves 1–5 landed)

Following the accepted five-wave plan in [RFC2 acceptance](/design/architecture/rfc2-acceptance0.gem4ch.md),
all five waves have landed on `0.13.0` (verified in Entries 9–11 of the
[cutover performance ledger](/design/performance/cutover-log0.gem4nh.md)):

| Landed RFC2 capability | Owner & verified contract |
| --- | --- |
| Recovered `recipe_tests` invariants & `0.13` doc hygiene (Wave 1) | `tree/inspect/src/recipe_observation_tests.rs` restores actual-EOF probing, shrinking/changing `Unresolved`, disabled-backend `Unsupported`, sample-vs-full, and cross-lane isolation invariants directly onto `observe_group`; active crate READMEs and excluded examples (`cursor`, `walk`, `assessment-first`) are aligned with `0.13.0`. |
| Correspondence specimens & multi-round residual queries (Wave 2, upgraded in Wave 5) | [`examples/correspondence/`](/examples/correspondence/README.md) provides runnable **Pick Two** (dense carrier, sparse base-retiring reader, post-unplug `seed_leaves` supplement, decisive-unknown Round 2) and **Directory Linker** (peer census, immediate shadow detection, missing-member completeness distinction, contested-only `exact_bytes()` Round 2). Per [Wave 2 findings](/design/execution/correspondence-013-findings0.gem4cm.md), the 22-line `CoordFoldFrame` DFS stack stays in example code rather than core. |
| Per-admitting-target early admission & focused traversal (Wave 3) | `tree/inspect/src/observation.rs` sorts lightweight `observe::Entry` listings by borrowed name and evaluates `ObservationPolicy::names()` before cell/path construction (cutting `pruned-search` allocations by **-65.1%** and holding rejected-width slope to `0.00` inspect allocations per rejected sibling). `DeclaredRole::{Endpoint, RouteOnly}`, `FocusedEntry`, and `DeclaredDirectory::{Focused, PhysicalShallow, PhysicalSubtree}` separate routing prefixes from endpoint authority with nearest-mapped-ancestor inheritance and honest `Coverage::Partial` reporting. |
| Truthful internal publication receipts, `facade` `Report` parity & `listed` `AbsentOnly` (Wave 4) | `transfer/sync/src/stream/` lends live `SealedLaneSelection::planned_actions()` without a second vector, separates local/provisional/visible/aborted disposition (`local_completed == visible_completed + provisional_completed + unpublished_aborted`), credits shared lazy `CreateIfNeeded` ancestors once at the owning coordinate, restores full `facade::mirror`/`update` `Report` (`observed`, `planned`, `applied`, `policy`) parity at zero regression, and enforces kernel `atomic_noreplace_rename` (`RENAME_NOREPLACE`/`RENAME_EXCL`) on `listed` `AbsentOnly` publication with an explicit stable-tree fallback contract. |
| Peer-only `Walker::bind_peers` & sparse slot-cursor `correspondences_with` (Wave 5) | `Walker::bind_peers` / `bind_peers_with_config` bind peer unions with `source_root: None` (zero donor probes, `RootBinding::source == SourceObservation::NotRequested`, strict `!sides.source` enforcement at `bind_root` and `commit`/`try_commit`). `ObservedGroup::correspondences_with` and `GroupVisit::correspondences_with` merge lane cursors by private integer slot ID using lifetime-free reusable `CorrespondenceScratch` (preserving per-lane demand masks and missing-member semantics; `1.00` slot probes/member on `peer-dense-20`, `2.02` on `peer-sparse-20`, zero per-row allocations, zero regression on 2-tree suites). |

---

## Historical design archive (`diffdir-tree-coordinated`, retired in `0.13.0`)

The sections below preserve the historical `diffdir-tree-coordinated` design
context and research lineage (`Coordinated<C>`, `SyncCursor<C>`, `Policy`,
`Visitor`, and `InspectionEpoch`). All of those legacy runtime types were
**deleted in `0.13.0`** (Slice 5A); consult the `0.13.0` table above and
[RFC1](/design/architecture/assessment-first-rfc1.gem4nh.md) for current APIs.

Coordinated comparison shared one immediate source observation across destination
lanes while retaining each lane's decisions, traversal membership, errors and
coverage.

**A checkpoint saves partial traversal and decision state.** The root and active
ancestors normally remain unfinished. One lane can wait for a later sibling while
another is several levels deeper. Saving must retain those heads and return
obligations; finishing an individual I/O call does not finish its parent directory.
Opaque copy/removal operations keep their internal recursion private and complete
their runtime scopes before returning. Their in-flight progress is not checkpoint
state.

### Earlier implementation ledger and reading order

Work anchor: **`diffdir-tree-coordinated`**. Its child tickets record delivered
inspection, traversal, continuation, sync and process capabilities, final review
and documentation, and the separate workload-measurement follow-up.
The [earlier rebuild verification](/design/architecture/rebuild0.gpt6a.md#final-verification-and-remaining-work)
records its 217-test all-feature workspace run and 14-case process consumer.
The [active delivery](/design/architecture/delivery0.gpt6ax.md) tracks the subsequent
contextual/grouped implementation, native adoption and remaining manifest/cutover work.

| Capability | Owner and standing |
| --- | --- |
| Physical observation and full-fact visitors | Delivered in [observation](/tree/observe/README.md) and [inspection](/tree/inspect/README.md). |
| Shared selected state and contextual immediate inspection | Delivered foundation at 0.3: common semantic validation, typed context, explicit comparators, staged facts, compact names and caller-owned enumeration resources. [Checkpoint](/design/architecture/execution0.sol61x.md). |
| Shared-source immediate assessment | Delivered: source facts and physical errors are shared; unions, policy and error precedence remain per lane. |
| Paired and coordinated traversal | Delivered in [comparison](/tree/compare/README.md): paired walks plus the coordinated membership frontier. |
| Coordinated comparison continuation | Delivered: validated owned parts, partial heads, independent returns, control-token restoration and explicit runtime binding. |
| Ordinary production filesystem effects | Delivered in [sync](/transfer/sync/README.md): staging, replacement, copy policy, timestamps, recursive policy and joined failures. |
| Coordinated production sync and process transport | Delivered: [sync runtime](/transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy) and [fresh-process consumer](/examples/reconcile/README.md). |
| Grouped opaque execution and bounded source reuse | Delivered at 0.6, with independent lane effects and truthful schema3 deviation/retention. [Receipt](/design/architecture/execution3.sol61x.md). |
| Complete desired/owned manifest execution | Delivered at 0.7: Exact/TargetCensus inspection, independent EffectBinding, coupled native-owned renewal and explicit complete coverage. [Receipt](/design/architecture/execution4.sol61x.md). |
| Generated inputs and native workspace adapters | Wider research and bounded specimens, linked below; their standing is separate from the delivered comparison APIs. |

The [root specification](/README.md) and [sync specification](/transfer/sync/README.md)
own delivered behavior. For the design history, read:

1. [Draft 0](/design/architecture/draft0.gpt6a.md): broad post-research component,
   work, continuation and resource architecture.
2. [Draft 1](/design/architecture/draft1.gpt6a.md): coordinated source-to-many
   comparison and its projection, lifetime and failure obligations.
3. [Draft 2](/design/architecture/draft2.gpt6a.md): accepted crate extraction,
   already delivered. Its old stopping point scoped that extraction pass.
4. [Rebuild](/design/architecture/rebuild0.gpt6a.md): the current implementation
   commission, human corrections, selected composition and checkpoints.

The [earlier source-cohort study](/design/transfer/multi-target0.gpt61sxh.md)
examines independently progressing effectful destinations with detach/reobserve.
That is a different scheduler from this coordinated group's deliberate barrier.
The [research comparison](/design/architecture/comparison0.gpt61sxh.md) preserves
the broader findings without turning every proposal into a delivered feature.

Callers retain source stability, topology and concurrency responsibilities.
Continuation is a saved route through accepted decisions, not a fresh scan or an
effects recovery transaction.

## Components and ownership

The [jj-waltz consumer account](/doc/consumer/jj-waltz.md) feeds the current
architecture check-in: retain these owner boundaries while assessing lighter live
execution, repeated route/decision costs and source sharing in opaque work. The
consumer's actual N1 adoption and planned cohort remain distinct; these are
improvement requests rather than changes to the implemented contracts below.

The subsequent [architectural integration assessment](/design/architecture/annealing0.gpt6ax.md)
responds to the human's request to fold those requirements into present construction.
It proposes carrying accepted region judgments through both paired traversal and
opaque sync, and aligning comparison meaning, selected-state ownership and restore
validation before the next cohort integration hardens their interfaces. Its
[delivery sequence](/design/architecture/annealing0.gpt6ax.md#annealing-delivery)
joins those changes to JW's whole-command trajectory. The human has since
[commissioned execution](/design/architecture/delivery0.gpt6ax.md), with broader
upfront integration where that prevents substantial near-term rebuilding. The
delivery account distinguishes the active work from the implemented contracts below.

The first [provider implementation checkpoint](/design/architecture/execution0.sol61x.md)
now separates `DirectorySelection<C>` from runtime `PreparedDirectory<C>` facts.
Default full visitors run through the same finite acquisition engine as new
contextual policies. Groups, live plans and barriers share one immutable selected
body; inspection owns its semantic validator. The subsequent
[0.4 frontier checkpoint](/design/architecture/execution1.sol61x.md) carries typed
context through paired frames/memberships, publishes selected work independently
of diff, threads execution demand before publication and provides generic v2
transport with fresh-process comparison evidence. The
[0.5 runtime checkpoint](/design/architecture/execution2.sol61x.md) completes
contextual opaque effects and actual resumed application, using direct prepared
batches, shared policy-free primitives, call-local route epochs and one source
owner. The [0.6 checkpoint](/design/architecture/execution3.sol61x.md) adds actual
grouped opaque execution, bounded successful source retention and distinct
retention/deviation accounting with schema3 continuation. The
[0.7 declared checkpoint](/design/architecture/execution4.sol61x.md) completes
manifest renewal through inspect-owned actual lookup, exact sync-owned manifest
binding and the shared physical kernel. JW has adopted the contextual ordinary
cohort and retains ordered fail-fast application; both native routes and public
cutover are now delivered in JW0.11. Its [consumer account](/doc/consumer/jj-waltz.md)
links public integration evidence and the remaining bounded route comparison.
The [inspection guide](/tree/inspect/README.md#neutral-observationpolicy-and-observe_group)
owns the delivered API; the wider design also selects grouped opaque execution and
complete desired/owned manifest renewal, now available for native integration.

| Component | Contract and owner |
| --- | --- |
| Consumer binding | Caller selects roots, operation intent, logical coordinates and frozen parameters. Binding validates the required root/routing shape; a missing source root is not deletion authority. |
| Physical observer | `tree/observe` owns listing, cached hints, admitted no-follow metadata and literal links. Handles and platform details stay private. |
| Immediate inspector and assessment | `tree/inspect` owns name unions, demand acquisition, immutable facts, comparison and finalized visitor decisions. Shared inspection acquires source facts once for the current group. |
| Ordered driver | `tree/compare` owns paired and coordinated DFS, destination memberships, partial frames, accepted aggregates, controls and lane-local completion. |
| Optional executor | `transfer/sync` owns filesystem preparation, installation/removal, permission scopes and joined runtime work. It consumes selected work under its effect binding. |
| Completion reducer and output consumer | A reducer folds local/child results and can produce a logical value. The consumer separately owns delivery or selected installation of that value. |
| Optional continuation transport | Encodes and validates owned continuation data. It owns neither tree semantics nor live runtime resources. |
| Native adapter | JW owns repository/workspace identity, revision transitions, administrative metadata, command defaults and native finish obligations. These are not generic copy policy. |

```text
bindings + frozen policy → immediate inspection → finalized assessment
                                  ↑                     ↓
                           next admitted tip ← ordered driver
                                                    ↕
                                         optional selected execution
                                                    ↓
                                  child folding / finish / completion
                                                    ↓
                                         separate output delivery
```

These are semantic seams, not one mandatory trait per row. The core remains
read-only and independent of sync, JW and serialization. Ordinary copying needs
neither a repository adapter nor a codec. Ordinary comparison needs no executor.

### Measured selection ownership

The [bounded full-visitor receipt](/design/performance/selection0.sol61x.md) proves
eliminated deep decision-clone allocation and earlier clean fact release. It also
records higher total allocation events/transient requested-live peak and larger
caller-held semantic bodies. No-effect autoaccept and optional source retention
change lifetimes independently of Arc sharing. These measurements do not establish
lower RSS or native command latency. The reported cache-charge undercount is
[corrected](/design/performance/cache-charge1.sol61x.md) with a reviewed current-std
control/alignment envelope; other allocation and lifetime measurements are unchanged.

## Immediate inspection and decision authority

The shared local sequence is:

```text
list present sides → native-name union → early admission
→ complete admitted facts → baseline comparison and proposals
→ late selection → validate the whole immediate batch → publish
```

The contract preserves these distinctions:

- **Presence is factual.** Absent, present with unknown hints, observed unsupported
  kind and policy-excluded are not interchangeable. Preservation applies to the
  whole name pair/subtree; hiding source presence cannot manufacture target-only
  deletion authority. Hint access does not secretly fetch missing metadata.
- **Early means before additional child observation.** Enumeration can already
  supply facts. Mandatory structural-root observations can precede root steering.
  Admitted physical facts retain physical provenance; neither generated attributes
  nor a failed lookup can masquerade as real `Metadata`.
- **Decisions are pure; observation is read-only I/O.** Policy uses supplied facts
  and frozen inputs, without filesystem queries, native commands, effects,
  printing or invocation-order state. Calls may repeat or be discarded. A decision
  needing a prior accepted result waits for that result to become an input.
- **Baseline difference, selected work and coverage remain separate.** Retaining a
  different leaf does not make it equal; preserving a subtree does not inspect it.
  The physical default compares regular-file type/size/exact supported mtime and
  literal native symlink text. Directories are structural, never mtime fingerprints.
  Mode-only and stat-preserving byte changes remain outside that predicate.
- **Validation precedes effects and dependent child admission.** Immutable identity,
  legal actions, target routing and coupled replacements must agree. Container
  creation and descent are separate obligations; refusing an absent container
  cannot leave child writes authorized. Retained descendants can block a coupled
  directory-to-leaf replacement.

Current inspection fails in listing → early → admitted observation
(native-name/source-first) → late → validation order, publishing no partial
successful batch or comparison counts. This is a directory-local boundary, not
whole-tree preflight. Policy composition declares terminal decisions and revision
authority: early exclusion cannot be reopened late; current sync adapters run
before the caller's late visitor, which can revise their action choices. Legality
checking is not a universal non-overridable policy algebra.

## Progression, selected work and completion

**Exactly one component owns each recursive edge.** The shared inspector does not
force all jobs into the paired comparison walk:

| Composition | Recursive owner and result |
| --- | --- |
| Paired read-only comparison | Core descends finalized admitted paired directories; one-sided directories remain opaque units. Only baseline-divergent batches are yielded. |
| Coordinated comparison | One delivered frontier merges per-destination admitted paired children into edges carrying destination membership. Joined directory groups include clean outcomes and lane-local failures; one-sided regions remain opaque per destination. |
| Current sync | Paired walker owns matched-directory descent; sync recursively owns source-only copies, target-only removal and replacement interiors, using the same inspector/policy. |
| Coordinated sync | The comparison frontier owns paired edges; `SyncCursor` retains a destination-application barrier before advancing those edges. The production kernel owns each opaque one-sided/replacement interior. |
| Assessment continuation | Caller-built driver can select one-sided interiors and the directory side of collisions too. This assessment coverage does not split coupled mutation authority. |

Work carries its inputs, parameters, target and dependency position: before
children (such as container creation), within admitted children, or after children
(conditional removal, final permissions, generated/native finish work). Selection
is not execution. A broad subtree operation must enforce descendant decisions or
have explicit authority covering that whole region; opacity alone supplies none.

The driver commits logical progress in deterministic native-name DFS order.
Permitted independent inspection and pure assessment may run ahead; only ordered
acceptance changes public coverage and accumulators. Effect dependencies need not
serialize independent siblings, and parallel failure does not promise a serial
mutation prefix. Started work joins before a supported return/pause boundary.

Descendants stay sealed while unresolved parent work can replace or discard them.
Paired divergence seals and the coordinated current-group control window implement
the comparison boundaries. A broader generated-work
driver must also publish **selected work or explicit control/finish obligations
when baseline physical differences are empty**. Merely adding a generated action
would lose it in today's clean-plan dropping/yielding path. The existing silent
clean comparison projection remains valid and need not become a mutation API.

An **entity completion** closes its declared local/child/finish obligations and
carries a result plus coverage. Reduction can produce generated content or select
finish work; effectful obligations must settle, or be explicitly skipped with
incomplete coverage, before that entity is closed. Assessment completion means
neither target convergence nor output delivery. Observed, planned, completed and
policy results remain distinct; none is an effects ledger. A completion event is
not an exactly-once delivery receipt.

## Component-built continuation and pause

A cursor is the ordered driver's **state for future progress**, not its runtime.
The implemented `Coordinated::into_parts()` preserves partial ancestors, remaining
child suffixes, lane memberships, accepted local evidence and the open control
window. `prefix_summaries()` projects ancestor evidence without closing those
frames. `from_parts` validates data; `bind` reconstructs root facts and checks lent
policy descriptors. Accepted ancestors and root policy are not replayed.

For example, if A admits `a/` and `b/`, and B admits only `b/`, a pause under
`a/nested/` retains A's active return chain and B's root-level position waiting for
`b/`. A's return from `a/` folds only its own result. Both root traversals can
remain partial. Memberships encode the heads; `heads()` derives a diagnostic view
without introducing a second authoritative cursor.

| Owner | At a saved pause |
| --- | --- |
| Driver | Retain bindings, partial frames, remaining children, destination memberships, local and child aggregates, coverage and control position. |
| Decisions | Preserve selected work and its disposition when composing effects; accepted local work does not imply completed ancestor traversal. |
| Inspector | Finish/drop listing buffers, handles and transient facts. Retained names need ownership or retained backing storage; a closed dirent stream cannot be borrowed. |
| Executor/runtime | Join jobs and settle temporary preparation/permission scopes at the supported boundary. Open files, pools and live leases are not serialized as cursor data. |
| Codec/receiver | Validate representation, lossless native coordinates, bindings, invariants and component compatibility; rebind implementations/resources. Byte validity is not execution authority or filesystem relocation. |

Use **one attempted immediate-directory assessment** as the baseline assessment
budget unit, including clean, empty and failed attempts. Ready push/pop and pure
postorder completions can drain without another assessment. This is not a bound
on entries, syscalls, bytes, memory, events or latency. `Iterator::next()` yielding
only differences is not such a step: it may traverse arbitrarily much clean work.

For effects, save between returned opaque operations. A source-only subtree copy,
removal or replacement can perform substantial recursive work in one call. Closing
its staging/permission scopes permits a pause; it does **not** close the partial
ancestor frames. Do not serialize that operation's internal recursion, copied-file
history or byte offsets.

The implemented `SyncCursor` holds a directory group's control window
while each destination's local application is accepted or terminated. Exact
metadata-free decisions survive a pause; ephemeral plans do not. On restoration,
only unstarted applications are refreshed together and checked against those
decisions. Returned failures end their lane rather than introducing in-flight
recovery or a retry log. Healthy lanes retain their heads and can continue.

`SyncRuntime` owns the appliers and lends their composed policy per call. Separate
`SyncParts` stores decisions and application dispositions, while full plans are an
expendable runtime cache. `settle()` drains ready pure returns without inspecting
the next group; `drive` counts groups and application requests separately. The
[production example](/examples/reconcile/README.md) exercises these boundaries in
fresh processes with an application-owned versioned, native-path-preserving JSON
transport.

Old checkpoint reuse can repeat effects or output. Checkpoint publication and
external delivery have no joint transaction. Trees and frozen policy must remain
stable across voluntary pauses; resumed routing is checked structurally without
reinterpreting previously accepted ancestor decisions.

## Physical, generated and mapped inputs

This section records the wider design direction. General generated/mapped inputs
are separate from the delivered physical comparison and its owned continuation.

Keep **logical identity, physical source, physical target and private preparation
locations** separate. Ordinary trees use coincident root-relative suffixes;
staging already needs logical and physical separation. That is not evidence that
arbitrary mapping is implemented.

Generated desired content enters through explicit production/input, never by
inserting fake physical facts into the existing visitor. A narrow composition
provides a logical destination, desired shape, bytes or a recipe with parameters,
and intended attributes to an explicitly selected installer. Alternatively, a
reducer emits a logical value for a consumer without installing it. These seams
do not select an all-input-provider framework or a universal handler registry.

Reconciled generated inputs must define **target satisfaction**. Physical stat
equality does not compare a recipe to installed bytes. Output-affecting parameters
participate in that rule; unknown satisfaction cannot be called equality. Hashes,
rewriting, receipts and a particular dispatch/byte-stream representation are not
selected here. Domain annotations remain declared inputs, not physical evidence.

Generated-name conflicts, multiple mappings to one target and ancestor routing
must be resolved or refused before their conflicting effects are authorized.
Logical sibling names do not prove physical independence. The general collision
policy remains open. Outputs written into an input tree additionally need an
explicit reservation/exclusion or dependency rule so they do not accidentally
count their previous selves. A separate output root is a simple composition,
not a newly imposed library default.

## Work avoidance and honest coverage

Every shortcut names its evidence domain, the work removed and the coverage left.

| Knowledge or decision | What can disappear | What remains distinct |
| --- | --- | --- |
| Early pair-wide preservation | Child metadata/readlink, interior enumeration and effects | Containing listing/root checks; hidden contents are not proven equal. |
| Late preservation/stopped descent | Later enumeration and effects | Immediate observations have already been paid for. |
| Opaque one-sided comparison | Comparison of the interior | Recursive transfer/removal still enumerates and enforces policy. |
| Explicit known leaf list | Discovery of unrelated source directories | Current installation facts, routing checks and target-existence rules; no deletion authority over unlisted names. |
| Sufficient whole-subtree evidence or whole-region authority | Scoped assessment/descent or fine-grained diff calculation | Its predicate, descendant policy, enumeration/transfer costs and coverage must be stated, not assumed away. |

Directory mtime proves no subtree equality. Native tracked-tree identity alone
does not prove receiving filesystem satisfaction or equality of ignored/generated
contents. Proven satisfaction, preserved coverage and skipped coverage are
different results. No automatic prune/replacement heuristic is selected.

## End-to-end compositions

### Ordinary directory work

Bind ordinary roots and choose the operation. Read-only comparison reports
target-only entries without deleting them. Chosen sync **mirror** removes them;
chosen **update** preserves them. These are existing distinct operations, not a
new target-only default inferred from “copy.” Transfer policy selects ordinary
copy, required reflink or permitted fallback independently.

Inspect a root containing paired `src/`, source-only `assets/` and preserved
target-only `local/`. Comparison descends `src/` and reports opaque `assets/`;
sync creates `assets/`, inspects its admitted interiors and installs their bytes,
then advances paired traversal. `local/` stays pair-wide protected. Sync owns
staged leaf installation and postorder permissions. Completion reports the chosen
policy's result, not equality of deliberately preserved roots.

### JJ archive to receiving workspace

This is the earlier native-consumer research context, retained to explain the
broader design. It is not a claim that this coordinated rebuild changed or freshly
verified JW's native implementation or defaults. The linked native studies own
their revision-bound observations.

The normal JW donor here is the **JJ archive**: the primary checkout owning the
real `.jj/repo`, not necessarily a colocated checkout or a bare repository. A
registered-workspace donor is a separate binding whose repository owner must be
resolved. JW selects native creation/revision transitions; generic transfer fills
only authorized ordinary data around receiving-owned metadata.

- Archive `.jj/repo` is shared repository storage. Receiver `.jj/repo` links to
  it; receiver `working_copy/checkout` and native registration are its own identity.
  Donor `tree_state` is separate, version-sensitive native cache state, adoptable
  only through an explicitly native-aware operation.
- A colocated receiver's `.git` is a gitfile leading to private Git worktree
  administration and then the common store. It must not be copied from the donor.
  Protect **both sides** of root `.jj`/`.git`: source absence of `.git` never
  authorizes deleting a receiver's gitfile. Existing receivers retain their
  identity through deliberate materialization/revision transitions, not another
  `workspace add` into populated contents.
- The [native layout study](/design/native/metadata0.gpt6am.md) demonstrates normal
  and sparse-empty colocated creation from both colocated and internal-Git archive
  forms on JJ `0.45.1-33d3a595…` / Git `2.55.0`. Sparse-empty omits JJ payload but
  **retains parent entries in the Git index**, producing missing-worktree status.
  Metadata creation alone does not establish combined prefill/adoption convergence.
  Subsequent [creation experiments](/design/native/colocation0.gpt61sxh.md) passed
  ten tiny cases with real CoW/state reuse on the recorded runtime. An
  [existing-target case](/design/native/graph0.gpt61sxh.md) also converged through
  the equal-subset/sparse-reset route while preserving identity and an ignored
  local. These are bounded native results, not delivered JW integration or
  performance evidence.

Full source-state adoption carries **tracked membership**, not only stat hints.
The [membership comparison](/design/native/graph1.gpt61sxh.md) showed a truthful
source cache absorbing a matching ignored local at a path in `tracked(S)` but not
`tracked(D)`; native restore then removed it. The no-adoption control preserved
it, while both ended at exact tracked `D` with clean Git status. Choosing an
existing-target adapter must reconcile its native membership changes with declared
local preservation. Source goodness alone does not grant that authority. Current
reseed's equal-subset/reset route avoids this source-membership import.

Native registration/setup precedes filling a new receiver; any selected cache
adoption and JJ/Git convergence are native ordered obligations, not visitor side
effects or generic stat-key proofs. Default-on colocation with opt-out remains
the preferred, **conditional** product direction. Current JW's CoW/colocation
mode exclusion proves neither combined feasibility nor impossibility. No broader
JW copy/default deletion policy is selected by this architecture.

### Paused assessment with generated output

Compose the immediate inspector with an all-directory assessment driver and a
parameterized postorder summary reducer. Pause after N assessment attempts with
frames, child positions and aggregates; resume at the pending tip without replaying
ancestors. A blocked tip can be retried or its scheduled subtree skipped incomplete.
Completion yields real summary bytes to a separate output consumer.

The [cursor example](/examples/cursor/README.md) implements this assessment-only
composition with one descriptor and optional kopacetic snapshots. It installs
nothing, rejects noncoincident mappings and has no effectful continuation. Adding
generated installation requires the explicit satisfaction/target boundary above;
adding finer effect pauses requires additional recursive/finish state.

The [walking specimen](/examples/walk/README.md) now demonstrates that next narrow
composition: supplied inspector/executor components through a Bon builder, owned
requests and acknowledgments, separate assessment/effect limits, actual byte-copy
and generated finishes, saved manifest state, and four fresh-process gates.
It uses explicit demo-only bytes/retention/reserved-output semantics and leaves
core/sync APIs unchanged. Its [implementation account](/design/execution/walk0.gpt61sxh.md)
records eleven all-feature and nine codec-free tests; it is not a general
permission, replacement, provider or native-workspace continuation adapter.

## Delivered seams and next interface discriminators

`inspect_directory` and `SharedRoots::inspect_with` provide ordinary and shared
immediate inspection. `inspect_admitted_with` refreshes an already-admitted
coordinate without replaying structural-root policy. `PlanWalk` and the paired
parallel frontier coexist with the implemented `coordinated::Coordinated` machine.
Its `next_group_with` gives a consumer validated plans through the same traversal;
the consumer's lowering payload never enters comparison `Parts`.

Production sync provides recursive execution, joint preview and public-plan
revalidation. Its coordinated cursor reuses the production kernel with saved
decision validation and a group barrier. The [fresh-process consumer](/examples/reconcile/README.md)
and [rebuild account](/design/architecture/rebuild0.gpt6a.md) record implementation
and verification.
The following earlier research discriminators concern broader capabilities rather
than prerequisites for using delivered coordinated comparison:

| Research owner | Smallest next discriminator |
| --- | --- |
| `diffdir-tree-execution-model` | One created directory, two installs and a finish obligation: specify pause/retry/skip after one visible install and before finish. Decide opaque versus child-sized units, pending phase, one recursive owner and fold ownership without an effects history. |
| `diffdir-tree-actions-protocol` | Equal physical inputs plus selected generated work, a physical/generated name conflict and two inputs mapped to one target: expose the smallest provenance/parameter/child/finish contract that reaches ordered execution without rewriting baseline diff. Compare narrow producer/installer and desired-input seams; do not presume a registry or collision policy. |
| `diffdir-tree-observe-facts` | Demand table for preserve, physical comparison, removal, copy and generated satisfaction with Known/Unknown hints: identify required facts and their acquisition owner/lifetime, including execution needs and a scoped subtree proof. Avoid hidden I/O and invented full facts. |
| `diffdir-tree-transfer-policy` | Matrix of source-present updates, target-only retention/removal, collisions and preserved native regions for new/existing receivers. Separate generic operation intent from unresolved JW breadth/ignoredness/classification choices; expose human decisions rather than select defaults. |

Exact Rust generics, a general input-provider framework, handler registration,
generated satisfaction mechanism, general output collision policy and finer
effectful pause granularity remain open. Their mechanisms must honor the ownership
and authority contracts above; they need not be settled to use the shared seams.
