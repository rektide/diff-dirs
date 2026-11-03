---
type: Synthesis
title: Pairwise backing as bounded evidence in the fact execution model
description: Independent evaluation of two fact-execution accounts, proposing typed scoped evidence, explicit lifetime contracts and gated snapshot-check integration.
resource: /design/observation/fact-execution0-syn0.gpt61th.md
status: proposed-synthesis
generated: { by: "model:openai/gpt-6.1-terra#high", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e60a79350ffezqPiG8ixrplNin"
    title: Independent synthesis, source checks and recommendations for fact execution and backing observation
  - resource: /design/observation/fact-execution0.gpt6am.md
    title: Astra's independent typed-fact, finite-stage, retention and fixture account
  - resource: /design/observation/fact-execution0.sol61h.md
    title: Parent's independent model, performance expectations and natural retirement hypothesis
  - resource: /doc/architecture/README.md
    title: Maintained ownership, immediate-batch and traversal contracts
  - resource: /tree/inspect/src/acquire.rs
    title: Actual typed demands, masks, physical seam and acquisition ownership
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary staged and LegacyFull schedules and selected execution inputs
  - resource: /tree/inspect/src/declared.rs
    title: Declared guard, acquisition, check and selection sequence
  - resource: /tree/inspect/src/comparison.rs
    title: Comparison semantics, structural conclusions and borrowed forwarding
  - resource: /tree/inspect/src/policy.rs
    title: Policy-specific fact masking and selected execution demand
  - resource: /tree/inspect/src/prepared.rs
    title: Published live fact union and separately owned semantic selection
  - resource: /tree/inspect/src/selection.rs
    title: Comparison coverage and Different-only diff projection
  - resource: /tree/compare/src/coordinated/mod.rs
    title: Joined groups and consumer-controlled prepared-result retention
  - resource: /support/filesystem/tests/btrfs.rs
    title: Existing clone smoke tests and skip behavior
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Historical FIEMAP semantics, kernel evidence and narrower original scope
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Previous relation-fixture and campaign synthesis, including historical corrections
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Previous finite-phase and filesystem mechanism proposals
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Previous mechanism-effect separation and topology-sensitive reset analysis
verification:
  method: Read both commissioned accounts fully and inspect named current code and prior research; Markdown and provenance check
  scope: Proposed design only; no implementation, kernel re-verification, tests, benchmarks or privileged operations
---

# Decision in brief

**Build a selectable read-only counterpart-backing question inside the existing
fact/consumer/execution model, not a separate filesystem-query framework.** A
feature-gated typed extent fact, a directly usable bounded physical reader and a
pure pair evaluator are complementary. The architectural issue is not where to
put an ioctl: it is how a potentially large, volatile observation participates
in demand, masking, selection, publication and bounded concurrent execution.

I recommend designing **two explicit exposure lifetimes from the outset**, but
implementing only the ones required by the first consumer: comparator-local
evidence for the read-only check, and retained typed facts where a policy or
published consumer explicitly requests them. Both use the same typed fact view
and acquisition context, not separate lookup APIs. This is more ambitious than
always retaining every requested map, but narrower than a new scheduler or generic
lifecycle framework. If this exposure distinction cannot be expressed without
changing existing fact promises, first retain the facts honestly and treat bounded
coverage as a known limitation—not silently discard a published union.

This is a design recommendation, not authorization to implement it. Actual
cross-subvolume snapshot support and a truthful tree-level report are acceptance
conditions, not assumptions inferred from the presence of a comparator.

## Independent accounts: convergence and real tensions

The [Astra account](/design/observation/fact-execution0.gpt6am.md) is strongest
on concrete existing schedules, errors, batching, source reuse and the important
fact that a hard budget can make coverage depend on parallel admission. Its
retained-facts-first proposal is honest about current public exposure. Its
weakness is that eager retention can make a useful wide-directory check fail its
budget even though each pair could have been answered with bounded working memory.
Measurement alone cannot make that semantic tradeoff disappear.

The [parent account](/design/observation/fact-execution0.sol61h.md) better
articulates the larger objective: cheap questions stay cheap, observations serve
consumers and resources retire at their last necessary use. Its proposed receiver
release and compact results are the right target for check-only operation. But
"last comparator/policy use" is not currently identical to the end of a
prepared-fact promise, nor does it alone specify how all-batch acquisition, shared
cells and retained peers stop owning maps. This needs an explicit exposure and
ownership design rather than an assumption about RAII.

Both independently support typed fields and a direct reader, one finite
post-metadata request, no callback I/O, existing ownership boundaries, explicit
unsupported results, cross-subvolume identity, and direct-subvolume fixtures.
Neither claims implementation or measured speed. I agree with that common ground.
The older [proof account](/design/comparison/reflink0.gpt6a.md) contributes
specific soundness cautions, but its same-subvolume profile and its older listed
implementation claims are not current authority; the [prior synthesis](/design/comparison/dedupe-fiemap0-syn0.glm53max.md)
records later listed-path corrections. Its proposed effect campaigns remain
separate from this read-only commission.

## What the code actually constrains

* [`Acquire`](/tree/inspect/src/acquire.rs) is private, with typed fields and
  per-cell cached results, not a public provider registry. `Demand::FULL` means
  today's attributes and literal links; it must not grow into an automatic
  expensive-fact request. Original hints live in cells while `LiveFacts` carries
  resolved kind and origin; preserving more hints is a distinct layout change.
* [`Policy::select`](/tree/inspect/src/policy.rs) sees **policy-masked** facts,
  not arbitrary comparator facts. But [`PreparedDirectory::facts`](/tree/inspect/src/prepared.rs)
  uses `EntryRuntime::view`, which exposes the acquired demand union. If extent
  comparator demand is simply unioned there, dropping it before publication
  changes the new field's promised semantics. Conversely, a separate ephemeral
  comparator mask designed for the new family need not expose maps to policy or
  publication when those consumers did not request them. Document that difference.
* Ordinary staged inspection acquires the whole batch then compares it, and
  validates selections before selected execution enrichment. `LegacyFull`
  instead does full observation **and comparison per name** inside `indexed_map`,
  then shapes/selects. Replacing this with one batch-wide post-metadata phase
  changes the ranking of observation and comparison failures. Preserve that
  compatibility schedule, including per-name ranking, or explicitly specify and
  obtain agreement for a changed contract. A finite per-entry expensive stage in
  the legacy branch is compatible with the concept of one bounded phase; it need
  not be one global barrier.
* Declared inspection has its own route guards, Exact/census lookup, expectation
  check and ordered check/compare/select loop. It currently dispatches comparison
  separately and does not contain ordinary's explicit requested-`NotAssessed`
  refusal. Share a small dispatch/validation primitive only where error mapping
  and guard order remain intact. Do not accidentally move extent I/O ahead of an
  expectation or guard failure merely to unify code.
* Execution already requests additional inputs **after selection**, before
  publication; it owns effects separately. This is not evidence for a new
  overarching assessment/execution object. Note that both ordinary and declared
  paths reacquire/replace runtime fact values during enrichment; an extent
  implementation must preserve any promised fields and leases during that step.
* [`DirectorySelection`](/tree/inspect/src/selection.rs) counts unsupported and
  unresolved separately, but only `Different` populates the ordinary diff. A
  policy that supplies legal actions is necessary, not sufficient: a consumer
  of difference-only traversal can lose unknown leaves and even clean groups.
  Use an appropriate all-group/coverage projection or extend the reporting seam;
  prove unknowns and clean coverage survive end to end. A raw `DirDiff` is not
  a completeness report. The coordinated API documents delivery of clean groups
  and allows consumer-held prepared results, so retained outputs matter too.

## Predicate and end-to-end contract

Name the relation in a versioned `SemanticId`: corresponding logical-range
backing within a specified live Btrfs address domain and representation profile,
including EOF, holes, flags and synchronization. `Different` means this relation
is known not to hold; it **does not say bytes differ**. `Equal` is conditional
evidence for this predicate, not private receiver ownership or permission to
mutate. Matching empty/all-hole files are vacuous, not allocated shared bytes.
SHARED alone names no counterpart. Same inode and receiver `nlink > 1` are not
automatic failures of raw backing correspondence; privacy and metadata are
separate policies. Whether an additional SHARED requirement belongs in the first
profile remains a kernel-evidence decision, not a substitute for pairwise mapping.

A hypothetical selected check proceeds as follows:

1. Bind roots and admit names using the existing route/shape rules. For a paired
   compatible regular file, request metadata; omitted, structural and size-mismatch
   cases avoid mapping. Define symlink and one-sided semantics explicitly rather
   than calling them shared file data.
2. A pure default-none request identifies a finite logical range/profile and
   sync choice. The physical layer opens admitted **physical** coordinates with
   suitable no-follow/binding checks—not display paths supplied to the comparator.
   A directly usable reader and inspection call the same bounded mechanism.
3. Reader returns an owned immutable observation with scope, EOF, map and outcome;
   distinguish not requested, supported empty map, unsupported representation,
   incomplete/budget-unresolved and genuine I/O error with its cause. Fixed-page
   pagination needs checked arithmetic and progress. No implicit second lookup or
   repeated request-more-facts loop in `compare`.
4. Pure comparison merges supported ordered intervals independent of segmentation,
   clips at EOF and handles holes explicitly. The old kernel research reports that
   compressed mappings can hide decompressed offsets and inline physical zero is
   not an ordinary data address; do not grant a positive proof from those tuples.
   This synthesis has not reverified kernel source.
5. A read-only policy selects legal nonmutating actions, preserves directory
   descent and carries `Equal`, `Different`, `Unsupported` and `Unresolved` plus
   reasons into an observable complete/incomplete coverage report. Selected
   execution demand and whole-batch validation remain where they are. No sync,
   JW default, dedupe or install action changes follow from this check.

Snapshot pairs can be in different subvolumes with equal inode numbers. Establish
the **same live address domain** and distinguish objects by a subvolume-qualified
identity from opened descriptors. Neither equal `st_dev` nor copied filesystem
UUID alone proves this in all mount/clone configurations. A first narrowly verified
domain is acceptable only if it actually covers the promised cross-subvolume
snapshot case; uncertain aliases should be unsupported. Determine exact domain
discovery against current kernel interfaces and real fixtures before claiming it.
Preserve existing independent route/device authority.

`FIEMAP_FLAG_SYNC` may cause writeback and failure; it is not an invisible
read-only no-op. The prior proof recommends SYNC for live-data proof; a nonflushing
profile needs a separately justified stable/flushed premise or an unresolved result.
Pre/post descriptor stamps and no-follow checks detect some races but do not make
two maps atomic or fence subsequent writes, dedupe and relocation. State caller
stability and time scope; serialized decisions are history, not reusable proof.

## Lifetime and performance: a contract, not a counter

There are three distinct events: last semantic use, last owner release and
allocator reuse. A final `Arc` drop can release a budget lease; it does not prove
the process RSS falls. Charge capacity and other bounded resources while owned,
including results handed to consumers. Budget enforcement and optional diagnostic
events are separate; avoid per-extent atomics, a done/gone registry and universal
retirement instrumentation unless evidence justifies them.

My preferred first check-only implementation should retain **compact comparison
outcomes**, not whole receiver maps after each bounded unit of assessment. A
policy-requested map remains visible until its policy use ends, and a deliberately
published map remains valid for the prepared object's lifetime. This is a new,
explicit lifetime distinction for the new family, not permission to change current
fields. A shared source map can stay for a joined group when reused; references in
acquisition cells must actually be removed or scoped, not merely removed from
the comparator's local variable. The whole selection can still be completed and
validated before effects; pair/chunk assessment does not imply chunked effects.
If policy asks for maps across the batch, its visibility necessarily raises the
peak and limits early retirement. If API design cannot distinguish these demands
cleanly, first retain the union and document limits rather than falsely promise
streaming.

| Scale | Required evidence and tradeoff |
| --- | --- |
| Feature absent | No extent fields, native dependencies, budgets or extra stage in the default build; inspect representative struct sizes and build graph. |
| Enabled, stat selected | No FIEMAP opens, allocations, ioctls or budget reservations; measure extra field size and dispatch separately. Cargo feature unification means enabled layout can spread. |
| Pair | Cheap mismatch first; bounded pages, descriptors and vector capacity; linear merge, but kernel backreference and writeback costs can dominate. A direct paired streaming checker could use only two pages; use it as a mechanism/comparison option, not a hidden I/O comparator. |
| Wide batch | Current all-batch acquisition can peak at the sum of all maps before first comparison. Retaining typed maps preserves flexibility but can exhaust a budget on otherwise individually answerable pairs. Incremental assessment adds scheduling/error-order work; batch policy map access limits savings. |
| Source to many | Share a donor map within an admitted stable group when profiles agree; count its capacity once and comparisons per lane. Reuse can increase peak/lifetime versus rereading. Different ranges, SYNC modes or limits need explicit compatible-demand union or distinct acquisitions; do not let a peer's stronger observation leak through masks. |
| Parallel jobs and results | Bound aggregate active **and retained** maps, page buffers and descriptors, not only idle cache or workers currently in ioctl. Caller-held prepared objects can indefinitely hold leases; specify that backpressure/coverage consequence. |
| Whole operation | Measure coverage and reasons beside wall time, CPU, opens, pages, allocations, capacity high-water, retention and cancellation. Smaller map memory may cost more reopens; SYNC or unsupported compression may dominate. No improvement follows from the model alone. |

Use per-file hard limits and a shared operation capacity owner with leases. Never
wait indefinitely for permits while holding maps that can only be released after
the blocked batch finishes. Nonblocking refusal can return `Unresolved(Budget)`;
it bounds memory but parallel races can determine which paths get answers.
Deterministic ordered reservations or fixed per-job shares improve repeatability
at utilization and coordination cost. Reserve atomically before growth, including
allocation-failure rollback; avoid partially charged allocations and permit
leaks on cancellation. State whether the cap counts scratch, vectors, Arc headers
and descriptors; it is not an RSS guarantee. If a large map is individually
over-budget, a direct streaming comparison may still answer it, but source reuse,
policy map access and error precedence differ—measure before selecting it.

Do not put maps into `SuccessfulCell`'s cross-call cache: metadata success reuse
is not a stable mapping fence. Within one joined scope, profile-aware shared
outcomes are plausible. Owned or external writes, remaps and changed source phases
invalidate the assumptions; generation numbers alone do not fence the filesystem.

## How much refactoring, and what not to do

**A narrow lifecycle change is justified; a schedule rewrite is not yet.**
Specify exposure and release alongside the new fact family, then implement a
bounded per-pair or small-chunk assessment path only where it preserves the
existing batch and error contracts. A shared pure request/dispatch helper is
worthwhile if it removes actual duplication and preserves ordinary/declared
guards, attribution, masks, diagnosed dispatch and selected execution demand.
Do not invent a generic assessment engine, public registry, new frontier,
per-map state machine or consolidated effect owner to prepare for one fact family.
If preserving legacy ordering prevents a common schedule, keep two orchestration
branches over shared primitives. Budget-induced differences in the *new* mode
need their own explicit contract; do not assert that they preserve pre-existing
error precedence automatically.

Alternatives worth retaining: (1) always publish the union, simple but potentially
poor wide-directory coverage; (2) stream pair-only evidence, lowest memory but
less reuse and no map visibility; (3) explicit policy/publication demand with
comparator-local evidence, the recommended balance. No general type-erased fact
registry is needed to choose among them. Avoid adding storage to every stat-only
entry when feature-off, and do not equate an optional Cargo feature with zero
overhead when it is enabled.

## Acceptance gates and human decisions

No setup or tests were run in this writing task. For later authorized work:

1. **Contract gate:** settle semantic identity, supported domain, sync and
   unknown reporting; exercise fake outcomes through ordinary staged,
   LegacyFull and Exact paths, masking, errors, source sharing, borrowed
   forwarding, enrichment and batch validation. Include real traversal output
   for unknown-only, clean and differing directories. Prove no mutation.
2. **Mechanism gate:** synthetic pages cover differing segmentation, sparse
   and EOF tails, malformed/overflow/nonprogress, flags, page and memory limits,
   error attribution, race injection and lease cleanup. Check feature-off and
   enabled-stat configurations, layouts and zero probe calls.
3. **Real-relation gate:** on an explicitly owned Btrfs scratch parent, use
   narrowly scoped sudo only for setup/cleanup where needed. Real subvolume
   snapshots, separate equal-byte copies, independently shared third-party pairs,
   partial CoW and shifted offsets must establish topology independently of the
   evaluator's boolean. Include empty/holes and unsupported compressed/inline,
   cross-domain and identity cases. Existing [loop smoke](/support/filesystem/tests/btrfs.rs)
   checks clone bytes, inode and CoW; its printed skip returns normally and is
   not evidence this relation matrix executed.
4. **Resource and performance gate:** measure pair, wide batch, multiple lanes,
   active jobs and consumer-held outputs; include refusal, cancellation and
   release tests, deterministic versus concurrent coverage, and diagnostics-off
   timings. The [prior comparison](/design/comparison/dedupe-fiemap0.gpt61tm.md)
   and [mechanism study](/design/comparison/dedupe-fiemap0.gpt6a.md) correctly
   warn that fixture resets must recreate sharing relations and fanout, not just
   identical bytes. Never compare different postconditions as equivalent speed.

Use per-directory/inode compression policy before **new writes**; subvolumes do
not each get independent filesystem-wide mount options. Verify actual flags and
representation: incompressible writes may remain uncompressed, small files may
be inline, and a snapshot retains inherited extents rather than recompressing them.
Use an owned loop filesystem only if separate filesystems or mount policy are
needed; retain the existing guardian rig rather than assuming a bespoke installed
capability helper is required.

Human decisions: authorize the bounded read-only capability and its output surface;
choose whether observational SYNC is acceptable; decide whether parallel-budget
coverage may vary or must be deterministic; and decide whether external consumers
need published maps or only relation results. Technical recommendations, subject
to verification, are typed facts with explicit exposure lifetimes, same-domain
snapshot evidence, conservative flag handling, nonblocking resource refusal and
no effect/default changes. Domain identification, flag/SHARED semantics, exact
public signatures and budget defaults are unresolved engineering questions—not
decisions this document can settle by analogy.
