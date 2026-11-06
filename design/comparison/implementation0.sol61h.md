---
type: ImplementationDecision
title: Selected comparison recipes — API and acquisition checkpoint
description: Concrete finite recipe dispatch, ordinary and declared integration, bounded group-local source reuse, canonical sampled hashes, and retained-result boundaries before implementation.
resource: /design/comparison/implementation0.sol61h.md
status: proposed-implementation-checkpoint
generated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e501d51a0ffeW9KQp5XUZkbrZ2"
    title: Commissioned Sol high API and ownership checkpoint grounded in actual ordinary and declared acquisition, before production implementation
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Parent commission, explicit short XXH64 and full XXH3-128 choices, source reuse and verification requirements
  - resource: /tree/inspect/src/comparison.rs
    title: Comparator identity, pure facts, structural bypass and existing stat expressions
  - resource: /tree/inspect/src/acquire.rs
    title: Physical acquisition seam, masked views, call-local outcome cells and separate retained successes
  - resource: /tree/inspect/src/policy.rs
    title: Shape-time contextual choices, omission, terminal preservation and policy masking
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary staged acquisition and comparison, physical PairSlot paths and lane-local publication
  - resource: /tree/inspect/src/declared.rs
    title: Exact and census inputs, guards before comparison, facts enrichment and declared selection
  - resource: /tree/inspect/src/source.rs
    title: Joined acquisition cells versus cross-call successful cells and source cache leases
  - resource: /tree/inspect/src/prepared.rs
    title: Prepared facts, immutable selection and runtime-only binding
  - resource: /tree/inspect/src/selection.rs
    title: Per-entry semantic data and shared selection validation
  - resource: /tree/observe/src/lib.rs
    title: Physical observation ownership and existing no-follow metadata and link operations
  - resource: /tree/observe/src/resources.rs
    title: Existing buffer limits govern enumeration, not new readers or extent maps
  - resource: /tree/observe/src/error.rs
    title: Preservation of physical paths, operation names and original I/O causes
  - resource: /tree/compare/src/coordinated/state.rs
    title: Frozen policy and comparator identities, inherited context and data-only continuation
  - resource: /transfer/sync/src/coordinated/state.rs
    title: SyncParts v4 retains exact per-entry decisions inside its saved barrier
  - resource: /tree/api/src/lib.rs
    title: Existing public re-export seam
  - resource: /transfer/sync/src/listed/selection.rs
    title: Public listed executor currently selects and replays only stat comparison
  - resource: /measure/phases/src/lib.rs
    title: Actual acquisition decorators, phase outcome domains and reserved FIEMAP classes
  - resource: /tree/inspect/src/phase.rs
    title: Explicit worker diagnostic contexts and dispatch denominators
  - resource: /design/observation/returns0.sol61h.md
    title: Source-checked return and lifetime map, including coordinated clean-result retention
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Corrected comparison-only scope and application-selected composition
  - resource: /design/observation/extent-hashes0.gpt6am.md
    title: Canonical linear layout encoding, segmentation independence and XXH3 digest128 API
  - resource: /design/comparison/fail-fast0.gpt61t.md
    title: Sample mismatch rejection and required complete follow-up
  - resource: /design/comparison/reflink0.gpt6a.md
    title: FIEMAP representation, pagination and synchronization evidence; historical effect and privacy requirements are not adopted
verification:
  method: Read actual sources and the epic, its three children and separate Btrfs checksum ticket; Markdown and OKF check
  scope: API and ownership decision checkpoint only; no production edits, compiled prototypes, new kernel verification or performance measurements
---

# Decision and scope

At parent `23dffaa2`, follow the [commissioned brief](implementation-brief0.gpt6ax.md)
and keep the existing comparator/policy/result architecture.
Add a **finite, immutable built-in recipe** that can be chosen at shape time.
Inspection schedules its fixed stages; all comparisons remain pure. No general
fact registry, executable callback pipeline, traversal replacement or dedupe work.
The current size-plus-mtime default and `LegacyFull` schedule remain unchanged.

This is the requested review checkpoint, not a claim that the backend exists.
The starting `.beads/issues.jsonl` changes are unrelated and remain untouched.

## 1. Public recipe and selection API

Proposed public Rust types/signatures (field privacy omitted only for brevity):

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentPrefix { KiB16, KiB32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutPrefix { KiB64, MiB1 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentCheck {
    SampledHash(ContentPrefix), // XXH64 seed 0 -> full XXH3-128 seed 0
    FullHash,                   // full XXH3-128 control, no short filter
    ExactBytes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutCheck {
    SampledHash(LayoutPrefix),
    FullHash,
    Direct,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComparisonRecipe {
    stat: Option<StatChecks>,
    layout: Option<LayoutCheck>,
    content: Option<ContentCheck>,
}
impl ComparisonRecipe {
    pub fn stat(checks: StatChecks) -> Self;
    pub fn content_hash() -> Self; // sampled, 16 KiB
    pub fn layout_hash() -> Self;  // sampled, 64 KiB logical coverage
    pub fn exact_bytes() -> Self;
    pub fn direct_layout() -> Self;
    pub fn with_stat(self, checks: StatChecks) -> Self;
    pub fn with_content(self, check: ContentCheck) -> Self;
    pub fn with_layout(self, check: LayoutCheck) -> Self;
    pub fn identity(&self) -> SemanticId;
}
impl RecipeComparator {
    pub fn new(recipe: ComparisonRecipe) -> Self;
}
```

Nonempty constructors prevent a vacuous regular-file predicate. Selecting content
or layout always includes length equality, independent of optional stat checks.
`StatChecks` keeps its present parsing and meaning; `Option` avoids inventing an
empty public `StatChecks`. Symlinks always compare literal targets, not referents.
Selecting both layout and content means their conjunction, **not** byte equality
inferred from a layout mismatch. There is no automatic unsupported-layout fallback.

Add one defaulted method to the actual `Comparator` trait:

```rust
fn recipe(&self, shape: Shape) -> Option<ComparisonRecipe> { None }
```

`None` means today's `demand` + `compare` protocol, unchanged for existing custom
comparators and stat comparators. `Some` explicitly delegates the compatible leaf's
**complete meaning** to that built-in recipe; it is not an acquisition prelude
followed by an arbitrary extra comparator callback. `RecipeComparator` supplies
`Some(recipe)` and implements pure `compare` by evaluating that recipe over the
provided complete evidence. Forward the method through `Comparator for &M`.
There is no custom request-more protocol in this commission.

The contextual seams are:

```rust
impl<C> ShapeChoice<'_, C> {
    pub fn set_comparison(&mut self, recipe: ComparisonRecipe);
}
trait DeclaredSelection {
    // Existing methods remain.
    fn comparison_recipe(
        &self, context: &Self::Context, at: DeclaredEntryCandidate<'_>,
    ) -> Option<ComparisonRecipe> {
        self.comparator().and_then(|c| c.recipe(at.shape))
    }
}
```

Ordinary choices start with `lane.comparator.recipe(shape)`; `Policy::shape` can
replace this per entry using its existing inherited region context. Omission and
terminal preservation win over recipes. Declared recipe selection happens once,
with `comparison == NotAssessed`, before expensive work. A declared selector with
no comparator can still explicitly return a recipe. For declared omission, retain
the existing `comparator() == None`/recipe `None` meaning; recipe `None` with an
ordinary custom comparator continues using that comparator.

Example ordinary application: pass `RecipeComparator::new(
ComparisonRecipe::content_hash())` to the existing `TargetInspection`; in a
search-only region, call `omit_comparison`, and in a selected metadata-only region
call `set_comparison(ComparisonRecipe::stat(StatChecks::SIZE))`. These are actual
existing `Policy::shape`/`TargetInspection` seams, not a new app-facing runner.
Example declared application: override `comparison_recipe(context, candidate)` to
return content or layout only for eligible desired leaves; keep the current
`demand`/`check` ownership guards and `select` authority intact.

## 2. Finite evaluation and common pure facts

Use this **literal code order**, not a sorted collection of selected checks:

1. Admission, resolved shape and structural conclusion.
2. Size, then selected mtime, then selected mode; literal link for symlinks.
3. Selected layout sample, then complete layout if the sample matches.
4. Selected content sample, then complete content if the sample matches.

Only selected stages run. The first terminal difference, unsupported, unresolved
or error stops the recipe; later predicates are not evaluated to refine an unknown
conjunction. Full-only and exact alternatives skip the corresponding hash filter.

Implement an internal fixed enum `RecipeStage::{Cheap, LayoutSample, LayoutFull,
ContentSample, ContentFull}` and pure evaluator:

```rust
fn evaluate_recipe_stage(
    recipe: ComparisonRecipe, stage: RecipeStage, input: ComparisonInput<'_>,
) -> Result<StageDecision, CheckError>;
// StageDecision = Continue | Complete(Comparison).
```

This evaluator and `RecipeComparator::compare` use the **same borrowed facts**.
Extend `SideFacts`/`LiveFacts` with an optional compact `FileComparisonFacts`.
The concrete shape is:

```rust
pub enum Observed<T> { Ready(T), Unsupported(u32), Unresolved(u32) }
pub struct SampleDigest { pub covered: u64, pub xxh64: u64 }
pub struct FullDigest { pub covered: u64, pub xxh3_128: u128 }
pub struct FileComparisonFacts {
    pub binding: ObjectStamp,
    pub layout_domain: Option<LayoutDomain>,
    pub content_sample: Option<Observed<SampleDigest>>,
    pub content_full: Option<Observed<FullDigest>>,
    pub layout_sample: Option<Observed<SampleDigest>>,
    pub layout_full: Option<Observed<FullDigest>>,
}
pub struct PairComparisonFacts {
    pub layout_direct: Option<Observed<bool>>,
    pub content_exact: Option<Observed<bool>>,
}
// Add to SideFacts<'a>:
pub comparison: Available<&'a FileComparisonFacts>,
// Add to EntryFacts<'a>:
pub paired_comparison: Available<&'a PairComparisonFacts>,
// Add to SelectionChoice:
pub fn comparison_facts(&self) -> EntryFacts<'_>;
```

`ObjectStamp`/`LayoutDomain` are data-only observed bindings described below;
successful sample/full types have fixed named algorithms, not string algorithm
selectors. The frozen recipe supplies sample/profile meaning. Allocate stable
documented reason codes separately from today's physical-kind unsupported code.
`comparison_facts()` exposes reached comparison observations but no additional
cheap metadata beyond the policy's own mask. A present side with no reached file
observation still has `comparison == NotRequested`. Capability/instability outcomes are typed
observations translated into existing `Comparison::{Unsupported,Unresolved}` codes;
I/O failures retain `Error::Io`, never turn into false predicates.

Keep existing public `Demand`/`SideDemands` as the cheap metadata/link demand table.
Do **not** extend its boolean union into a profile-conflict resolver. The frozen
recipe generates concrete finite stage requests separately. Internally mask both
the cheap demand and the reached recipe observations when producing `EntryFacts`.
`SelectionChoice::facts()` still sees only its existing policy-requested cheap facts;
`comparison_facts()` adds the entry's own reached compact recipe observations.
It must never expose another lane's cached observations. `PreparedDirectory::facts`
retains its acquired-union contract, now including its own reached compact results.
No side-facts accessor opens a file or advances a reader.

This chooses compact comparison evidence, **not public maps**: full normalized maps,
descriptors, buffers and hashers never enter `LiveFacts` or a prepared result.
Direct-map equality is a paired observation; it does not require retaining both
whole maps in a public per-side field. Custom comparators without a recipe keep
their current cheap-fact interface; arbitrary application-defined staged predicates
are deliberately outside this finite first API.

## 3. Actual call-site changes and errors

### Ordinary

In `shared.rs::assess_admitted`, retain kind resolution and whole-batch
`Policy::shape`. Store the selected recipe on `Choice`. Union policy demand with
either the recipe's **cheap** demand or the existing custom comparator demand.
Keep the current batch cheap-acquisition phase and its error ranking.

In the existing comparison `indexed_map`, dispatch structural/omitted cases first;
otherwise call a shared internal `assess_leaf` using the frozen recipe, runtime
facts and the source/target **AcquisitionCell** references. It evaluates cheap facts,
then explicitly acquires/evaluates each reached expensive stage. Return the
comparison plus compact observation additions and merge those into `runtime` before
`Policy::select`. Selection validation and execution enrichment stay where they are.
Enrichment must preserve these compact additions explicitly, just as it currently
preserves legacy projections; no accidental loss through `acquire_pair` replacement.

The new shared helper's private contract is concrete rather than a new public
engine (the existing wrappers retain phase-context dispatch):

```rust
fn assess_recipe(
    recipe: ComparisonRecipe,
    input: ComparisonInput<'_>,
    cells: ComparisonCells<'_>, // compatible source/target &AcquisitionCell
    scratch: &ComparisonScratch,
    acquire: &impl Acquire,
) -> Result<RecipeAssessment, Arc<Error>>;
// RecipeAssessment owns Comparison plus optional source/target compact facts
// and optional paired facts; it never owns a reader, map or hash continuation.
```

`compare` currently builds logical `ComparisonInput` paths from roots and relative
names. Keep those as policy/comparison **error labels**. New I/O instead uses
`pair.source.path()` / `pair.target.path()`: target `physical_directory` can name
private staging, and an ordinary compatibility source can differ from its root.
Physical errors retain the actual failing physical coordinate and original cause;
application refusals use the logical target coordinate, as today.

### Declared

In `declared.rs::inspect_using`, freeze one recipe per compatible desired leaf.
`Exact` still performs exact lookups, never a directory scan. `TargetCensus` and
O-only inputs retain source `NotRequested`; they cannot acquire source comparison
facts. Acquire guard/expectation demands plus **cheap** comparator/recipe demands
in the existing batch phase. In the existing ordered per-slot loop:

```text
check_expectation -> selection.check(masked guard facts)
    -> assess_leaf(frozen recipe or custom comparator)
    -> selection.select -> validate interior
```

Thus guards for that entry precede all its content/FIEMAP observations. Do not move
the expensive request into today's pre-guard `comparison_demand` union. Preserve
the declared loop's existing ordering rather than silently adopting the ordinary
batch comparison schedule. Reject requested custom `NotAssessed` consistently
with ordinary inspection. Preserve compact observations during the final declared
execution-enrichment reconstruction too.

`LegacyFull` remains restricted to `StatKey`, including rejecting a shape-time
recipe override rather than accidentally enabling it after full comparison.
Structural differences, terminal preservation, omission and incompatible kinds
acquire no new evidence. Optional source failures stay call-local, fact/profile
specific and shared only by requesting lanes.

## 4. Observation backend, object binding and address domain

Put no-follow opening, descriptor checks, bounded positioned reads and FIEMAP ioctl
pages in new `tree/observe` modules. Extend the private `Acquire` seam with concrete
operations (`open_regular`, `read_at`, `fiemap_page`, `verify_regular`) so the
`Physical` decorator observes actual calls **after** cache decisions and tests can
count/fail them. Inspection owns hash continuation and request sequencing; pure
layout normalization/encoding can live beside the observed page vocabulary.

Use an opt-in `file-comparison` Cargo feature, propagated through public crates;
no default change. Hash dependency is `xxhash-rust` with `xxh64` and `xxh3`, behind
that feature. Initial logical-byte reading supports Unix no-follow descriptors;
unsupported platforms/features return a named unsupported result, not a following
open. FIEMAP support initially targets Linux **Btrfs linear mappings** only.

Open regular objects with no-follow, close-on-exec and nonblocking flags; the last
avoids hanging if a regular name becomes a FIFO before open. Fresh descriptor
metadata must identify a regular file and agree with the admitted cheap observation
on object identity, length and relevant modification/change stamps. Fresh pre/post
descriptor and final no-follow name checks surround partial/full observations and
reuse. Unexpected EOF, identity replacement or changed stamps yield
`Unresolved(ObservedChange)`, not equality or a silent retry. Preserve actual read,
open, stat and ioctl errors. No timestamp check claims an atomic cross-file snapshot;
caller-owned quiescence also covers relocation and other mapping changes.

For layout domains require descriptor-associated `STATX_MNT_ID_UNIQUE`, Btrfs
`fstatfs` type and filesystem identity from `BTRFS_IOC_FS_INFO`. Bind Btrfs object
identity with its subvolume ID (`BTRFS_IOC_GET_SUBVOL_INFO`) and inode. **The layout
domain excludes subvolume ID and `st_dev`; object identity includes subvolume ID.**
This admits cross-subvolume comparisons beneath one live mount even when Btrfs
reports different anonymous devices. A different unique mount ID is initially
unsupported, including separately mounted subvolumes and bind-mount aliases; do
not infer a shared live instance solely from equal UUIDs. Missing unique-mount-ID
support is unsupported for layout, not a bare-address fallback. This is a deliberate
first scope, wider than same-subvolume and narrower than arbitrary cross-mount.
Backend verification must check these ioctl/statx assumptions before advertising
the capability. An inaccessible capability is unsupported only for recognized
absence; permission and genuine I/O errors retain their causes.

Only `LAST` and `SHARED` flags are allowed; neither is hashed or required for a
match. `UNKNOWN`/`DELALLOC` are unresolved; encoded/compressed, inline/tail,
unwritten, unaligned, merged and unknown flags are unsupported. Normalize ordered
checked ranges, gaps and exact EOF, coalescing across pages. Use 256-record pages,
a progress check and a 4096-page full-query limit. A limit hit is unresolved, never
a successful partial digest. The initial layout profile always requests
`FIEMAP_FLAG_SYNC`: it may trigger writeback and block. There is no unsynchronized
positive-equality profile in this build, and SYNC does not establish pair atomicity.

## 5. Short/long hashing and bounded source ownership

Contents: read exactly `[0, min(length, prefix))` in bounded chunks while feeding
**both** `Xxh64::new(0)` and `Xxh3::with_seed(0)`. Compare short digests; mismatch
drops the counterpart long state without reading its suffix. On match continue
the existing XXH3 state through EOF and use **`digest128()`**. The full digest is
XXH3-128 of all logical bytes, including prefix; sparse files read as logical zeros.
The two states are never converted or replaced by a suffix-only digest. Empty and
short files finalize both after verified complete coverage, with no second read.

Layouts: use the [hash study's canonical layout encoding](../observation/extent-hashes0.gpt6am.md#canonical-layout-bytes-a-compact-hypothesis).
The short input
is the same encoding for the normalized virtual prefix `[0, min(EOF, bound))`,
with that coverage end as its encoded EOF. During the **same page/normalization
pass**, feed short XXH64 and the full XXH3 encoder. Crucially, do not finalize a
full-layout record at the artificial sample boundary: retain its one pending run
and any straddling raw extent tail, then coalesce on continuation. Finalize the
short encoder's clipped run/trailer only. This keeps the full digest identical to
unsampled canonical encoding and independent of sample/page segmentation. Merely
appending a sample-clipped record to the full stream would be wrong. A prefix query
can receive an extent extending past its logical end; this is bounded record
overfetch, not permission to scan the suffix. Unsupported evidence outside queried
coverage is not silently consumed as full supported evidence.

Share source observations through the existing call-local `AcquisitionCell`, not
`SuccessfulCell`/`SourceBatch`. Create one `ComparisonScratch` per joined ordinary
or declared call and pass it into leaf assessment. Source cells memoize compact
sample/full outcomes by typed profile; a complete content digest is independent of
the content sample size. In-flight mutable readers/hashers and direct source maps
are held by a **fixed bounded scratch cache**, keyed by the live source cell and
profile, with at most 8 idle entries and 1 MiB charged owned capacity. Keep the
workspace lock out of I/O; active references pin only their own state.

The first eligible counterpart creates source prefix state lazily. A matching
counterpart resumes it, obtaining a full source digest once; later compatible peers
reuse that digest, with fresh binding checks. A counterpart mismatch drops its own
reader/hashers promptly. A budgeted source prefix may remain for another peer,
but no source reader is opened if all peers reject cheaply. On idle-budget eviction,
drop the descriptor and partial hasher; a later full demand must explicitly reread
the prefix rather than pretending the short digest can seed XXH3. Count that reread.
Compact source summaries survive until the acquisition cells end; no live or
digest evidence crosses the inspection call through the successful-source cache.

This bounded cache is scratch ownership, not a scheduler or a filesystem cleanup
operation. Existing `indexed_map`/Rayon behavior remains. For W active leaf tasks,
cached descriptors are at most 8 and active paired readers at most 2W; each task
has at most two 64 KiB byte buffers and two FIEMAP pages. Direct source maps are
limited to 4096 normalized records; charge them against the same scratch budget.
If no cached source map fits, use a pair-local bounded map and reacquire for the
next peer. A map exceeding its per-map bound is unresolved, not truncated equality.
The resulting bound is idle scratch <= 1 MiB plus O(W) explicitly capped scratch,
and O(source names) compact summaries, **not** O(all counterpart map sizes).
W is actual synchronous execution width (1 sequentially, bounded by the current
pool and joining caller in the existing parallel map), not a newly invented pool.

`ExactBytes` uses bounded paired positioned reads and stops on a byte mismatch;
it rereads source bytes per eligible counterpart and does not retain whole bodies.
`Direct` compares normalized target runs against the bounded source map without
hash acceptance. These are collision-free controls under the same observation
assumptions. Hash recipes explicitly accept probabilistic, noncryptographic
equality; they do not mandate a direct second pass and provide no hostile-input
collision resistance.

## 6. Retained meaning, continuation and downstream boundaries

Add `comparison_recipe: Option<ComparisonRecipe>` to `Choice`, `EntrySelection`
and its semantic parts. `None` retains custom/legacy interpretation; a recipe is
data, never a reader or callback. The recipe identity includes version, selected
stat predicates, the two named seed-zero hash algorithms/widths, canonical layout
profile, SYNC/address-domain policy and sample parameters. `RecipeComparator` uses
that identity; policy-selected overrides are recorded explicitly per entry.
Applications must still bind their selection mapping/configuration into policy
identity and inherited context, as existing continuation already requires.

Saved decisions retain the recipe and final `Comparison`, **not digest witnesses**.
`PreparedDirectory` may retain compact reached evidence; `DirectorySelection` and
data-only continuation do not retain observed addresses or object bindings.
Reinspection regenerates evidence and must compare the complete semantic selection,
including recipe. Changing 16 to 32 KiB cannot silently reuse a saved interpretation.
Advance `SyncParts` from v4 to v5 because its saved barrier contains the extended
selection. Comparison `Parts` stays v3: its data schema does not acquire per-entry
selections or evidence, and its existing frozen identities/context bind meaning.
Do not rely on coordinated clean results to release evidence; they can be retained
as caller-selected `T`. Heavy scratch already ends at the joined acquisition boundary.

The [return-boundary assessment](../observation/returns0.sol61h.md#6-what-survives-inspection-acceptance-and-execution)
explains why these retained-data boundaries matter independently of clean status.
The public `reconcile_listed` executor remains stat-specific in this slice. Its
current bind replays stat comparison and must not be generalized by feeding it
discarded layout maps. The **declared inspection API** supports the new recipes;
changing listed refresh intents/retained-attribute semantics is separate work.
No `ManifestId` supplies file-content evidence. The Btrfs checksum ticket remains
research, especially for compressed/inline data; this implementation does not
pretend GET_CSUMS is a portable logical-byte hash provider.

## 7. Diagnostics, verification and landing sequence

Activate the implemented FIEMAP/extent diagnostic classes and add named sample/full
content/layout comparison classes, new open/read/check operations where necessary,
and count-only bytes, pages, SYNC calls, source full/sample hits and prefix rereads.
Time only reached pure expressions and actual physical calls after caches. Keep
feature-disabled recording compiled out; a selected stat-only recipe performs
zero new backend acquisitions. Version the phase class/coverage contract honestly.

Focused verification before broad integration:

- Both schedules: omitted, preserved, incompatible, size-rejected and mixed-lane
  controls have zero new reads/FIEMAP; declared guard rejection has zero expensive
  calls; exact names never introduce a listing. Physical staging-path regression.
- Both sample sizes; early mismatch, common header/late mismatch, equal, short,
  empty, sparse and permissions failures; full digest equals independent one-shot
  XXH3 vectors. Source sample/full reuse, budget-eviction rereads, profile isolation
  and no cross-call live-evidence reuse; late peer errors do not poison stat peers.
- Canonical layouts: split/coalesced/page boundaries, a run spanning sample end,
  holes/EOF, overflows, no progress, limit exhaustion and unsupported flags. Full
  sampled digest equals unsampled full digest. Domain mismatch is not Different.
- Real Btrfs where available: uncompressed reflinks versus independent allocations,
  compressed/inline unsupported results, cross-subvolume same-mount positive and
  separate-mount unsupported cases. Capability skips are explicit, not fake passes.
- Replacement/symlink/FIFO/truncation races, original causes, deterministic lane
  error selection, prepared masking and compact evidence after enrichment; saved
  recipe changes rejected on refresh/continuation binding.

Implement in coherent committed stages: recipe/semantic integration and test seam;
bounded observed readers plus canonical content/layout engines; actual two-path
integration and diagnostics; regression/measurement/docs. Keep the coordinated
provider version and exact internal pins coherent for the public API change.
Run formatting, default/all-feature and disabled-backend tests, strict Clippy,
Markdown/OKF checks, and bounded reproducible measurements of stat, full, sampled
16/32 KiB and exact controls, with all-match/early/late cases. Record bytes/pages,
reuse/rereads, rejection fraction, bounds and end-to-end cost without claiming equal
guarantees or a universal speedup. Parent joins this checkpoint before production
edits; a fresh commissioned Sol review follows implementation.
