---
type: Design
title: Selectable sharing observations and authorized deduplication controls
description: Implementation boundaries, semantic agreement tests, and paired experiments for stat, FIEMAP and deduplication strategies.
resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
status: proposed-design
generated: { by: "model:openai/gpt-6.1-terra#medium", at: "2026-11-02" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies FIDEDUPERANGE and deduplication were a misunderstanding; comparison is the intent
  - resource: "opencode://ses_e61b3f063ffeBQIyNiPf64AEil"
    title: Independent Terra design of selectable sharing backends and discriminating paired controls
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Standing sharing proof, scope, lifetime and retained completion proposal
  - resource: /perf/README.md
    title: Read-only and owned-mutating instrumentation boundaries
  - resource: /perf/runner/README.md
    title: Control provenance, resets, mirrored blocks and failure retention
  - resource: /perf/operation/src/main.rs
    title: Current hardcoded reflink operation instrument
  - resource: /perf/runner/src/execution.rs
    title: Workload controls, preparation, validation and chronology
  - resource: /perf/runner/src/report.rs
    title: Within-block baseline pairs and descriptive spreads
  - resource: /tree/inspect/src/comparison.rs
    title: Comparator, semantic identity, demands and stat predicates
  - resource: /tree/observe/src/lib.rs
    title: Observation ownership and no-follow boundaries
  - resource: /tree/observe/src/facts.rs
    title: Early facts and non-authoritative inode hints
  - resource: /tree/observe/src/resources.rs
    title: Caller-owned enumeration buffers and backend configuration
  - resource: /transfer/sync/src/kernel.rs
    title: Bound destinations, staged publication and clone effects
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Kernel costs and measurement layers
  - resource: /tree/api/examples/perf.rs
    title: Existing same-build scheduler parity instrument
verification:
  method: Targeted reading of named source and existing kernel-accounting reference; design reasoning only
  scope: No implementation, kernel-source re-verification, fixture execution, or performance measurements in this wave
---

> **Scope correction, 2026-11-06:** Deduplication and `FIDEDUPERANGE` were a
> misunderstanding, not an intended feature or an open effect-authorization
> decision. Dedupe controls and executor proposals below are historical. The goal
> is [comparison only](../observation/equality-checks-pitch0.gpt6ax.md).

# Decision and semantic boundaries

Build **one walking and selection pipeline**, with selectable observation and
assessment profiles, and a separately authorized effect executor. Compare
implementations by their declared predicates and outcome, not by requiring the
same `Equal` bit for unrelated questions. This is a design, not authorization to
implement FIEMAP, retention, or deduplication.

| Control | What it can say or do | What it cannot establish |
| --- | --- | --- |
| `StatKey`, configurable `StatComparator`, `SizeAndLink` | Equality of selected metadata or literal link text. | Byte equality, private inode or sharing; even same-size/restored-mtime edits can look equal. |
| synchronized Btrfs FIEMAP sharing profile | Conditional full corresponding backing and holes, plus separately checked privacy and metadata. | General content inequality from different extents; proof on compressed or inline mappings. |
| authorized dedupe executor | Compare and attempt to remap specified equal ranges in place; return per-destination outcomes and byte progress. | A read-only assessment, evidence that sharing existed before, fresh inode, or removal of hardlink aliases. |
| required staged clone / renew | Install a fresh private inode by required FICLONE. | Equivalent inode identity/churn to retaining or in-place deduping. |

The [standing FIEMAP design](/design/comparison/reflink0.gpt6a.md) is the
normative proposed proof boundary here: same mount and subvolume/device scope,
regular files, supported uncompressed mappings, `FIEMAP_FLAG_SYNC`, normalized
corresponding offsets, hole handling and independently checked inode/metadata.
Positive evidence is scoped to a quiescent operation, not a persistent certificate.
SYNC can cause writeback; read-only means no intended content or sharing mutation,
not no disk writes. Different mapping is not different bytes.

## Implementation seams

1. **`tree/observe`: physical acquisition.** Add a Linux-specific descriptor-bound
   extent-map provider, not a new meaning for the existing directory-enumeration
   `ObservationBackend`. Open no-follow with caller-owned ancestor confinement;
   derive mount/device identity and fresh descriptor stats, paginate into bounded
   buffers, validate progress/overflow and preserve ioctl errors. Model unsupported,
   unresolved and actual I/O failure separately. Unit-test decoding and pagination
   with an injected page source; the real backend supplies ioctl pages. Resource
   accounting must bound *live* extent bytes and descriptors, not just the idle
   directory buffer pool. On other platforms return explicit unsupported.
2. **`tree/inspect`: demand, facts, pure assessment.** Extend `Demand`, side facts
   and acquisition with a finite extent-map demand; first evaluate shapes, privacy
   and metadata, then request maps only for eligible pairs in one explicit bounded
   second stage. `Comparator::compare` remains pure over acquired facts, even though
   its current input contains paths. Normalize interval streams and emit typed
   Full/Vacuous/NotFull/Unsupported/Unresolved diagnostics, projecting to existing
   `Comparison` only with a versioned `SemanticId` describing all scope, metadata,
   SYNC and hole rules. Real errors and detected races fail instead of becoming
   negative equality. Keep source-map reuse within the immediate source session and
   budget; invalidate around mapping-changing effects and on pause/resume.
3. **`tree/compare` and declared/listed inspection:** carry the same selected
   comparator and acquisition configuration through existing traversal, including
   parallel and listed paths. Avoid a duplicate walker or hidden ioctl in a trait
   callback. Preserve the ordinary stat default and legacy projection. A runtime
   enum delegating to existing `Comparator` implementations is adequate initially;
   `&dyn Comparator` is already expressible via its reference implementation if
   entry points support unsized/borrowed values. Do not require dynamic dispatch in
   the core merely for a benchmark selector.
4. **`transfer/sync`: authority, selection and effects.** `RenewOwned` remains
   unconditional fresh installation. A separately selected ensure-private-sharing
   intent can retain only a live witness bound to an owned manifest leaf, or fall
   back to required staged clone under replacement authority. Completion must
   distinguish installed from retained-verified, as the standing proposal details;
   no fabricated public witness, and no adoption after failed cleanup or retirement.
   Extend the consumer contract deliberately; a comparator alone cannot skip listed
   obligations. Existing `kernel.rs` publication is a useful boundary, not an
   in-place dedupe implementation.

### Dedupe executor quarantine

Use a distinct explicit `DedupeOwnedRanges` operation and grant, not a comparator,
`CopyPolicy` variant selected implicitly, or fallback on FIEMAP uncertainty. Its
caller authorizes **in-place storage mutation**, identifies source, owned receiver,
permitted ranges, stable-tree premise, and acceptable hardlink consequences; the
initial safe policy should refuse receiver `nlink != 1`, same inode, and unowned or
unconfined paths. Descriptor-bind and recheck identities; no-follow and real
permissions/errors remain meaningful. Dedupe does not synchronize different bytes,
repair metadata or create private inodes. A separate authorized clone/replacement
decision is required for those obligations.

Represent each requested destination/range with status, requested and completed
bytes, and failure cause. Check both syscall and per-destination status; loop on
valid positive partial progress with checked offsets and a no-progress guard,
respect alignment/EOF and kernel limits, and surface unprocessed tails rather than
claiming full completion. A mismatch is not a global syscall success. Any earlier
successful ranges remain effects if a later range fails: no rollback or atomic
whole-file/tree claim. Invalidate cached sharing facts after each possible mutation.
For tests inject statuses, short progress, zero progress, errors and interrupted
calls; real-kernel tests must verify the resulting bytes and sharing independently.
Do not claim that successful dedupe means every representation, including holes or
inline data, has the same FIEMAP-visible backing.

The supplied kernel-accounting reference describes v7.1 dedupe's synchronous
source writeback/ordered waits, page-by-page compare with early mismatch, and
chunked remap without an already-shared memcmp shortcut. Treat these as
**version-specific prior findings**, not verified by this wave. A request may be
clamped; correctness must rely on returned progress rather than a presumed clamp.

## Correctness: agreement at the right layer

Use a separate loop-mounted Btrfs test rig with compressed and uncompressed
variants, provided by the parallel fixture effort; treat its API as forthcoming,
not an implemented dependency. `/mnt/alchemical` is not a correctness test target.
Fixture setup must verify actual extent flags, inode topology and scope; mount
options or a successful clone alone do not prove a compressed/uncompressed case.
If a capability is unavailable, report a reasoned skip, never count it as a pass.
Use a byte-read oracle and known fixture construction independently of the tested
profile; for sharing use independently recorded mapping/topology where supported,
not FIEMAP's own final boolean as its sole oracle.

| Fixture | Stat predicates | FIEMAP sharing profile | Authorized dedupe and postcondition |
| --- | --- | --- | --- |
| Distinct private, uncompressed reflink, equal required metadata | Equal | Full, eligible | Equal range may succeed; bytes unchanged; no claim preexisting sharing from its result. |
| Independent same-byte copy with matched metadata | Equal | NotFull if independently confirmed unshared | May share supported equal ranges; bytes and inode preserved; reobserve supported ranges. |
| Same size/mtime but changed bytes | Equal for size+mtime; mode depends on mode | NotFull for changed backing, not a byte-difference proof | Differs for a request covering changed data; earlier completed ranges remain reported. |
| Mode-only mismatch | Equal for size+mtime; mode-selecting stat Different | Metadata obligation unsatisfied | Does not repair mode; no claim of equivalent sync completion. |
| Same inode or receiver hardlinked to third party | Metadata may be Equal | Not eligible for private retention | Initial executor refuses before ioctl; assert no third-party effect. |
| Compressed or inline actual mapping | Metadata may be Equal | Unsupported for positive proof, even if cloned | Filesystem may accept or reject; check status/bytes, not assumed parity. |
| Empty, all-hole, mixed sparse, allocated zero versus hole | Depends on selected metadata | Vacuous or representation-sensitive NotFull; zero shared bytes for empty/all-hole | Feature/align-dependent; byte equality alone does not require same hole layout. |
| Symlink target, kind or membership differences | Literal links and structural checks agree | Same structural/link policy, no data mapping | Not an eligible range; policy handles separately. |

All implementations must agree on independently observed membership, kind and
literal link semantics **when configured identically**, and must not corrupt bytes
or violate their advertised authority. They need not agree on content vs sharing
or metadata. Also test partial CoW, shifted range clones, different segmentation,
unrelated third-party sharing, donor hardlinks, EOF tails, preallocation, unsupported
flags, non-Btrfs and cross-mount scope. Exercise metadata changes and simulated
identity races; unchanged stats are not a concurrency fence. Test positive proof
only under stable trees; race injection checks detection, not race freedom.
Check full result vectors and completion/effects, not only a clean summary.

## Controls and instrumentation design

Prefer **one same-build executable with CLI-selected explicit profiles**, one
control record per `(binary hash, immutable argv/profile, semantic ID, executor,
scope)`. Use runtime enum dispatch outside the timer to instantiate the selected
implementation; features only determine available build capabilities and an
unavailable requested profile fails loudly. Separate binaries remain necessary for
historical revisions or separately instrumented builds, not to select an algorithm.
The present runner's `Control.mode` means check mode, and operation schema 1
expects it plus `ReflinkRequired`; add a versioned control/config and observation
schema rather than silently reinterpreting it. Preserve binary and provenance for
each control even if hashes coincide; reject mismatched echoed profile, IDs, pool,
scenario, counts and timer scope. Existing historical parsers remain compatible.

Extend the existing `Workload` rather than letting the process mutate arbitrary
roots. Separate a read-only observation workload from an owned mutating operation
workload; require the latter's marked per-sample fixture and explicit mutation
grant. `tree/api/examples/perf.rs` already rotates same-build **scheduler** controls
and asserts full parity, but its metadata-only empty-file fixtures cannot test
sharing. A new selectable assessment path must use predicate-specific expectations,
not that scheduler parity assertion. `perf/operation` currently checks clean means
zero completed effects; retain that rule for its original profile, but give dedupe
and renew their own expected effects, verified bytes, inode and topology contracts.

Every sample starts from a newly prepared, verified equivalent topology **for that
scenario**, not just equal byte hashes: inode links, hole/extent representation,
sharing with donor and other targets, compression, and dirty/clean state matter.
The current required-reflink reset can accidentally make an independent-copy
control already shared; reconstruct and verify each topology explicitly. Never
run mutating controls consecutively on the same target without restoration. Record
the state of source-to-many sharing as well: remaps and reset operations can change
backreferences or caches even if bytes stay fixed. Setup and verification are
outside the timer; retain their costs and failures. Verify the immutable source and
effects after each sample, and independently compare resulting logical data and
profile-specific promises, not inode equality between distinct strategies.

## First discriminating campaign

Gate on correctness first. Then create separate controlled nonempty workloads on
the human's uncompressed `/mnt/alchemical`, subject to explicit permission for an
owned marked scratch root; never use an existing tree as a mutating target. Include
private shared clean, equal independent copy, and partial same-size divergence;
use fixed measured file sizes and a fragmented variant, recording actual extent
counts and shared fractions. A separately labeled compressed case needs a suitable
owned mount and verified actual encoded extents. Do not treat loop-rig timing as
production storage performance.

Run two matrices, not one misleading race:

* **Observation:** stat profiles versus synchronized FIEMAP on the same stable
  pairs. Report predicate results and coverage beside API time. Stat is a cost
  baseline, not an oracle for sharing. Observe metadata-only mismatches and
  unsupported/unknown reasons.
* **Authorized outcome:** always-renew required clone versus FIEMAP retain-or-clone
  versus explicit dedupe-then-authorized-repair/clone on identical preconditions.
  Only compare totals for a common final logical data/metadata and privacy promise;
  separately disclose that fresh-inode, preexisting-sharing and exact sharing
  representation promises differ. If a dedupe strategy cannot meet that common
  contract, report its range operation separately rather than calling it a sync
  competitor. Include per-destination results and logical completed ranges,
  attempted maps/extents, unsupported/fallbacks, retained/install counts, inode
  changes and physical effects. No logical byte counter is claimed as disk savings.

Use the runner's seeded mirrored blocks, one baseline per matrix, same build,
compiler and profile, fixed pool and budgets; preserve control artifacts and
identities, raw chronological rows, error slots and within-block median/min/max
relative spreads. The current reporter pairs each successful candidate only against
the first control within the block and same timing scope: run another explicit
baseline or compute separately labeled pairs for other questions. Failure excludes
that pair and fails the campaign; never interpret missing pairs as wins. Preserve
warmup policy, API versus process timing, CPU/RSS, kernel, mount options, source
revision, cache state and pressure. Do not build while measuring. Warm-cache data
does not establish cold behavior; dirty versus clean and advisory cold-ish cache
shaping are separate controlled campaigns with their own reset and validation.

FIEMAP useful for retention is falsified for a target workload if it produces any
false positive, cannot safely bind its lifetime/authority, or its supported
retention coverage and avoided churn are insufficient for the selected goal;
even correct positive coverage may cost more than renew. Stat usefulness for
sharing is falsified by the equal-copy and restored-mtime cases; it can still be a
fast explicitly heuristic comparator. Dedupe is unsuitable for a stated goal if
partial/error outcomes cannot satisfy the contract, privacy/authorization cannot
be obtained, or its measured total cost/effects exceed the valued benefit. A
negative time result alone does not refute a separately valued reduction in inode
churn. Required clone is a baseline, not guaranteed fastest.

The [kernel accounting map](/design/performance/kernel-accounting0.glm53max.md)
explains separate process, syscall and optional kernel tracing: dedupe can pay
writeback and full-data memcmp, while FIEMAP avoids a user data comparison but can
pay SYNC and expensive backreference lookup. Timing alone cannot attribute either;
collect syscall counts and optional privileged trace in distinct diagnostic runs,
never treat tracing as the timing table. Cache, fragmentation and source fanout
limit any extrapolation to a full jj-waltz workflow.

## Open decisions

1. Is reducing inode churn worth a new retained-completion/native-adoption contract,
   or is mandatory fresh inode a non-negotiable consumer promise?
2. Should in-place dedupe ever be exposed to the sync consumer, given its distinct
   authority and partial effects, or remain a standalone owned-range tool?
3. Which real workload, file-size/fragmentation distribution and churn benefit
   constitute a useful payoff? The initial controlled campaign cannot choose that.
4. Is SYNC-triggered writeback acceptable in preview, or must preview report unknown?
   What budget and fallback are acceptable for highly fragmented maps?
