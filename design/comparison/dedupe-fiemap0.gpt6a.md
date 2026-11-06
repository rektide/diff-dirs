---
type: Design
title: Selectable equality observations and authorized dedupe effects
description: Implementation seams, semantic cross-agreement tests and paired controls for stat heuristics, conservative Btrfs FIEMAP sharing observation and a separate FIDEDUPERANGE executor.
resource: /design/comparison/dedupe-fiemap0.gpt6a.md
status: proposed-design
generated: { by: "model:openai/gpt-6-astra#high", at: "2026-11-02" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies FIDEDUPERANGE and deduplication were a misunderstanding; comparison is the intent
  - resource: "opencode://ses_e61b3f01effefQUo43Zo9cM3x0"
    title: Independent Astra design wave grounds selectable backends and discriminating campaigns in current code and rechecked Linux v7.1 sources
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Standing conservative sharing predicate, stable-files premise and separation from dedupe mutation
  - resource: /doc/architecture/README.md
    title: Maintained ownership map, selected state and runtime observation boundaries
  - resource: /doc/consumer/jj-waltz.md
    title: Current provider0.9 seeded refresh, metadata heuristic and optional stricter sharing need
  - resource: /tree/observe/src/lib.rs
    title: Physical observation ownership and no-follow acquisition boundary
  - resource: /tree/observe/src/facts.rs
    title: Cached hints are not descriptor identity or comparison proof
  - resource: /tree/observe/src/resources.rs
    title: Caller-owned enumeration buffers and existing resource accounting limits
  - resource: /tree/inspect/src/acquire.rs
    title: Finite fact demands, masked views, acquisition substitution and retained successful cells
  - resource: /tree/inspect/src/comparison.rs
    title: Object-safe Comparator, semantic identity and existing stat-family definitions
  - resource: /tree/inspect/src/model.rs
    title: Execution and legacy diff projections
  - resource: /tree/inspect/src/shared.rs
    title: Shared immediate inspection and LegacyFull comparator restriction
  - resource: /tree/inspect/src/declared.rs
    title: Existing optional declared comparator and finite guard, comparison and selection stages
  - resource: /tree/inspect/src/policy.rs
    title: Pure policy, explicit omission and execution-demand separation
  - resource: /transfer/sync/src/listed.rs
    title: RefreshOwned, retained attributes and current retained manifest coverage
  - resource: /transfer/sync/src/listed/selection.rs
    title: Exact ownership validation and metadata-qualified retained selection
  - resource: /transfer/sync/src/kernel.rs
    title: Private staging, publication binding, required clone and separate retained metadata effect
  - resource: /perf/README.md
    title: Timing boundaries, same-build controls, independent verification and diagnostic separation
  - resource: /perf/runner/README.md
    title: Preserved controls, mirrored schedules, source provenance and owned reset protocol
  - resource: /perf/operation/src/main.rs
    title: Hardcoded required clone, check-mode controls, per-target loop and current observation schema
  - resource: /perf/runner/src/artifacts.rs
    title: Control mode allowlist, immutable executable hashes and artifact preservation
  - resource: /perf/runner/src/execution.rs
    title: Workload interface, reset-equivalence check and strict child-result parsing
  - resource: /perf/runner/src/report.rs
    title: Baseline-first within-block pairing and descriptive spread aggregation
  - resource: /perf/runner/src/scenario.rs
    title: Reflink-created starting states and independent byte, metadata and clean-inode verification
  - resource: /tree/api/examples/perf.rs
    title: Metadata-shape fixture, legacy comparison instrument and scheduler-control parity collector
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Accounting layers, cache-state experiments and correctness-rig versus microbenchmark distinction
  - resource: "https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/remap_range.c"
    title: Rechecked range validation, synchronous folio comparison, early difference, clamp and status accounting
  - resource: "https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/btrfs/reflink.c"
    title: Rechecked inode and mmap locks, source mapping flush, ordered waits and chunked dedupe remap
  - resource: "https://raw.githubusercontent.com/torvalds/linux/v7.1/fs/btrfs/fiemap.c"
    title: Rechecked encoded offset omission, inline mapping, shared backreference work and SYNC waits
verification:
  method: Targeted current-source review, independent design and versioned upstream kernel-source recheck; explicit Markdown and OKF checking
  scope: Design only; no backend implementation, ioctl experiment, filesystem mutation or timing campaign performed
---

> **Scope correction, 2026-11-06:** Deduplication and `FIDEDUPERANGE` were a
> misunderstanding, not an intended feature or an open effect-authorization
> decision. This historical proposal's dedupe executor and related plans are
> withdrawn. The goal is [comparison only](../observation/equality-checks-pitch0.gpt6ax.md).

# Recommendation

Use **one existing inspection/traversal path, selectable pure comparators, and a
separately selected effect strategy**. Build the competing implementations into one
release instrument and select them at runtime. Compare answers against a
fixture-specific truth table before comparing timings.

The three questions are different:

1. **Stat:** do the requested attributes or literal link targets match?
2. **FIEMAP:** does supported current backing establish corresponding data sharing,
   and does the receiver separately satisfy privacy and metadata requirements?
3. **Dedupe:** can an authorized kernel operation compare and remap equal ranges
   while preserving the receiver inode?

FIDEDUPERANGE is an executor, never another `Comparator`. Its successful result
establishes a completed operation, not that sharing existed before it ran.
Performance comparisons need both a weaker metadata baseline and an equivalent
strong-postcondition baseline; otherwise a cheaper answer to a weaker question
will be mistaken for a better implementation.

## Current ground and what has changed

The [standing sharing proposal](/design/comparison/reflink0.gpt6a.md) owns the
soundness profile: same mounted Btrfs instance and subvolume/device scope,
uncompressed supported mappings, normalized corresponding offsets, explicit holes,
SYNC, private receiver inode and stable trees through acceptance. Preserve that
profile. This design supplies implementation and experimental structure around it.

Its account of the then-current listed path is now historical:

- `DeclaredSelection::comparator()` already returns `Option<&dyn Comparator>`.
  Declared inspection acquires its demands and compares compatible desired leaves.
- `ListedIntent::RefreshOwned(StatChecks)` already keeps equal owned leaves.
  `ManifestCoverage` already distinguishes `installed` and `retained`.
- `RetainedAttributes::ManifestExecutable` is an explicit, separate in-place effect.
  The [consumer account](/doc/consumer/jj-waltz.md#current-contextual-adoption)
  identifies metadata refresh as the current default; it is not a storage proof.

Build on these seams. Do not implement retention coverage or a second declared
walker afresh. Existing `retained` is not automatically `retained_verified`, and
the generic metadata-refresh executable repair does not silently relax the new
sharing profile's initial exact-mode/mtime obligation.

# Implementation shape

## Owner map

| Owner | Addition | Boundary |
| --- | --- | --- |
| `tree/observe` | Linux FIEMAP acquisition, opened-object stamps, mount/backend identity, bounded page buffers | Facts and physical errors; no equality decision, traversal or dedupe ioctl. |
| `tree/inspect` | Storage demand/facts, finite comparison preflight, interval normalization and `PrivateDonorSharing` | Pure predicate and selected work; source-to-many observation sharing. |
| `tree/compare` | Carry the extended prepared facts through existing policy/coordinated paths | Existing recursion, membership and continuation; no new walker. |
| `transfer/sync` | Proof-qualified keep acceptance; separately authorized dedupe attempt and declared replacement fallback | Own all mutation, partial completion and source-evidence invalidation. |
| `perf/operation`, `perf/runner` | Runtime experiment profiles, domain reset/verification and structured observations | Controls are measurements of these library paths, not parallel implementations. |

Keep the stat family in `tree/inspect/src/comparison.rs`. `StatKey` and default
`StatComparator` should continue producing identical decisions with different
semantic identities. `StatComparator(size)` and `SizeAndLink` likewise agree.
Their implementation already shares `compare_leaves`; backend selection should not
add leaf opens, file reads or storage acquisition to a stat-only run.

Suggested new modules are `tree/observe/src/storage.rs` with a Linux implementation
module, `tree/inspect/src/sharing.rs`, and `transfer/sync/src/dedupe.rs`. These are
ordinary modules within the current owner crates. No new plugin framework or crate
split is needed to exercise two physical APIs.

## Extend finite demand, not the walker

`Comparator` is already object-safe and `&M` implements it for `M: ?Sized`.
Runtime dispatch can therefore borrow `&dyn Comparator` into the existing generic
policy paths. The missing seam is **storage acquisition**, not comparator dispatch.
`ObservationBackend` currently selects directory enumeration; FIEMAP must be an
orthogonal storage capability, not a third listing backend.

Proposed flow for each compatible regular pair:

```text
admit names, routes, kinds and declared authority
  -> ordinary facts required by the selected comparator
  -> pure preflight: finish now OR request the one storage stage
  -> acquire bounded opened-object/storage facts
  -> pure final comparison
  -> existing pure selection and whole-batch validation
  -> transfer-owned acceptance or explicitly authorized effect
```

Add a defaulted, object-safe `storage_demand(input)` method, evaluated once after
the existing initial `demand(shape)` acquisition. Stat implementations return no
storage demand; sharing requests it only after size/metadata eligibility. A final
`compare` can reproduce the cheap rejection when no storage was requested. This
adds exactly one named phase, not a callback that repeatedly asks for more facts.
Implement the phase once in inspection helpers used by both `shared.rs` and
`declared.rs`. Keep guard failures and `Assessment::Omit` ahead of storage work.

The ordinary demand remains attributes/literal links; add a separate typed storage
demand rather than redefining `Demand::FULL` to mean expensive ioctls. The latter
currently means the legacy full-visitor facts. Each storage request names the
backend/profile and its flush behavior. A fact view distinguishes:

- not requested;
- observed supported mapping with descriptor-associated stamps and scope;
- unsupported capability/encoding;
- unresolved mapping or exhausted budget;
- actual I/O failure, carrying its original cause.

Do not make all of these `Option<Vec<Extent>>`. Empty supported maps are meaningful
for zero-length/all-hole files. Unsupported is a fact outcome, not absence, and an
I/O failure is not permission to replace a potentially changed object.

Extend the private `Acquire` substitution seam with storage acquisition for
deterministic pagination/error/race tests. Keep raw descriptor construction private.
`SideFacts` gets demand-masked borrowed storage observations, and `PreparedDirectory`
can hold a call-local opaque live witness for acceptance. A public
`Comparison::Equal` or decoded selection must never manufacture that witness.
Paths in `ComparisonInput` remain error coordinates, not permission to do hidden I/O.

## FIEMAP mechanism and resource lifetime

Use checked no-follow descriptor acquisition under the admitted route. Establish
regular-file kind, mount identity, filesystem type and same subvolume/device scope
from the opened objects. Compare fresh descriptor stats with their path bindings;
listing inode hints and retained source attributes are insufficient for these checks.
The first backend should decline cross-mount/subvolume scope rather than guess from
matching UUIDs or physical integers.

Acquire both maps with `FIEMAP_FLAG_SYNC`; paginate with a fixed bounded buffer.
Validate flags, arithmetic, ordering, progress, query coverage and exact EOF.
Normalize interval boundaries before comparing addresses. Only LAST and SHARED are
accepted extent flags initially; both corresponding data intervals must carry
SHARED, with equal `physical + logical_delta`. Pairwise address correspondence is
the proof; SHARED alone is not. Matching holes count separately, while allocated
zeros versus holes are a known sharing mismatch. Empty/all-hole results are labeled
vacuous, with zero shared allocated bytes.

Keep the [standing refusal table](/design/comparison/reflink0.gpt6a.md#conservative-initial-btrfs-profile):
encoded, inline, unwritten and unknown forms never produce positive proof. Known
mapping disagreement means not fully shared, not different bytes. Pre/post stamps
and name-to-object checks detect some changes; the caller's quiescence premise is
still essential across the pair, pagination, acceptance and native handoff.

Add distinct storage resource limits: maximum open probe descriptors, returned
extents/pages per file, retained map capacity and total live storage capacity.
Current `ObservationResources` limits idle enumeration buffers; it is not a bound
on new map vectors, descriptors or active FIEMAP allocations. Charge vector capacity
and shared headers explicitly, including storage retained by prepared lanes.

For the first implementation, retain a complete donor map only while under budget,
then reuse it across the immediate joined lanes. Exceeding the bound produces
`Unresolved(Budget)` and the selected fallback. Streaming two maps can later improve
single-pair coverage, but should not turn the initial bounded implementation into
an unbounded source-map cache. Receiver maps/witnesses are lane-local.

Tie any longer process-local reuse to `SourceSession` generation **and** an active
stable observation lifetime; do not simply add maps to the existing cross-call
`SuccessfulCell` metadata cache. Release/invalidate them on external pause/resume,
changed source phase and operations that can change relevant backing. Clone/dedupe
can also change donor SHARED flags. Cache synchronization must not serialize all
unrelated files behind one mutex held over an ioctl.

Version comparator semantics: backend scope, SYNC, hole/vacuous rules, required
mode/mtime/privacy and unknown handling. Preserve reason counters separately from
the existing `Comparison` enum. A pure sharing diagnostic and the composite
`PrivateDonorSharing` comparator have different identities.

## Proof-qualified acceptance

Use a new explicit ensure-sharing intent alongside `RefreshOwned`, retaining the
standing rule: supported full/vacuous proof plus independent receiver inode,
`nlink == 1`, required metadata and exact ownership permits retention. Other
non-error outcomes select the existing required staged FICLONE installer under
already established replacement authority. A stat match is never its fallback keep.

The current selector stores `Option<StatComparator>`; generalize that private field
to the small set of supported comparator profiles or a borrowed trait object.
Extend common selection validation and transfer acceptance together. Existing
`retained` coverage may remain an aggregate, but add disjoint reasons such as
`retained_by_stat` and `retained_by_sharing`, with a bound live witness required for
the latter. Completing cleanup and owned retirement remains part of complete
manifest satisfaction. Revisit the consumer schema at integration, without
reinterpreting historical `retained` rows as storage verification.

For ordinary traversal, select an explicit ensure-sharing policy; default `Mirror`
does not invent actions for unresolved comparisons. Compatible directory equality
still means local structure only and cannot prune descendants. Keep symlink
satisfaction separately named; the minimal stricter listed policy can continue
installing symlinks as proposed in `reflink0`.

## Dedupe as an authorized conditional effect

Introduce a transfer-owned strategy, provisionally `DedupeThenClone`, selected by
an explicit operation intent. Do not add `CopyPolicy::Dedupe`: copy policy currently
describes how a fresh staging file is populated; dedupe edits an occupied inode.

Selection records a new conditional effect, conceptually:

```text
DeduplicateLeaf {
  exact destination identity/ownership binding,
  corresponding full-file range,
  on_difference: ReplaceUsingRequiredClone | ReportUnsatisfied,
  on_unsupported: ReplaceUsingRequiredClone | ReportUnsatisfied
}
```

This is illustrative, not a settled public signature. It needs its own validation
and effect authority; do not hide it under `KeepLeaf` or fabricate `Different` just
to dispatch mutation. Both conditional branches are authorized and validated before
the first effect. Preview reports an attempt and its possible fallback, never a
dedupe comparison result. There is no dedupe ioctl in compare-only execution.

Start with **one destination per request**, distinct source/receiver regular inodes,
receiver `nlink == 1`, known equal lengths and required metadata. Same inode or a
multiply-linked receiver selects authorized replacement or refusal before dedupe;
dedupe cannot fix aliasing. Open the destination for the intended mutation, bind it
to the admitted object and check it again before accepted completion. Source and
target mappings stay under the caller's stable-files premise between requests.
Kernel locking during one call does not grant operation-wide path stability.

Use corresponding offsets, bounded block-aligned interior requests at most 1 GiB,
and an explicitly tested equal-EOF final tail. Obtain filesystem block geometry;
`st_blksize` is an I/O hint, not an alignment contract. Empty files take a separate
vacuous path. Initially refuse arbitrary offset/unequal-EOF range APIs. Record
requested intervals and each returned status/byte count; handle short or zero
progress explicitly and never loop forever. Fake-backend tests cover requests
over 1 GiB without requiring large correctness fixtures.

On supported complete success, record **deduped-in-place**, distinct from
observed-already-shared, stat-retained and freshly installed. This is an operational
success contract comparable to successful required clone, including cases where
inline metadata is copied rather than represented as shared allocated data.
Compressed dedupe success is not a newly invented FIEMAP proof; a later FIEMAP
observation can remain unsupported. For supported uncompressed ranges, post-test
FIEMAP should confirm correspondence, outside timing.

On `FILE_DEDUPE_RANGE_DIFFERS`, an explicitly selected repair policy runs the normal
private staging/clone/publish kernel. Expected capability rejection may use its
named fallback. Permission failures, races and real I/O failures fail the lane
with causes and partial progress; do not blanket-catch ioctl errors into clone.
No chmod/mtime repair is smuggled into the dedupe action.

**Failure accounting needs more than `bytes_deduped`.** Earlier requests may have
succeeded before a later difference or error. Btrfs can also fail after remapping
some internal chunks of the current request. Record confirmed completed intervals
and that an unsuccessful attempted interval may have changed storage; no rollback
or exact zero-effects claim follows from a negative status. Whole-file completion
is withheld until every obligation succeeds. Invalidate affected cached mapping
evidence after attempts, not only after reported success. Keep this first effect
call-local; resumable serialization must carry requested work/history and reacquire
live bindings, never serialize a valid sharing proof.

# Kernel cost model and an accounting trap

The v7.1 sources were rechecked for this wave. For normal Btrfs dedupe, inode and
mmap locks surround prep, comparison and remapping. Prep invokes
`filemap_flush` on the source's whole mapping, waits ordered extents on both
requested ranges, then generic prep waits DIO/writeback and compares page-sized
pieces using folios and `memcmp`. Equal data traverses the entire requested range;
the first difference can exit early. There is no already-shared-address shortcut.
After comparison, Btrfs remaps in chunks up to 16 MiB. Completion is synchronous
with these steps, not a guarantee of crash durability or an atomic multi-file batch.

One detail matters for wrapper design: v7.1 `vfs_dedupe_file_range` clamps `len` to
1 GiB, then on nonnegative return writes `info->bytes_deduped = len`, rather than
copying the filesystem return value. Generic remap permits some request shortening.
Consequently an arbitrary-range wrapper cannot infer exact coverage from that field
alone. The proposed corresponding full-file, aligned-interior/equal-EOF profile
avoids those shortening shapes; test its coverage, and keep general range support
out until independently justified. The user-visible field is an ABI receipt, not
a filesystem-independent verification oracle.

FIEMAP avoids userspace payload reads and, on clean stable files, follows extent
metadata rather than comparing file bytes. It nevertheless computes sharing through
backreference work, and SYNC can trigger/wait for data writeback. Repeated pages can
repeat this cost. The rechecked implementation omits compressed extent offsets and
emits inline physical zero, confirming the standing positive-proof exclusions.

| Observation | Answers | Does not establish |
| --- | --- | --- |
| Stat API elapsed time, fact counts | Cost of the declared heuristic in the real traversal | Byte equality, privacy or sharing. |
| FIEMAP clean versus fragmented/fanout cases | Net cost and eligible coverage of supported sharing observation | Cost proportional only to logical bytes or extent count; backref topology matters. |
| Dedupe equal versus early/late mismatch | Synchronous compare/remap or compare/fallback cost | Pure memcmp cost; locking, flush and remap are included. |
| FIEMAP/dedupe clean versus dirty preparation | Sensitivity to writeback-bearing states | Exact flush attribution from wall time alone. |
| Required clone versus ensure strategies | End-to-end cost and inode churn at a stated postcondition | Pure ioctl speed or JW full-command speed. |
| Separate wait4, I/O, perf/BPF diagnostics | Process resource use or kernel path evidence at the tool's scope | Internal API CPU from whole-process rusage; no-read inference from absent userspace `read` syscalls. |

Use the [kernel accounting map](/design/performance/kernel-accounting0.glm53max.md)
for tools, with its scope limits. Dedupe reads inside ioctl are not visible as
userspace read calls. FIEMAP's no-payload-read audit must allow file opens and SYNC;
the existing directory-only audit cannot be reused unchanged. Traced/diagnostic
runs remain separate from timing controls. Cache-eviction experiments are a separate
cold-ish campaign, not mixed into the normal warmed comparison matrix.

# Correctness before timing

## Agreement is relational, not one equality bit

Use deterministic bytes and an independent full byte comparator outside timing;
test stat fields, literal targets, privacy and extent correspondence separately.
Hashes may identify fixtures, but are not a circular replacement for the byte oracle.
Execute mutating controls on fresh equivalent siblings, never sequentially against
the receiver just changed by the previous backend.

In the following matrix, `S` is size+mtime (`StatKey` or default `StatComparator`),
`M` is size+mtime+mode, `Z` is `SizeAndLink`, and `F` is the composite private-donor
sharing profile. Regular fixtures have matching metadata and distinct private inodes
unless stated. `D` describes the authorized raw dedupe attempt on a fresh sibling,
not a `Comparison` value. Range-capability errors remain explicit test outcomes.

| Fixture | S / M / Z | F | D and independent assertions |
| --- | --- | --- | --- |
| Flushed uncompressed full reflink | Equal / Equal / Equal | Equal, full supported sharing | SAME for complete supported range; retain inode, preserve bytes. |
| Independent equal-byte copy | Equal / Equal / Equal | Different backing | SAME can change sharing, retain inode; bytes remain equal. |
| Both files SHARED, each with an unrelated third file | Equal / Equal / Equal | Different backing | Equal bytes may dedupe successfully; SHARED alone must never satisfy F. |
| Same-size changed bytes, restored mtime and mode | Equal / Equal / Equal | Different on changed supported ranges | DIFFERS; full repair must install, while heuristic retention is expected to miss this change. |
| Different size, all compared size checks enabled | Different / Different / Different | Different before map | Whole-file attempt ineligible; repair installs. |
| Only mtime differs, bytes/backing equal | Different / Different / Equal | Different metadata | Ineligible under composite effect profile; isolated raw ioctl can still return SAME. |
| Only mode differs, bytes/backing equal | Equal / Different / Equal | Different metadata | Same distinction; no implied chmod. |
| Same inode, or receiver hardlinked to another name | Equal / Equal / Equal | Different privacy | Refuse attempt or private replacement; preserve all other aliases' bytes. |
| Donor has hardlinks, independent single-link receiver shares data | Equal / Equal / Equal | Equal if otherwise supported | Eligible; donor link count alone is not receiver aliasing. |
| Real compressed or inline equal-byte pair | Equal / Equal / Equal | Unsupported, not Equal | Kernel operation may succeed; record actual support, preserve bytes, no address-proof claim. |
| Same sparse layout and supported shared data | Equal / Equal / Equal | Equal; holes accounted separately | Exercise supported ranges; verify bytes and size independently. |
| Hole versus allocated zero bytes | Equal / Equal / Equal | Different representation | May succeed; byte equality does not imply the pre-operation F predicate. |
| Empty / matching all-hole files | Equal / Equal / Equal | Labeled vacuous, zero shared allocated bytes | Empty handled without a fake successful sharing ioctl; holes tested explicitly. |
| Literal-equal / unequal symlinks | All Equal / all Different | Separate literal-link diagnostic; strict listed policy may still install | No file dedupe call. |
| Missing side or different kinds | Structural differences agree | Same structural classification | Existing create/replace/refusal authority, no compatible-file attempt. |
| Unsupported filesystem/scope, unknown flags, budget exhaustion | Normal stat result | Unsupported or unresolved reason | Unsupported/refusal/fallback policy, never invented success. |

Full record-vector parity is mandatory between implementations of **the same
predicate**, e.g. StatKey and the equivalent configured stat comparator, and between
serial and parallel execution of one profile. Cross-predicate checks assert this
matrix and implications: a supported F positive must have equal bytes under the
stable premise; stat positives have no such implication. A dedupe success on a
complete supported range must preserve bytes and recipient identity. Dedupe
DIFFERS outside quiescence need not be treated as an infallible byte oracle: the
generic comparison path also returns not-same if folios become invalidated.

The stat-collision fixture is a passing **heuristic conformance test**, but is not a
successful strong repair. Do not weaken `Case::verify()` to make a stale heuristic
target pass a campaign claiming exact convergence. Put this case in the semantic
diagnostic suite; keep successful timing pairs at an explicitly compatible goal.

## Test layers and fixture contract

1. **Pure interval/policy tests:** alternate extent segmentation with identical
   normalized coverage, shifted-offset range clones, holes/tails, allocation beyond
   EOF, overflow, overlap, empty/non-progress pages, LAST/full-buffer boundaries,
   every excluded flag, unknown flags and exhausted budgets. Synthetic observations
   are appropriate here; production callers still cannot fabricate live witnesses.
2. **Injected acquisition/effect tests:** no storage calls for stat, omitted or
   rejected entries; source map acquired once for N2 while receivers are independent;
   unsupported versus genuine error; freshness mismatch; witness invalidation;
   request clamping, zero/short progress, per-destination errors, earlier success
   followed by failure and possibly modified current request. Prove absence of any
   dedupe call in observation/preview paths and refusal without effect authority.
3. **Real Btrfs correctness tests:** consume the separately built loop-rig builder
   API. Request isolated no-compression and `compress=zstd:3` instances, private
   roots, known block geometry and recorded mount/kernel identity. Keep cases tiny.
   Require actual FIEMAP flag evidence of compression/inline/unwritten forms;
   mount options alone do not establish them. A missing real flag fixture is an
   explicit unavailable case, not a passing backend test.
4. **Real integration:** run the same case recipes through ordinary policy traversal
   and exact declared selection, N1 then N2. Check unowned collisions, O-only
   retirement, type changes, cleanup failures, symlink handling and all completion
   counters. In receiver-write isolation tests, mutate after verification on a
   disposable pair and verify donor bytes. Subsequent JW integration needs the
   standing native handoff/cache-adoption tests; provider success is not that proof.

Real fixture extensions include one-middle-block CoW, early and late unequal
blocks, non-block-aligned EOF, several FIEMAP buffer capacities, sparse trailing
holes, preallocation, fragmented maps and controlled extra reflink aliases. A
compressed shifted-window fixture is particularly valuable against false tuple
proofs. Inject races deterministically; successful race tests do not prove safety
with arbitrary concurrent writers.

The fixture builder should return a receipt with the recipe/seed, byte/metadata
identity, object identities, actual extent class, expected semantic outcomes,
allowed effects and scope. The storage-start equivalence signature records
**relations** (which pairs/ranges share, holes, flags, fragmentation/fanout class),
not exact physical addresses or inode numbers across resets. Current
`starting_equivalence` covers payload/metadata, not these relations, and current
`scenario::prepare` reflinks targets from source. That default cannot instantiate
the independent-copy negative control.

Do not run correctness tests on `/mnt/alchemical`. The loop rig supplies isolated
filesystem semantics; it is not the microbenchmark performance target. An explicitly
selected fresh owned directory on `/mnt/alchemical` can supply the separate
uncompressed microbench campaign. This design does not create that directory or
authorize mutation of existing human data there.

# Selectable controls in the existing instruments

## Choose runtime selection in one binary

Use CLI-selected borrowed trait objects for comparators, and a small typed enum for
executor strategy. One release binary includes stat and enabled Linux storage
capabilities. Features may gate platform capability or diagnostics, but **do not
build one binary per comparator** for the first comparison. This keeps compiler,
layout, dependency graph and instrumentation common; all comparator controls pay
the same trait-dispatch arrangement. Source-revision comparisons can still use the
runner's separate archived binaries later.

Keep the existing check mode (`none/noop/admin`) orthogonal. Add a versioned typed
experiment profile rather than repurposing those three strings:

```text
observation: stat-key | stat(mtime,size[,mode]) | size-link | private-sharing
intent:     compare | refresh | renew | ensure-private-sharing
executor:   none | required-clone | dedupe-then-required-clone
protocol:   ordinary | listed
```

Validate combinations at startup. An ordinary refresh using a stat comparator is
a heuristic goal; an ensure intent cannot retain on a stat positive. Dedupe requires
the owned operation protocol and an explicit authorized strategy. Proposed switches
such as `--comparator`, `--intent`, `--executor` are not current CLI commands.

Concrete instrument changes:

- `perf/operation` should use the existing policy-aware application path and add
  the listed path as a separately labeled protocol. Its present loop creates a
  separate application per destination; it cannot measure donor-map sharing across
  N receivers. A coordinated N2 control must use one shared `SourceSession` and the
  existing grouped/coordinated execution, recording that protocol explicitly.
- The `tree/api` example's `Backend` currently means scheduler, not comparator.
  Add a distinct comparison-profile dimension and use the current policy walk.
  `LegacyFull` is restricted to StatKey, and `DirDiff` cannot convey unsupported
  versus unresolved reasons; collect typed comparison coverage from selected
  entries in the diagnostic path. Keep the old metadata-only commands' contracts.
- `Control` currently has only `mode`, with a hardcoded allowlist in `artifacts.rs`.
  Introduce a typed profile and instrument-protocol version in a new control schema;
  preserve old frozen controls as their existing protocol. Record comparator and
  policy `SemanticId`, effect strategy, flush profile, limits and source-sharing
  mode in both control provenance and child output.
- Reuse `execution::Workload` and `balanced`; add a storage workload/reset adapter
  instead of a new campaign runner. Child schema and strict result validation must
  check the full profile, fixture class, goal and expected effect constraints.
  Current clean-zero-operations assertions apply to heuristic no-op clean, not to
  dedupe-already-shared or forced-renew experiments.
- Output assessment counts/reasons, FIEMAP calls/pages/extents, map reuse/budget
  counters, ioctl requests/statuses, ABI-reported deduped bytes, completed logical
  coverage, retained/installed inode counts, fallback causes and uncertain-effect
  attempts. Never label deduped or reflinked logical bytes as physical bytes saved.

The first-control rule in `report::pairs` is important: it pairs every other label
against `controls[0]` within a block, not every pair against every pair. Establish
the baseline deliberately and run separate campaign directories when changing it.
`spreads` groups by candidate label, so a campaign must hold fixture recipe, mount,
goal, N, cache preparation and scheduler fixed. Also validate these identities
before pairing; the current report only distinguishes API versus native timing.

# First discriminating campaign

## Admission and preparation

Pass the correctness layers first. Use a small nonempty corpus with two strata:
many non-inline small files for per-file overhead, and fewer larger files for data
comparison cost. Add controlled fragmentation separately. Empty metadata-shape
fixtures from the current tree example cannot answer the sharing question.

For each stratum, prepare these relation classes from identical deterministic bytes:

1. already-shared uncompressed private receivers;
2. independent equal-byte private receivers;
3. mostly shared with a bounded early/late byte divergence;
4. a separately reported compressed/inline class to expose proof coverage loss.

Run class 4 on the compression-capable isolated setup as a correctness/coverage
result first. Do not merge loop-device timings with direct-mount microbench data.
A later compression performance campaign needs its own suitable mount/environment.

Every timed attempt gets a fresh equivalent starting pair. Warmup uses a sacrificial
pair, never the timed receiver. Do not reset all trials by cloning one common source
seed and leave those references accumulating: retained trial directories would
increase backreference fanout across the campaign, directly contaminating FIEMAP
cost. Independently materialize each trial's source backing and establish only the
declared local sharing/alias relations. Preserve cases and failures; cleanup remains
explicit. Residual filesystem allocation/metadata history is still a limitation,
recorded rather than described as a perfect reset.

Full preverification warms bytes and metadata. Call the first campaign
**verified/prewarmed**, not cold. For a later dirty variant, complete fixture checks
first, then perform a deterministic final dirtying step before the timer; avoid a
SYNC probe between that step and the tested call. Record that writeback may occur
independently. Dirty preparation is a workload condition, not proof of the exact
number of dirty pages when the kernel starts.

## Two paired views of the same recipes

**View A — observation cost and answer coverage.** Baseline StatKey; candidates
default StatComparator, SizeAndLink, full-mode StatComparator and FIEMAP composite.
No dedupe effect. Compare-only execution traverses the same shape with the same
scheduler and checks the expected per-profile answer vector outside timing. This
view reveals the price of stronger evidence, not equivalent sync throughput.
Use an independent no-op adapter control if dispatch overhead becomes material.

**View B — satisfy the strong operational goal.** Baseline always-required-clone;
candidates FIEMAP-retain-or-required-clone and authorized
dedupe-or-required-clone. Same declared desired/owned membership, exact metadata,
private-inode requirement and fallback installer. Different effect histories are
intentional; successful outputs must meet the shared operational satisfaction
contract. Report supported observed sharing separately from clone/dedupe success
and unsupported post-observation. Include stat-refresh only in a separate weaker
goal campaign, not as a falsely interchangeable strong candidate.

Begin with serial N1 and eight seeded mirrored blocks per fixed cell, using the
existing schedule/preservation machinery. This is a descriptive discriminating
sample, not a statistical significance threshold. Then run N2 as its own cell to
test actual donor-map reuse; hold scheduler/pool configuration fixed. Parallelism,
many-destination ioctl batching and FIEMAP-before-dedupe hybrids are follow-up axes,
introduced only after the base effects and accounting are understood.

Time root/binding validation, acquisition, selection, all accepted effects and
cleanup inside `api_ns`. Pool construction, fixture setup, preverification,
warmup, final independent verification and output formatting stay outside. Record
whole child duration/CPU separately: these include child verification and cannot
be substituted for operation CPU. No builds, tests or other campaigns overlap.

Retain chronological samples, full profiles, compiler/lock/source/binary hashes,
kernel/mount options, actual flags and extent counts, baseline/candidate pairs and
median/min/max relative spreads. Failures retain their schedule slots with no
successful timing value. An expected capability fallback is a successful labeled
strategy result; an injected I/O failure is not. Preserve preparation costs even
though they are excluded from API timing.

## What would falsify usefulness?

| Hypothesis | Discriminating observation |
| --- | --- |
| StatKey is the inexpensive ordinary refresh baseline | New seam introduces storage opens/ioctls or material per-file overhead on stat-only controls. Fix the seam; do not attribute its overhead to FIEMAP alone. |
| Configurable stat meaning is interchangeable when checks match | Any stable-fixture decision disagreement with StatKey for size+mtime, or SizeAndLink for size-only, is a correctness failure. |
| FIEMAP safely avoids renewal on supported sharing | Any positive on wrong bytes, wrong offsets, aliased receiver, encoded/inline evidence or incomplete map falsifies the proof implementation. |
| FIEMAP reduces churn enough to be useful | Actual retained count/eligible fraction is negligible in the intended corpus, or bounded maps always exhaust. A slower result with substantial retention may still meet the human's churn goal; latency and retention are separate acceptance axes. |
| FIEMAP improves latency versus forced clone | Paired operation spreads show extra map/backref/SYNC work costs more than the installation it avoids, particularly fragmented or low-eligibility cases. This falsifies the latency claim for that cell, not the retention feature universally. |
| Dedupe broadens inode-preserving success | Equal independent copies mostly fall back, or bytes/privacy/metadata cannot be maintained under the explicit profile. Count actual completed in-place coverage. |
| Dedupe is a cheap already-shared detector | Already-shared cost scales with compared data and remains worse than FIEMAP/clone. Kernel code already predicts that there is no metadata shortcut; measure its consequence, not its existence. |
| Dedupe is a favorable repair strategy | Equal cases pay compare+remap without enough benefit, while differing cases pay comparison and then clone. Early/late mismatch and size strata expose where that tradeoff fails. |
| Source reuse pays at N2 | Donor FIEMAP calls/maps still scale per receiver, or retained capacity/locking outweighs saved acquisition. Report actual reuse rather than infer it from a source-to-many API name. |

# Landing sequence and open decisions

Coherent implementation checkpoints, if commissioned:

1. Runtime stat controls, typed experiment identities and semantic fixture matrix.
   This proves selection/pairing without an ioctl backend.
2. Bounded FIEMAP acquisition and pure normalization, exercised by injected and
   real loop-rig tests; compare-only instrument with truthful unknown reasons.
3. Live proof acceptance in existing listed/ordinary execution, then the strong
   FIEMAP-versus-clone campaign and receiver-isolation checks.
4. Separately authorized dedupe effect, request/partial-failure accounting and
   correctness fixtures; then its paired operation campaign.
5. Review eligible fraction, paired spreads and churn benefit before consumer
   interface/native-adoption integration or additional hybrid strategies.

Open forks for the commissioning owner:

- **Acceptance goal:** inode preservation alone, operational clone/dedupe
  satisfaction, or supported read-only proof at handoff? These affect what can be
  claimed for compressed/inline success and which controls are comparable.
- **Effect authorization:** should public dedupe be a content-preserving maintenance
  operation that reports unequal files, an ensure strategy allowed to replace
  them, or both? This design recommends explicit separate intents, initially the
  combined strategy only inside owned experiments.
- **Public accounting/native adoption:** choose the eventual provider/JW schema for
  stat-retained, proof-retained and deduped-in-place outcomes. Reuse current coverage
  mechanics, but preserve reasons and review native cache/executable behavior.
- **Resource defaults and broader scope:** choose map/descriptor limits from the
  small campaign; cross-subvolume proof, arbitrary-range dedupe, persistent proof
  caching and multi-destination ioctl batching need separate justification.

## Connections

- [Composable reconciliation](/doc/architecture/README.md#components-and-ownership)
  is the ownership constraint: extend physical facts and selected effects within
  existing traversal rather than create a benchmark-only reconciliation engine.
- [Optional sharing retention](/design/comparison/reflink0.gpt6a.md) supplies the
  conservative proof and lifetime rules; this wave advances testability and
  effect-selection design without treating its historical implementation inventory
  as current.
- [JJ consumer needs](/doc/consumer/jj-waltz.md#current-contextual-adoption) explain
  why the default heuristic and stronger optional proof must remain distinct.
- [Performance method](/perf/README.md) and [runner controls](/perf/runner/README.md)
  supply the preserved-control and timing discipline. Their existing clean metadata
  and inode assertions need profile-specific extensions, not blanket removal.
- [Kernel accounting](/design/performance/kernel-accounting0.glm53max.md) supplies
  diagnostic attribution. The first campaign asks whether a strategy helps at its
  declared postcondition; kernel diagnostics explain the observed costs afterward.

This independent wave writes only this document. Maintained-home/index integration
belongs to the commissioning synthesis after comparison with the other wave.
