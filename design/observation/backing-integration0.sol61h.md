---
type: ArchitectureAssessment
title: Remating enumeration facts and pairwise backing checks to the current runtime
description: Source-grounded review of the current observation, refresh, diagnostic and execution work, with a revised bounded integration sequence and explicit snapshot scope.
resource: /design/observation/backing-integration0.sol61h.md
status: proposed-integration
generated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-03" }
updated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e61a523a6ffef0z5ECCK5z73dC"
    title: Human requests reassessment and hint delivery, then corrects the later pitch to app-selected equality checks with transient hashes rather than deduplication effects
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Current human-corrected scope and equality-check composition pitch
  - resource: /design/observation/storage-resolution-pitch0.gpt6ax.md
    title: Superseded pitch whose mutation-oriented destination the human rejected
  - resource: /design/observation/early-views0.gpt61th.md
    title: Subsequent delivered original-hint exposure, optional-value decision, API0.11 and verification
  - resource: "opencode://ses_e6097ce54ffeLz11I6guRJ19pT"
    title: G verifies delivered enumeration carry-through and identifies the small remaining later-view exposure gap through source, tests and history
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Existing owner map, bounded storage stage, fixture relations and five proposed checkpoints
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Detailed acquisition, evidence lifetime, resource, effect and campaign proposals
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Independent staged-fact and dedupe-executor boundaries
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Conservative same-subvolume proof profile and explicit cross-subvolume gap
  - resource: /design/observation/facts0.gpt6am.md
    title: Earlier finite fact-demand design and distinction between enumeration and additional acquisition
  - resource: /design/architecture/kubeless-execution0.gpt61t.md
    title: Broader replaceable native acquisition and execution inquiry, not an implemented provider API
  - resource: /design/performance/phase-counters-implementation0.glm53max.md
    title: Delivered provider0.10 recorder and diagnostic coverage boundaries
  - resource: /design/performance/pool-occupancy0-syn0.glm53max.md
    title: Proposed frontier occupancy diagnostics, separate from acquiring and evaluating facts
  - resource: /design/comparison/refresh0.sol61h.md
    title: Delivered configurable stat comparison and declared retained coverage
  - resource: /design/comparison/refresh-native0.sol61h.md
    title: Delivered separate retained executable effect
  - resource: /doc/consumer/jj-waltz.md
    title: Current default heuristic and preserved historical consumer requirements
  - resource: /tree/observe/src/listing.rs
    title: Existing RawDir backend, captured kind/inode hints and private held-parent handles
  - resource: /tree/observe/src/facts.rs
    title: EarlyFacts and physical provenance
  - resource: /tree/observe/src/resources.rs
    title: Existing caller-owned enumeration buffers, not a live storage-map budget
  - resource: /tree/inspect/src/acquire.rs
    title: Concrete demand and fact structs, private Acquire trait, cache decisions and Physical instrumentation
  - resource: /tree/inspect/src/policy.rs
    title: Names, shape, final selection and selected-execution demand stages
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary acquisition schedule and diagnosed comparator dispatch
  - resource: /tree/inspect/src/declared.rs
    title: Exact lookup and census path with a separate acquisition schedule and comparator dispatch
  - resource: /tree/inspect/src/source.rs
    title: Source cache preserving original hints independently of stronger lookup metadata
  - resource: /tree/inspect/src/prepared.rs
    title: Live facts separated from owned semantic selections
  - resource: /transfer/sync/src/coordinated/mod.rs
    title: Restored unstarted decisions require fresh preparation before resumed effects
  - resource: /measure/phases/src/lib.rs
    title: Reserved FIEMAP, map-comparison, privacy and dedupe diagnostic classes
  - resource: /perf/operation/src/main.rs
    title: Schema-two operation output still using stat-key and existing check modes
  - resource: /perf/runner/src/artifacts.rs
    title: Existing none/noop/admin Control.mode is not a comparator selector
  - resource: /support/filesystem/README.md
    title: Delivered loop-filesystem setup, explicit privilege skips and missing relation fixtures
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/refresh0.sol61h.md"
    title: Delivered JW0.12 defaults, separate native executable correction and public schema2
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    title: Stat-specific ordinary cohort configuration
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs"
    title: Tracked refresh intent and native complete-coverage gate
verification:
  method: Current source, recent jj history and named design/implementation accounts read; explicit Markdown and provenance checks
  scope: Source-grounded integration assessment only; no production edits, kernel re-verification, filesystem experiment or benchmark
---

# Integration verdict

For the current human-corrected direction, start with the
[equality-checks pitch](equality-checks-pitch0.gpt6ax.md): application-selected
preliminary tests, FIEMAP integrated with other facts, and short-lived layout hashes
against a canonical source. The earlier storage-resolution pitch was rejected for
turning this into a deduplication-effect project. It does not define current scope.

**Keep the component architecture; revise the integration map before building.**
The requested pairwise check and later-stage access to enumeration facts fit the
existing engine. They are not wholly orthogonal to current work: they extend the
same acquisition views, both inspection schedules, live preparation, diagnostics
and semantic bindings that have recently changed. No second walker or mandatory
Kubeless integration is needed.

Code was inspected at diff-dirs parent `af19281c` (provider0.10) and jj-waltz
parent `b9d925ee` (JW0.12, now exact provider0.10 pins). Existing uncommitted
ticket export and JW inquiry documents were left alone. Older implementation
accounts retain their own version-bound claims; they are not current source maps.

## Subsequent delivered slice

The later-stage enumeration exposure below has now been implemented by Terra high:
diff-dirs `9441a89e` (public API0.11), account `f4fe19c7`, and JW receiving pins
`7ef915b0`. [The implementation account](early-views0.gpt61th.md) records original
facts in shape, comparison, selection, declared and prepared views. No global
switch or demand bit was added: already-obtained hints are available with Unknown
kind/optional inode and explicit origin, without new observation I/O. Reported
verification includes 48 standard-backend and 66 native/parallel/diagnosed inspect
tests, targeted listed tests and provider/receiver checks.

The baseline findings and reasoning below explain why that slice was selected;
references there to its missing public exposure are historical as of this
delivery. The FIEMAP/provider-stage, snapshot and operation-policy proposals remain
unimplemented by this slice. Existing parent-to-directory-child policy context is
a separate delivered facility, not newly introduced by exposing `EarlyFacts`.

## Baseline findings: what was present, and what needed adjustment

| Concern | Current ground | Consequence for this work |
| --- | --- | --- |
| Linux enumeration | `tree/observe` already uses RawDir under `native-dirent`, captures kind/inode hints and keeps parent handles private. Feature reaches JW; its implementation currently requires nightly. | Reuse it. Do not implement another dirent reader or make FIEMAP depend on this optional enumeration backend. |
| Enumeration carry-through | Already delivered: per-side names exposure, original-hint preservation in source sessions, acquisition-cell retention and later resolved-kind provenance. Later views also carry requested metadata. Only the original hint bundle is missing from shape/comparison/final-selection views. | Extend the public views additively; do not rebuild the existing carry-through or describe it as absent. Keep original hints distinct from resolved kind and acquired metadata. |
| Fact providers | Demand, live storage and views are concrete. `Acquire` is crate-private test substitution; `Physical` supplies actual operations. | A new observation is a deliberate interface extension, not registration into an existing public provider registry. |
| Stat refresh | Configurable comparator, listed comparison, retained coverage and separate native executable correction are implemented. | Do not rebuild those capabilities or change their default heuristic/privacy contract. Generalize their stat-specific selection only where new integration needs it. |
| FIEMAP/dedupe | Neither backend is implemented. The synthesis remains design, not delivery. | Build acquisition and pure map assessment first. A dedupe effect is not a prerequisite. |
| Phase diagnostics | Provider0.10 has explicit run context, after-cache physical acquisition recording, diagnosed comparison dispatch and schema-two output. | Extend those seams and their coverage declarations; do not introduce another recorder or use the old schema-one instrument plan unchanged. |
| Test rig | Owned loop Btrfs setup exists; privilege failures are explicit skips. It does not construct/verify sharing relations yet. | Add relational recipes and cross-subvolume cases; a passing setup/skip is not backend correctness evidence. |
| Broader execution composition | Kubeless correspondence explicitly identifies native content/extent acquisition as missing work. | Give the new observation a bounded direct-use input/result boundary. Do not require a cross-project adapter, nor seal all new acquisition inside an unreplaceable walker implementation. |

### Enumeration recheck: credit the delivered carry-through

The human remembered that enumeration carry-through had already been added.
G's subsequent source/history check confirms that memory and narrows the missing
work. The earlier summary under-credited the delivered infrastructure even though
its specific claim about original inode hints in later public views was accurate.

- Original `EarlyFacts` and public per-side names exposure landed in the October 19
  work (`2c8ac0aea10f`, `20c114983e9b`, as identified by G's history review).
- Source-session retention preserves original listing hints independently of
  stronger metadata and cache history; the October 29 changes (`51046cc3747a`,
  `ebe407a8a459`) include the escalating-demand reuse regression in
  [shared_tests.rs](/tree/inspect/src/shared_tests.rs).
- `SideFacts.kind` and `SideFacts.origin` already reach comparison, selection and
  prepared facts. They describe the resolved kind and its provenance, not the
  original Unknown kind/inode hint bundle. Full compatibility visitors also get
  acquired `Metadata`, including inode information on Unix; that is a different
  observation, not loss of all inode access.
- The actual remaining gap is at `AcquisitionCell::acquire`/`full`: the cell still
  owns `EarlyFacts`, but the constructed `LiveFacts` and public `SideFacts` omit
  it. Shape-choice views likewise expose resolved shape rather than those hints.

Thus this part is **an additive later-stage exposure change**, not a new provider
or broad acquisition redesign. It requires no new demand bit, filesystem query
or comparator algorithm. It does not change the separate assessment that FIEMAP
acquisition, its bounded second stage and any public provider interface are new.

## Decision rationale and current lean

These are recommendations from this assessment, not accepted API decisions. The
criteria are usefulness for the stated check, truthful observation/provenance,
direct composability, preservation of the current working paths and avoiding
obvious near-term rebuilding. Minimal line count alone is not the deciding test.

### A. Local extension, broad framework, or a small replaceable observation unit?

Three plausible approaches have different costs:

- Add an extent boolean to the existing `Demand`, add maps to facts and call a
  hard-coded reader. This is the shortest mechanical path. It does not by itself
  express post-metadata eligibility, bounds, provider substitution or pairwise
  live identity. It risks answering the immediate ioctl question while missing
  the human's broader question about adding fact providers.
- Introduce a general fact registry, dependency discovery and arbitrary staged
  execution. This makes future observers easy to describe in principle, but
  creates ordering, lifetime, typing, restoration and trust problems before the
  second real expensive observation has established what abstraction is needed.
  It would turn this check into a substantially different implementation project.
- Introduce a typed bounded observation unit, initially for extent mapping, with
  explicit input, result and a replaceable implementation, called by the existing
  acquisition schedule. This is somewhat more interface work than the boolean,
  but isolates real I/O from pure decisions and remains directly reusable.

**My lean is the third.** In particular, I favor a documented direct-use physical
observation API and a narrow injectable reader boundary usable by the real path,
not a special test branch. If external provider substitution is part of the first
commission, make that boundary public with an explicit contract; do not promise
plug-in providers while keeping the only substitution interface private. Avoid
committing to a universal registry or a universal result representation now.

The strongest reason against that lean would be a deliberately narrower human
goal: one built-in backing check with no external composition requirement. In that
case a private typed provider boundary is a defensible first landing. Conversely,
a concrete byte-sniffing/checksum provider with materially different streaming
needs would be a reason to review the common acquisition contract before freezing
it. It would not justify retaining entire file bodies merely because maps use
owned vectors. The Kubeless inquiry provides a useful composability test, not a
requirement to implement its whole proposed bridge first.

### B. One additional stage or a general sequence of questions?

A post-metadata stage is not cosmetic. On a size mismatch, we can avoid both map
queries. If kind, scope or required receiver conditions reject retention, there
is likewise no useful storage proof to acquire. Asking for every expensive fact
up front would defeat the point of explicit demand.

**I lean toward one named additional-observation stage for this delivery**, with
immutable inputs and a finite request value. That fits current callback purity
and batch error handling, and is enough for metadata then FIEMAP. It should not
be described as a general solver for every future provider. If the next actual
consumer needs classification bytes before selecting its comparator, add or
generalize an explicit stage based on that use; do not put a hidden repeated
request loop in fact accessors. Every declared stage should have an identifiable
acquisition boundary and termination/resource rules.

### C. Why carry enumeration hints instead of treating dirent as another probe?

The kernel already supplied these fields during enumeration. Requesting them
again would either be meaningless or silently substitute a different observation.
The useful question is how long their original value and provenance remain
available, not which new I/O to run.

**I lean toward always-available borrowed early facts on each observed side**, with
the same normalized `EarlyFacts` vocabulary already used at names admission.
Expose them in shape and later views without a new demand bit. Keep their
provenance separate from the resolved kind and requested attributes. This adds a
small value to the runtime representation, not a retained raw listing buffer or
per-entry allocation. Verify the actual layout/ownership impact rather than
claiming it is free.

This is a useful independent API slice, **not a correctness prerequisite for
FIEMAP**: backing evidence needs actual opened-object information regardless of
listing hints. The two changes should be designed together where they touch
`SideFacts`, but either can be verified without the other. Linux dirent tuning,
stable replacement for the nightly directory API and new raw record fields are
separate choices, not reasons to delay this carry-through.

### D. Check-only first, or immediately introduce a stronger refresh operation?

There are two different deliverables: report whether corresponding backing
matches, and use that observation to satisfy a particular receiving policy.
Making the observer responsible for both would entangle an independently useful
check with ownership, privacy, metadata and installation choices.

**I lean toward a check-first public capability, followed by opt-in refresh
composition.** Do not introduce every stricter obligation as a prerequisite for
asking the raw question. Conversely, do not use a raw positive map result as
permission to mutate or retain under an unrelated promise. The current stat
heuristic is accepted behavior, not a bug this feature must silently repair.

At the composed operation boundary a keep decision can be binary: sufficient
evidence permits keep; otherwise the explicitly chosen policy acts or reports
unsatisfied. Underneath, retain the difference between known nonmatching backing,
unsupported representation and failed observation. Those differences explain
coverage and cost and prevent accidental fallback after a real I/O error.

### E. Should cross-subvolume support wait?

The conservative same-subvolume profile is attractive because its scope is easier
to establish and it exercises reflinked workspace files. But it is not the same
product as comparing a file against a real Btrfs snapshot. Deferring the latter
without saying so would be choosing a narrower task than the human named.

**For the stated snapshot use, I lean toward including cross-subvolume identity
and tests in the first intended acceptance boundary.** That does not assert the
mechanism is already sound or implemented. It means the interface map must trace
those identities and guard interactions before the implementation is advertised
as solving the problem. A same-subvolume prototype remains useful evidence, not
completion. If "snapshot" here means a normal reflinked directory tree instead,
the narrower initial scope may be fully adequate; that terminology is still worth
confirming at commission time.

### F. How much existing machinery should this reuse?

**My lean is maximal semantic reuse, not maximal cache reuse.** Preserve the
inspector, ordered frontier, common validation, source grouping, effect kernel
and explicit run recorder. Extend their interfaces where needed. Do not graft
volatile map evidence into the long-lived successful metadata cache simply
because the storage slot already exists. A bounded immediate source map shared
across active receiver lanes is a better first candidate, with runtime-only
evidence and declared invalidation.

The main risk is accidental scope expansion: an elegant native observation unit
does not need a new scheduler, durable per-probe checkpoints or a Kubeless
dependency. The opposite risk is pretending the work is wholly independent and
letting each new backend invent a different request, masking, recording and
refresh path. Sharing the acquisition/evaluation helper across ordinary and
declared paths is where a modest refactor earns its cost now.

### Confidence and the next decision

Confidence is high in the owner map, the existing dirent capability, the missing
later-stage hint exposure, the two concrete acquisition schedules and the need
to integrate delivered diagnostics. Confidence is lower in a final public
provider signature and cross-subvolume proof implementation: this assessment
does not supply a compiled API probe or fresh kernel/fixture evidence.

**My recommendation is a short explicit interface map, then implementation of
the bounded slice**, not another broad architecture wave and not immediate
end-to-end refresh changes. That map should trace one enumerated pair, one Exact
lookup pair, one unsupported representation, one provider failure and one
restored unstarted decision. It should show both direct observation use and the
inspector using the same implementation. If those cases require divergent fact
truth or competing traversal owners, rework the interface before coding further.

## 1. Preserve three different observation layers

```text
enumeration / exact lookup
  -> original early facts and their provenance
  -> names admission where enumeration is used
  -> resolved shape
  -> demanded attributes / literal links
  -> one bounded additional-observation request
  -> acquired maps and their live binding
  -> pure pairwise assessment
  -> policy selection and validation
  -> missing selected-execution inputs
  -> prepared batch / execution
```

**Already returned facts:** carrying `EarlyFacts` forward requires no new demand
or child I/O. Preserve Unknown hints even when resolving kind acquired metadata.
Do not strengthen a hint because another lane or an earlier lookup cached more.
`SourceLease` already preserves this distinction; extend its views, not its truth.

**Declared input:** tracked Exact names use actual lookup, not a directory listing.
Their early facts may legitimately have `AcquiredMetadata` provenance. Do not add
a listing to manufacture dirent facts for this path. Census remains target-only;
NotRequested source must never become an acquisition request. Roots retain their
separate mandatory metadata provenance.

**New I/O:** extent maps need a typed request and explicit acquisition. A pure
post-attribute request can decline size/kind-ineligible pairs, while a stat-only
comparator requests none. Run this additional stage once, not as an open-ended
request-more-facts loop. `compare` and accessors stay I/O-free.

The two schedules in `shared.rs` and `declared.rs` must use the same additional
observation/evaluation machinery, preserving their own admission and guard order.
Update legacy-full scheduling where it can meet a selected new comparator; FULL
must not silently mean acquire all future observation families.

## 2. Make provider substitution a real, bounded choice

The earlier conversational claim that one can simply add a fact provider was too
strong. The current private `Acquire` trait does not establish public substitution.
Nor does extending one boolean request make the returned maps available in
`SideFacts` or preserve them through `PreparedDirectory` automatically.

For this slice, define a small native extent-observation input/result contract:
admitted object/scope, request range and synchronization policy, explicit resource
limits, typed supported/unsupported/budget outcomes and original I/O errors. Put
the real Linux mechanism in `tree/observe`, scheduling and reuse in `tree/inspect`,
and pure corresponding-range assessment above the physical mechanism. Permit a
fake provider at the same boundary. Decide explicitly whether external callers
need provider substitution immediately; do not present a test-only hook as that
API. A registry, arbitrary type-erased fact bag and a second scheduler are not
necessary consequences of replaceability.

Raw dirent records are a different concern. Their borrowed buffers cannot survive
collect/sort and later callbacks. The existing owned names plus normalized early
facts satisfy the stated kind/inode use. Adding other Linux-specific fields needs
a separate actual consumer and lifetime contract, not an escape of raw pointers.

## 3. Pairwise backing, acceptance and snapshot scope are separate choices

The requested check connects **these two files at corresponding offsets**. A
generic shared-with-someone flag cannot answer it. Preserve pairwise map comparison
as the predicate; report flag acquisition/checking separately where it contributes
to cost. The standing design's additional SHARED requirement is a conservative
selection, not the identity of the other file. This assessment does not reverify
kernel semantics or silently remove that requirement.

Do not bake receiver privacy, all metadata obligations, or clone fallback into the
raw map predicate. The existing JW default deliberately accepts a stat heuristic
without an alias/privacy gate. A stricter ensure-sharing operation may compose
those obligations and authorized fallback, but is a distinct policy/profile.
Unsupported evidence means the check could not establish the predicate; whether
to report that, compare bytes or replace belongs to the chosen operation. Current
ordinary Mirror does not automatically turn every unresolved comparison into an
installation. That fallback needs explicit selection and existing authority.

**Actual Btrfs snapshots need an adjustment to the proposed initial scope.**
`reflink0` deliberately limits positive proof to the same mount and subvolume/device
scope. Supporting different subvolumes requires live same-filesystem identity,
subvolume-qualified object identity and appropriate guard handling. Equal inode
numbers in distinct snapshots are not the same object. Do not weaken JW's generic
device guard as a side effect; the observer's admitted filesystem domain and JW's
workspace routing authority are different contracts. Same-subvolume reflinked
workspace trees can land first only if that is explicitly the intended first use.
Cross-subvolume acceptance tests are required before advertising snapshot support.

## 4. Lifetime, resource and continuation changes belong in the first map

Existing `ObservationResources` bounds idle enumeration buffers, not live map
capacity, active probe descriptors or total active observations. Add explicit
storage budgets across concurrent lanes/jobs. Avoid blocking for a permit while
holding resources required by peers on the same bounded pool; a budget outcome
is preferable to an accidental nested semaphore deadlock.

Do not place maps in `SuccessfulCell`'s existing cross-call metadata cache merely
because it is convenient. Source generation is necessary bookkeeping, not a
filesystem fence. Sharing flags/backing observations can change through clone or
dedupe even when bytes and timestamps do not. First reuse should be bounded to a
declared stable live observation scope, with explicit invalidation and release.
Pairwise comparison still relies on caller quiescence; per-file pre/post stamps
cannot establish an atomic view of two snapshots or mutable files.

Live evidence belongs with runtime preparation, not `DirectorySelection` or saved
parts. Existing resume refresh reconstructs unstarted live plans and compares the
fresh semantic selection before effects. Extend that path so a decoded Equal/Keep
cannot stand in for fresh backing evidence. Already accepted historical results
are not re-certified by deserialization. State separately whether new runtime
evidence requires any transport change; adding a runtime-only map does not itself
justify bumping the cursor schema.

## 5. Remate diagnostics and experiments rather than duplicating them

`Physical` already records actual backend acquisitions **after cache decisions**;
FIEMAP should enter that channel. Both inspection paths dispatch the additive
`compare_with_phases` seam; forward any new demand methods through borrowed
comparators too. The phase table reserves `observe.fiemap`, `compare.extent_map`,
`compare.inode_privacy` and `effect.dedupe`. Activate only implemented boundaries,
with explicit version/coverage migration; the current `mirror-primitives-v1`
profile does not establish diagnosed public listed/cursor coverage. Do not encode
unsupported maps as an ordinary false predicate just to fit a diagnostic domain.

The synthesis's checkpoint 1 is **partly complete**, not wholly obsolete: library
runtime stat profiles exist, but `perf/operation` still uses stat-key and the
runner's `Control.mode` still means none/noop/admin. Schema-two measurement output
is not yet a typed runtime comparator/intent/executor selector. Extend the current
control and result contracts explicitly; retain historical rows and keep diagnosed
artifacts out of timing pairs.

Pool occupancy is mostly orthogonal: it observes frontier dispatch and joining,
not fact meaning. New acquisition will run inside those jobs, and its storage
budgets must respect the caller-owned pool. It does not need a redesigned frontier
or occupancy implementation as a prerequisite. Kubeless integration likewise
remains optional; its native-query boundary is a design constraint, not a blocking
dependency for this check.

## Revised landing and acceptance map

1. **Small interface checkpoint:** agree original-hint exposure, the additional
   observation request/input/result and provider-substitution scope, actual
   snapshot support, live witness lifetime and separate operation fallback.
   Preserve current defaults; no ioctl hidden in callbacks.
2. **Early-fact carry-through:** expose original side hints during shape and
   comparison/selection, with enumerated, root and direct-lookup provenance.
   Demonstrate zero extra list/stat/link calls, Unknown preservation, lane/cache
   independence and absent versus NotRequested behavior.
3. **Bounded backing observation and assessment:** injected pagination/flag/range
   tests and shared ordinary/declared acquisition, then real tiny loop-rig
   relations. Include independent equal copies, partial sharing/holes, shared
   with unrelated thirds, compression/inline exclusions, actual cross-subvolume
   identity when claimed, races, failures and exhausted budgets. Report real
   mounted execution separately from setup skips.
4. **Selectable check and refresh integration:** same-build typed controls,
   current diagnosed/timing separation, live preparation and restored-unstarted
   evidence tests. Add stronger retention/clone fallback only under a selected
   intent; keep native executable correction and complete adoption gates intact.
5. **Separate later choices:** optional dedupe effect and its authority/campaign;
   optional Kubeless adapter; broad performance campaign after relation-correct
   reset and eligible-coverage evidence. None is needed to deliver the check.

This is a focused remating of interfaces, not a proposal to restart the architecture
research or an implementation commission. The existing synthesis remains useful
for proof limits, fixtures and effect separation; its stat groundwork, instrument
schema, initial snapshot scope and integration sequence need the updates above.
