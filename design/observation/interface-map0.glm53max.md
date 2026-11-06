---
type: Design
title: L1 interface map for pairwise backing proof
description: Traces the five agreed cases through the existing inspection stages and the two proposed interface additions (a typed extent observation unit and one post-attribute additional-observation stage shared by both schedules), with evidence lifetime, resource budgets, diagnostics boundaries and the forks deliberately left to the human.
resource: /design/observation/interface-map0.glm53max.md
status: proposed
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-03 }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies deduplication was a misunderstanding and comparison alone is intended
  - resource: "opencode://ses_e5f897612ffelH6qULbZqQcpG1"
    title: G authors this interface map tracing the five agreed cases and the settled design questions
  - resource: "opencode://ses_e61a523a6ffef0z5ECCK5z73dC"
    title: Parent quiet-forest steering thread commissions the short L1 interface map as the assessment's next decision
  - resource: /design/observation/backing-integration0.sol61h.md
    title: The integration assessment whose closing recommendation defines this map and its decision rationale A-F
  - resource: /design/observation/fact-execution0-syn0.glm53max.md
    title: Answer-ladder synthesis with source-verified common ground and corrections this map inherits
  - resource: /design/observation/early-views0.gpt61th.md
    title: Delivered early-facts exposure defining the API0.11 tip baseline
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Prior synthesis owning the bounded acquisition stage and resource-limit selections
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Astra wave owning the storage_demand seam and typed fact-view distinctions
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Terra wave owning the schedule-preserving shared-machinery boundary
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Normative conservative sharing predicate, refusal table and lifetime rules L1 inherits unchanged
  - resource: /tree/inspect/src/acquire.rs
    title: Demand, SideFacts, LiveFacts, private Acquire, SuccessfulCell charges and full() legacy schedule
  - resource: /tree/inspect/src/comparison.rs
    title: Comparator trait, Comparison variants, legacy projection and stat family with default storage_demand=None
  - resource: /tree/inspect/src/shared.rs
    title: Staged engine order, LegacyFull StatKey restriction, NotAssessed refusal and execution enrichment
  - resource: /tree/inspect/src/declared.rs
    title: Exact lookup and census path with its separate schedule, guard order and the missing NotAssessed rejection
  - resource: /tree/inspect/src/policy.rs
    title: Shape and selection stages, demand masking, terminal preservation and the NoExecutionDemand default
  - resource: /tree/inspect/src/prepared.rs
    title: Runtime-only facts separated from immutable selections and the share_selection equality rule
  - resource: /tree/inspect/src/source.rs
    title: Cross-call successful-only cache, lease lifetime, sparse positive cells and close_listing boundary release
  - resource: /tree/inspect/src/selection.rs
    title: Baseline returning None outside Equal/Different and comparator SemanticId recorded in SelectionParts
  - resource: /tree/observe/src/facts.rs
    title: EarlyFacts hint provenance discipline the declared lookup path relies on
  - resource: /tree/observe/src/listing.rs
    title: RawDir backend, held parent handles and the boundary-closing precedent for live evidence
  - resource: /tree/observe/src/resources.rs
    title: Existing idle enumeration buffer limits and the lazy non-waiting lease pattern new budgets extend
  - resource: /transfer/sync/src/coordinated/mod.rs
    title: Restored unstarted refresh reconstructing fresh plans and comparing semantic selections before effects
  - resource: /transfer/sync/src/coordinated/state.rs
    title: Data-only SyncParts v4 with decisions only and plans deliberately absent
  - resource: /measure/phases/src/lib.rs
    title: Reserved observe.fiemap and compare.extent_map classes and the activation rule
verification:
  method: The five agreed cases traced against the named current diff-dirs sources at parent af19281c plus the delivered early-facts slice 9441a89e; all stage orders, error paths and restriction claims verified by reading the listed files; explicit Markdown and OKF provenance check
  scope: Interface mapping only; no production edits, no kernel-source re-verification (kernel semantics are inherited from the standing corpus rather than re-derived here), no fixture runs, no measurements
---

> **Scope correction, 2026-11-06:** There is no intent to perform deduplication;
> `FIDEDUPERANGE` was a misunderstanding. Mentions below of future dedupe stages
> or decisions are historical, not current plans. See the
> [comparison-only direction](equality-checks-pitch0.gpt6ax.md).

# Purpose and verdict

This is the short interface map the [backing assessment](backing-integration0.sol61h.md#confidence-and-the-next-decision)
recommends before implementing the bounded L1 slice: read-only pairwise backing
proof over FIEMAP. It traces five agreed cases through the stages that exist
today — names admission, shape resolution, cheap fact acquisition, comparison,
selection, validation, execution enrichment, preparation — and shows exactly
where the new expensive-fact request is issued, what the comparator sees, where
evidence lives and dies, and which diagnostics boundaries record it.

**Verdict: the five cases trace through one machinery without divergent fact
truth or competing traversal owners.** Both inspection schedules can hook the
same additional-observation leaf helper while preserving their distinct
admission and guard order, and the direct-use observation API and the inspector
can share one implementation. Two consequential forks are *not* resolved here
because they are the commissioning human's: actual snapshot scope (the
cross-subvolume identity representation), and whether provider substitution must
be public in the first landing. Both are recorded with their options traced.

Baseline: diff-dirs parent `af19281c` (provider0.10) plus the delivered
early-facts slice (`9441a89e` public API0.11, account `f4fe19c7`). Zero
production code changed by this map.

<a id="additions"></a>

# The two interface additions

<a id="addition-1"></a>

## 1. A typed extent observation unit

One bounded native observation contract, placed exactly as the assessment's
decision A recommends — mechanism in `tree/observe`, scheduling and reuse in
`tree/inspect`, pure assessment above the mechanism:

```rust,ignore
// In tree/observe (physical vocabulary; Linux module behind a feature gate).
pub struct ExtentRequest {
    pub profile: ExtentProfileId,  // versioned token: scope class + sync + flag policy
    pub range: std::ops::Range<u64>, // [0, size) whole-file first; checked arithmetic
    pub sync: ExtentSync,          // Sync for positive-proof profiles; unsynced is diagnostic-only
}

pub enum ExtentMappingOutcome {
    Supported { map: NormalizedExtentMap, stamps: DescriptorStamps, scope: ScopeIdentity },
    Unsupported { reason: ExtentUnsupported }, // encoded, inline, tail, unaligned, unwritten,
                                               // non-allowlisted flag, out-of-scope backend
    Unresolved { reason: ExtentUnresolved },   // budget exhausted, DELALLOC/UNKNOWN per the
                                               // standing refusal table, detected race
}
// Real I/O failures are Err(observe::Error) with the original cause — never a variant.
```

Illustrative, not implemented signatures. The classification discipline is the
standing refusal table from [reflink0](../comparison/reflink0.gpt6a.md#conservative-initial-btrfs-profile):
empty and all-hole results are `Supported` with a *meaningful empty map*
(vacuous, zero shared allocated bytes) — never conflated with absence; `Unknown`
and `Delalloc` extents are Unresolved; `Encoded`, `DataInline`, `DataTail`,
`NotAligned`, `Unwritten` and every non-allowlisted flag bit (only `Last` and
`Shared` accepted initially) are Unsupported. `DescriptorStamps` carries
dev/ino/size/mtime/ctime/nlink freshly fstat'd from the opened object before
and after mapping; `ScopeIdentity` carries the descriptor-associated mount
identity and device scope (its subvolume shape is the human fork, traced
[below](#identity-fork)).

Facts view: `SideFacts` gains `extents: Available<&'a ExtentMappingOutcome>`,
demand-masked like attributes and literal links today. Unsupported and
Unresolved are *fact outcomes*, not absence — the five-valued distinction the
Astra wave fixed: not requested / observed supported mapping / unsupported
capability / unresolved mapping / actual I/O failure (which errs the lane, see
[case 4](#case-4)). `LiveFacts` owns the `Arc` payload; the borrowed view costs
no per-lane allocation.

**Provider substitution:** the `Acquire` trait (`pub(crate)` today) gains the
extent acquisition method; `Physical` decorates it and records each *actual*
backend call — after every cache decision and source-reuse hit — as
`observe.fiemap` events when phase diagnostics are compiled in. This keeps
deterministic injected pagination/error/race tests at the same seam the real
path uses. Whether the boundary must *also* be public for external provider
substitution is the recorded fork: my lean is private seam plus one public
documented direct-use observation function sharing the implementation, and no
public plug-in provider protocol in the first landing; the alternative (public
provider boundary with an explicit contract) is justified only if external
substitution is part of the first commission — a test-only hook must not be
presented as that API.

<a id="addition-2"></a>

## 2. One named post-attribute additional-observation stage

A defaulted, object-safe method on the existing comparator trait — evaluated
once, after cheap facts, before comparison:

```rust,ignore
pub trait Comparator: Sync {
    // existing members unchanged
    fn storage_demand(&self, shape: Shape, cheap: &EntryFacts<'_>) -> Option<ExtentRequest> {
        None
    }
}
```

Stat implementations never override it, so selecting `StatKey`,
`StatComparator` or `SizeAndLink` issues **zero** extent requests, zero opens,
zero ioctls and zero extent allocations — the zero-behavior-change contract.
The backing comparator overrides it only after cheap eligibility: compatible
regular-file leaves with equal EOF under the admitted scope (unequal size or
ineligible kinds finish at cheap facts, never paying for two map queries). A
final `compare` can reproduce the cheap rejection when no storage was
requested, so the stage is one named finite request, not a request-more-facts
loop; fact accessors perform no I/O.

The stage hooks **both schedules through one shared leaf helper** — a
request→acquire→evaluate→store sequence in `tree/inspect` (a new module,
provisionally `sharing.rs`) — while each schedule calls it at its own point,
preserving its distinct admission and guard order:

- **Ordinary staged schedule** ([shared.rs](/tree/inspect/src/shared.rs)): between
  the unioned cheap-fact acquisition (`acquire_pair` with policy demand ∪
  comparator `demand`) and the comparison `indexed_map`. Entries whose shape
  policy chose `Assessment::Omit`, guard failures, and structural conclusions
  (`structural(shape)` returns a value) stay ahead of storage work — they never
  request extents.
- **Declared schedule** ([declared.rs](/tree/inspect/src/declared.rs)): in the
  per-slot loop, after `check_expectation` and `lane.selection.check`, before
  comparator dispatch — after the route guards and the declared source
  discipline (a `NotRequested` source never becomes an acquisition request;
  the existing `Slot::acquire` refusal stays).

Alternatives recorded: hooking inside comparator dispatch would put the ioctl
inside a pure `Comparator::compare` callback — forbidden by the standing
owner map and both prior waves; duplicating per-schedule acquisition code is
rejected because the assessment and the synthesis both require the same
additional-observation/evaluation machinery across ordinary and declared
paths. The one genuinely justified *adjacent* refactor is the shared
comparison-dispatch helper closing the `NotAssessed` gap: ordinary dispatch
rejects a comparator's `NotAssessed` today, declared dispatch assigns
`candidate.comparison = compared` with no such check — the helper is an
assessment-recipe extraction inside inspection, not a scheduler merge, and
the extent stage rides the same dispatch seam (including the existing
`compare_with_phases` borrowed-comparator forwarding, which must forward the
new demand methods too).

**LegacyFull treatment:** keep the existing hard restriction —
`validate_request` rejects any lane whose policy profile is `LegacyFull` with
a non-`StatKey` comparator (`SharedInputError::InvalidProfile`, "LegacyFull
requires StatKey comparison"). The legacy full schedule (`AcquisitionCell::full`
upfront attributes/link) has no extent seam and must not silently grow to mean
"acquire all future observation families". New comparators require `Staged`
policies; document that at the API. Lifting the restriction deliberately would
be its own full-schedule semantics decision, not a side effect of this slice.

<a id="cases"></a>

# The five case traces

Stage spine naming follows the commissioning vocabulary:
names → shape → acquire → post-attribute storage demand → compare → select →
validate → enrich → prepared.

<a id="case-1"></a>

## Case 1: enumerated pair of corresponding regular files

Ordinary physical-union path — `inspect_group_with_work` with joined lanes.

| Stage | What happens |
| --- | --- |
| names | Epoch admits both directory routes; source lease checkout lists both sides through shared cells; union produces `PairSlot { source, target }` with original listing `EarlyFacts` hints; `policy.names` sees immutable names with early hints. |
| shape | `AcquisitionCell::kind` resolves each side (hint kind or explicit metadata); `Shape { Present(File), Some(File) }`; `structural()` returns `None` — compatible leaves reach comparison. |
| acquire | `acquire_pair` fills cheap facts: `LiveFacts { early, kind, origin, attributes }` with demand = policy demand ∪ `comparator.demand(shape)` (the extent comparator's cheap demand is attributes: size eligibility, and for the composite profile the metadata obligations). |
| post-attribute storage demand | **New stage.** For each pair whose assessment is `Compare` and whose cheap facts pass eligibility (equal EOF, both regular files), the helper evaluates `comparator.storage_demand(shape, cheap)` → `Some(ExtentRequest)`. Source map acquired **once** per joined group (lease-held shared donor cells); target map lane-local. Typed outcome stored into the runtime facts; budgets charged (see [budgets](#budgets)). |
| compare | `ComparisonInput { shape, facts: masked view incl. extents, paths }`; structural conclusions already handled; pure interval merge over `[0, size)` — lengths, checked arithmetic, monotonic progress, coverage, flag allowlist, then per common logical offset `physical + (x - logical)` from both sides, holes accounted separately, coverage clipped to exact EOF. Returns `Equal` / `Different` (known backing mismatch — *not* asserted byte mismatch) / `Unsupported` / `Unresolved`. |
| select | Policy sees `SelectionChoice.comparison()` and demand-masked facts; `baseline` yields Keep/Install only for Equal/Different — Unsupported/Unresolved have **no baseline action**, so the selected policy must explicitly choose (a conservative read-only check policy supplies its own legal nonmutating actions; today's `Mirror` would refuse, which is correct discipline, not a bug). |
| validate | `validate_entry_at`; interior role; `DirectorySelection::from_parts` records comparator `SemanticId` (extent family identity, not evidence). |
| enrich | `ExecutionDemand::for_entry` → extra cheap facts only if the selected effects demand them; existing `require_execution_inputs` whole-batch rule unchanged. |
| prepared | `PreparedDirectory { selected (immutable), facts (runtime, incl. maps), binding }`. |

**Evidence lifetime:** source map lives in the lease-held donor cells shared
across the immediate joined lanes; released at the joined-inspection boundary
(the `close_listing` precedent — see [lifetime](#lifetime)); receiver maps are
lane-local. After publication, clean batches drop plans in the worker
(`ComparedPair`), so retained typed facts are confined to published batches
and returned lane groups.

**Diagnostics:** `observe.fiemap` ok/error per *actual* backend call (donor
once per group, after source-reuse hits record nothing); comparator's
`compare_with_phases` times `compare.extent_map` per reached expression;
denominators: regular dispatch; reason counters ride the typed reason fields.

<a id="case-2"></a>

## Case 2: exact declared lookup pair

`inspect_declared_group`, `DeclaredNames::Exact` with desired leaves — no
directory listing anywhere on the source side.

| Stage | What happens |
| --- | --- |
| names | Input validation (ordered native names, manifest versions, executable expectations); `needs_source` → lease checkout (`SourceWork::Declared`); source route guarded by `guard_routes` walking the epoch — route candidates may demand only directory-side attributes; target route guarded likewise. |
| shape | Source lookup via `lease.lookup`: `path_metadata` per declared name — a sparse *positive* successful cell; hints are `EarlyFacts::from_acquired_metadata` (origin `AcquiredMetadata`). Target lookup by `path_metadata` per name. Kind resolution from lookup metadata. `Shape` distinguishes absent (`Absent`) from `NotRequested` (no desired source obligation). |
| acquire | masks = `lane.selection.demand(Entry candidate)`; facts = `mask ∪ expectation_demand ∪ comparison_demand` — same cheap-fact union; source cells shared across lanes through the declared group's lookup map, target cells per-lane. `check_expectation` validates desired leaf expectations (kind/executable). |
| post-attribute storage demand | **New stage**, between `selection.check` and comparator dispatch: same shared leaf helper, same eligibility; declared order preserved — the extent request never precedes the route guards or the selection's own `check`, and a `NotRequested` source never produces one. |
| compare | Comparator dispatch on comparable slots (desired leaf, present source, matching leaf kinds), masked facts incl. extents; same pure interval merge. *Gap to close:* the shared dispatch helper adds the `NotAssessed` refusal this schedule currently lacks. |
| select | `lane.selection.select(candidate)`; `DeclaredChoice` actions/install/removal/interior; interior context validated. |
| validate | `DirectorySelection` in the `Listed` domain; comparator identity recorded (`SemanticId`, or `OMITTED` for no comparator). |
| enrich | Per-slot `demand.for_entry` → `slot.acquire` union of extra cheap facts; target routes seeded into the epoch from current lookup attributes. |
| prepared | `PreparedDirectory` — facts runtime-only as above. |

**Evidence lifetime and diagnostics:** identical discipline to case 1; source
donor map acquired once through the declared group's shared lookup intern,
reused across the group's lanes; `source.diagnostics().declared.listings`
stays **0** (verified as the path's invariant today by existing tests; the
extent stage must not add one — no directory listing is manufactured to
obtain dirent facts for Exact lookups; census remains target-only).

<a id="case-3"></a>

## Case 3: unsupported representation

Same schedules as cases 1–2; the *mapping itself succeeds* and the refusal is
a typed value, not an error.

- The extent reader paginates and meets `Encoded` / `DataInline` / `DataTail`
  / `NotAligned` / `Unwritten` or a non-allowlisted flag bit (e.g. `Merged`,
  future flags): the outcome is `ExtentMappingOutcome::Unsupported { reason }`
  — a per-side fact, stored in the runtime facts, carried into the masked
  comparator view.
- The comparator's pure assessment projects `Comparison::Unsupported { code }`
  with a versioned reason-code registry distinct from the enum (precedent:
  `UNSUPPORTED_PHYSICAL_KIND = 1`; new codes for encoded/inline/tail/unaligned/
  unwritten/flag-allowlist/scope).
- **Never false:** the legacy projection returns `None` for unsupported
  comparisons (`Comparison::legacy` maps only Equal/Different), so the
  compatibility `DirDiff` paths cannot reinterpret it as difference; `baseline`
  returns `None`, so no baseline action is invented; whether to report,
  compare bytes or replace belongs to the selected operation policy — the
  read-only check policy reports and descends; a stricter ensure composition
  selects its explicitly authorized fallback under existing replacement
  authority.
- **Compression is a soundness gap, not caution:** encoded records can share
  physical address, logical position and length while referencing different
  decompressed portions of one extent — the tuple comparison would admit
  false positives, so the exclusion is structural and permanent for this
  profile.
- Diagnostics: `compare.extent_map` outcome slot `unsupported`;
  `observe.fiemap` records `ok` (the mapping succeeded); the granular reason
  rides the typed reason field and reason counters, not a new diagnostic
  class.

<a id="case-4"></a>

## Case 4: acquisition failure

A genuine I/O error (EIO, permission on the opened object, ENOSPC during SYNC
writeback, transient decode failure of a malformed page) must **fail**, never
become negative equality.

- The `Acquire` extension returns `Err(observe::Error)` with the original
  cause — same shape as metadata/link failures today
  (`Error::Io { path, operation: "map file extents", source }`).
- The lane's outcome becomes `Err(Arc<Error>>)` through the additional-observation
  stage; peers continue (per-lane failure isolation is the existing
  joined-group discipline); the failure surfaces in `TargetComparison.outcome`
  and, in coordinated sync, as `Error::Observed { target, error }`.
- **Never flattened:** not `Different` (bytes may be equal; different backing
  is not byte inequality either way), not `Unsupported` (the capability is
  fine; the observation failed), and an error is not permission to replace a
  possibly-changed object — no fallback installation is inferred.
- The comparator's missing-facts guard ("extent facts were not requested"
  style, mirroring the stat family's attribute guard) stays a
  programming-error guard, not the error path — the stage aborts before
  dispatch.
- Pagination/ABI decode failures (overflow, non-progress, malformed flag
  combinations, a full buffer mistaken for EOF) are `Err`, verified by
  injected constructed streams; retryable `EINTR` follows the existing
  observe retry conventions.
- Diagnostics: `observe.fiemap` outcome `error` with duration; the
  lane-failure channel reports the original cause; no silent zero-count.

<a id="case-5"></a>

## Case 5: restored unstarted operation

The resumed-sync hazard: a decoded `Equal`/`Keep` decision must never stand in
for fresh backing evidence. Traced through
[coordinated/mod.rs](/transfer/sync/src/coordinated/mod.rs) and
[state.rs](/transfer/sync/src/coordinated/state.rs):

1. **Saved shape:** `SyncParts` v4 is data-only — bindings (incl. comparator
   `SemanticId`), copy policies, postchecks, lane totals, and the current
   `Barrier` whose applications carry `decision = Arc<DirectorySelection>`
   plus `ApplicationState::Unstarted`. *Plans, facts, maps, handles and
   resources are deliberately absent*; `from_parts` initializes the runtime
   plan cache to `None`.
2. **Restore:** `bind_with_source` attaches a fresh `SourceSession`;
   `validate_runtime` checks descriptor, policy and **comparator identity**
   against the runtime's `Applier` — the extent family's `SemanticId`
   (family, version, parameters) must match the saved bindings, so a cheaper
   heuristic cannot silently substitute for the saved comparator.
3. **Refresh:** `apply_many` → `refresh_with` refreshes *all* unstarted
   decisions before any resumed effect: any plan cache is dropped (never mix
   a saved plan with freshly reconstructed peers); routes re-walked in a new
   epoch; then **fresh `inspect_group`** with the runtime's policy and
   comparator and the saved decision's input context — which re-runs the
   *entire* staged schedule including the new additional-observation stage:
   fresh maps are acquired through real I/O, fresh stamps taken, fresh
   comparison computed.
4. **Gate:** `require_execution_inputs` on the fresh plan; then the fresh
   selection must equal the decoded decision **exactly** —
   `plan.selection() != expected` → `RefreshIssue::Changed` → lane fails
   `DecisionChanged`. On success, `share_selection` reuses only the immutable
   published body; facts remain exactly those of the fresh preparation.

**The invariants that make it safe:** (a) map evidence is runtime-only — it
never enters `DirectorySelection` or saved parts, so deserialization cannot
manufacture a witness; (b) comparator identity is re-validated, so the saved
`Equal` claims the same semantics that will be re-established; (c) the fresh
comparator run must re-produce the comparison from fresh evidence — the pure
comparator must error (not synthesize `Equal` from metadata) when extents are
absent, keeping the guard chain closed. Already-`Accepted` historical results
are not re-certified; only `Unstarted` refresh. Cursor schema version 4 is
unchanged — adding a runtime-only map does not itself justify a bump.

# Settled design questions

Each with recommendation, the meaningful alternatives considered, and what
would change the lean — per the [inspectable-lean practice](file:///home/rektide/src/rekon/praxis/candidates/README.md#make-the-lean-inspectable).

## Request/result shape and placement

**Recommendation:** the typed unit above — mechanism in `tree/observe`
(injected page source for deterministic tests, real ioctl backend), scheduling
and source reuse in `tree/inspect`, pure interval evaluator above it,
`Comparator::storage_demand` as the single request point. Alternatives: (a)
an extent boolean on `Demand` — shortest mechanically, but it cannot express
post-metadata eligibility, bounds, or typed unsupported/unresolved outcomes;
(b) a general fact registry with dependency discovery — rejected as a
substantially different implementation project before a second expensive
observation has established the needed abstraction. What would change the
lean: a concrete second consumer (e.g. a streaming checksum provider) whose
needs genuinely diverge — then generalize the acquisition contract
deliberately, which the unit's narrowness makes cheap to do.

## Stage hooking both schedules

**Recommendation:** the shared leaf helper called at the two schedule points
named above. The hook preserves each schedule's own admission/guard order
(ordinary: shapes → shape policy → cheap acquire → stage → compare; declared:
guards → lookups → guards/checks → stage → compare) and both paths'
per-fact-failure masking discipline. Alternatives: hooking inside comparator
dispatch (hidden ioctl in a pure callback — forbidden), or duplicated
per-schedule code (violates the same-machinery requirement and would let the
backends drift in masking and recording). The adjacent shared dispatch helper
closing the `NotAssessed` gap is part of the same leaf extraction.

<a id="identity-fork"></a>

## Live identity and binding discipline

**Recommendation:** extent evidence is **descriptor-bound**: the request
admits an already-opened no-follow object (the existing route-admitted,
confined open path), stamps come from the open object (never the retained
source-attribute cache), pre/post stamps plus a final no-follow
name-to-object check detect some races — and caller quiescence remains the
essential premise across the pair, pagination, acceptance and handoff
(per reflink0; unchanged stats are not a concurrency fence). Within one
joined group the source map is keyed by the lease-held donor cell (whose
descriptor stamps travel with the map), not by path string; path strings and
scope-less inode numbers are never cache keys across calls.

**The snapshot-scope fork is explicitly the human's; both options traced:**

- **Option A — same mount + same subvolume/device scope only:** scope
  identity from descriptor-associated mount identity + `fstatfs` + `st_dev`;
  positive proof refused across subvolumes (→ `Unsupported { cross-scope }`).
  Soundly bounded, exercises reflinked workspace trees; *not* the same
  product as comparing against a real Btrfs snapshot.
- **Option B — cross-subvolume identity:** object identity becomes
  `(subvolume id, inode)` — equal inode numbers in distinct snapshots are
  never the same object — requiring live same-filesystem identity,
  subvolume-qualified object identity and guard handling; Btrfs physical
  addresses are fs-wide, so normalized address correspondence *could* extend
  across subvolumes within one verified live mounted filesystem instance.
  The descriptor-associated identification procedure is the genuinely open
  implementation-research item; `st_dev`/copied-UUID equality is not domain
  proof.

The assessment's ruling stands: if the intended first use is actual snapshots,
cross-subvolume identity belongs in the *first intended acceptance boundary*
(interface map traces it, implementation research precedes advertisement);
if "snapshot" means a reflinked directory tree, Option A may be fully
adequate — confirming that terminology is a commissioning-time question. JW's
generic device guard is a different contract and must not be weakened as a
side effect.

<a id="lifetime"></a>

## Evidence lifetime

**Recommendation:** runtime-only. Concretely:

- Maps live in `PreparedDirectory` facts (runtime), never in
  `DirectorySelection` or saved parts.
- **Source map reuse is bounded to the immediate joined group** via the
  lease-held donor cells. Implementation lean: reuse the *existing*
  successful-cell intern per group and release maps at each
  joined-inspection boundary — exactly the `close_listing` precedent
  (`SourceLease::drop` closes enumeration handles at *each* boundary; maps
  would be closed/released by the same boundary discipline), so idle/retained
  cells never retain maps and the cross-call cache shape is untouched.
  Alternative: a separate group-scoped map arena keyed by cell identity +
  request profile — cleaner ownership if the charge accounting gets tangled,
  at the cost of a second structure; decide at implementation, both preserve
  the contract. The **hard line** in either shape: `SuccessfulCell`'s
  cross-call metadata cache does not grow a maps field — sharing topology can
  change under clone/dedupe/defrag without a stat-key change, so map evidence
  has no stable cross-call key (both input waves and the synthesis agree).
- **Invalidation:** our own mapping-changing effects (clone/dedupe
  in this or a peer lane) invalidate the affected cells' maps — source
  generation + epoch are the existing mechanisms; the L2 effect design
  already carries this duty. Externally returned pause/resume discards live
  evidence by construction (only data-only parts survive; case 5 re-acquires).
  Cached *negative* sharing results may only ever cause conservative extra
  re-check, never a new positive conclusion.
- **Retention boundary:** clean batches drop plans in the worker; publication
  is the retention boundary — retained typed facts are confined to published
  batches and returned lane groups, exactly where the promised-facts contract
  requires them. No per-map retirement registries, no parallel lifecycle
  scheduler.
- Per-file pre/post stamps cannot establish an atomic view of two files;
  pairwise comparison relies on caller quiescence — stated, not solved.

<a id="budgets"></a>

## Resource budgets

**Recommendation: extend, do not redefine, `ObservationResources`.** Today it
bounds *idle enumeration buffers* (read size, idle buffers/capacity, backend
requirement); additively add a typed extent-limits block
(`extent_limits: ExtentLimits { live_map_bytes, open_probe_descriptors,
extents_per_file }`) with conservative proposed defaults (64 MiB live map
bytes, 64 open probe descriptors, 4096 extents per file — numbers are
tunable proposals for the human, not contract). Charge owned vector capacity
and shared headers explicitly, including storage retained by prepared lanes,
mirroring the existing `charge()` discipline.

**Budget-outcome, never blocking.** The frontier's discipline is that no
worker ever waits for a permit; a map budget that blocks a pool worker while
it holds prepared facts others need can deadlock nested semaphores. So:
try-claim the budget (non-waiting, lazy like `BufferLease`); over-limit →
`Unresolved(Budget)` for that pair, and the selected fallback policy acts —
budget exhaustion is an honest answer, then authorized renewal, never
successful proof. Descriptor budget likewise try-claims and fails with
`Unresolved(Budget)` rather than queuing.

## SemanticId versioning and saved selections

**Recommendation:** `SemanticId::new("diff-dirs.btrfs-corresponding-backing",
1, parameters)` for the pure pairwise comparator — parameters a versioned
bitmask encoding scope class, SYNC behavior, SHARED-requirement, hole/vacuous
semantics and unknown fallback (family naming follows
`diff-dirs.stat-key`/`diff-dirs.stat-checks` precedents). The composite
metadata+privacy+sharing profile is a *distinct* identity
(`diff-dirs.private-donor-sharing`, version 1, parameters encoding the
metadata obligations) — a pure sharing diagnostic and the composite
comparator must never share an identity. Saved selections already record
comparator identity without retaining evidence (`SelectionParts.comparator`
is a `SemanticId`; facts are runtime-only) — case 5's identity check rides
this existing field, unchanged. Version bump on any semantic change is the
discipline; identity equality is semantic-identity equality, not an
implementation hash.

## Zero-behavior-change checks

- **Stat comparator ⇒ zero FIEMAP calls:** guaranteed structurally — the
  default `storage_demand` returns `None`; the stage walk is skipped
  entirely (no opens, no ioctls, no extent allocations). Verified in test
  layers by counted acquisition tests asserting zero `observe.fiemap` events
  for stat-only runs, alongside the existing syscall-audit discipline (the
  no-payload-read audit must allow file opens and SYNC when the extent
  profile *is* selected — the existing directory-only audit cannot be reused
  unchanged for the new backend).
- **Feature compile-out:** the extent family sits behind a feature gate —
  absent the feature, no fields, no ioctl dependency, no stage walk.
- **Enabled-but-unused:** enabled build + stat comparator still performs zero
  extent I/O (the None-demand short-circuit, plus lazy budget resources).
- **LegacyFull:** the StatKey-only restriction stays (see above); the
  existing `InvalidProfile` error remains the honest refusal.
- Existing defaults: ordinary mirror and listed tracked refresh keep their
  stat heuristic and privacy contract untouched — L1 is a *new selectable*
  answer, not a change to what existing selections mean.

# Left open for the human

1. **Snapshot scope** (the [identity fork](#identity-fork)): Option A vs
   Option B, i.e. whether the first intended acceptance boundary includes
   real cross-subvolume snapshot comparison. This gates the scope-identity
   implementation research and the acceptance fixtures; it is not resolvable
   inside this commission.
2. **Provider substitution publicity:** private seam + public direct-use
   function (my lean), or a public provider boundary with an explicit
   contract in the first landing.
3. **SYNC and preview semantics:** may an observational profile trigger
   FIEMAP's writeback (SYNC is logically non-editing but can cause writeback
   and block), or must preview report unknown? The standing corpus leaves
   both options; my lean records the standing proposal's rule — a strictly
   non-flushing diagnostic profile must never produce retention-eligible
   proof.
4. **SHARED-requirement in the first comparator:** keep the conservative
   both-sides-SHARED check (both prior waves and the standing proposal), or
   drop it now that pairwise address correspondence is the proof? Keeping is
   the recorded lean; dropping is a semantic change requiring a SemanticId
   parameter revision.
5. **Resource default numbers** for the three new limits.
6. **Sequencing of the ensure-policy composition:** check-first public
   capability, then opt-in refresh/retention composition (the assessment's
   decision D lean) — confirmed here as the map's shape, but its acceptance
   goal remains the four-decision human menu from the
   [dedupe/FIEMAP synthesis](../comparison/dedupe-fiemap0-syn0.glm53max.md#the-decision-menu-human-authority-not-mine).

L1.5 fingerprint filtering and L2 fan-out dedupe are separately designed,
not re-litigated here; nothing in this map depends on them.

# Diagnostics activation

`observe.fiemap` (Operation) and `compare.extent_map` (Predicate) exist as
`Reserved` phase classes today; activation accompanies implementation, not
this map. At implementation: flip to `Active` with an explicit
coverage-profile version/coverage migration — the current
`mirror-primitives-v1` profile does not establish diagnosed public
listed/cursor coverage, and unsupported/unresolved maps must ride reason
counters, never a diagnostic domain's binary shape. The `Physical` channel
records actual backend acquisitions after cache decisions (source-reuse hits
record nothing — that is the point of reuse); the comparator's
`compare_with_phases` times the interval evaluation per reached expression;
borrowed comparators keep detailed events via the existing forwarding rule.
`compare.inode_privacy` activates only with the composite profile's privacy
check; `effect.dedupe` belongs to L2 and stays reserved.

# Connections

- [Backing integration assessment](backing-integration0.sol61h.md): the
  commissioning assessment; this map is its recommended next decision, and
  its landing-map step 1 ("small interface checkpoint") is discharged here.
- [Fact-execution synthesis](fact-execution0-syn0.glm53max.md): the L1/L1.5/L2
  ladder and the source-verified common ground this map inherits; its Phase
  A+B is what this map makes concrete.
- [Early-facts exposure](early-views0.gpt61th.md): the delivered slice fixing
  the API0.11 baseline and the early-fact views both schedules now carry.
- [Standing sharing predicate](../comparison/reflink0.gpt6a.md): the
  normative refusal table, lifetime rules and conservative initial profile L1
  implements unchanged.
- [Dedupe/FIEMAP synthesis](../comparison/dedupe-fiemap0-syn0.glm53max.md) and
  its [Astra](../comparison/dedupe-fiemap0.gpt6a.md) and
  [Terra](../comparison/dedupe-fiemap0.gpt61tm.md) waves: the bounded storage
  stage selection, resource limits and fixture/campaign contracts; this map
  is landing-checkpoint-2-shape, not a new campaign.
- [Design index](/design/index.md): reading path.
