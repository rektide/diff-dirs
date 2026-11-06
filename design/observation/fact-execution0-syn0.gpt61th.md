---
type: Synthesis
title: Pairwise backing as bounded evidence in the fact execution model
description: Independent evaluation of two fact-execution accounts, proposing typed scoped evidence, explicit lifetime contracts and gated snapshot-check integration.
resource: /design/observation/fact-execution0-syn0.gpt61th.md
status: proposed-synthesis
generated: { by: "model:openai/gpt-6.1-terra#high", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies deduplication was a misunderstanding and comparison alone is intended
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
  - resource: file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md
    title: Human-directed fan-out dedupe and held fingerprint ideation and its claims
  - resource: file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md
    title: Single-destination extent-same benchmark and stated limitations
  - resource: file:///home/rektide/src/bolderfs/experiments/extent-same-bench/esame.c
    title: Benchmark payload construction, single-destination ioctl and fixture verification
  - resource: file:///usr/local/src/linux/Makefile
    title: Local kernel source version, 7.3.0
  - resource: file:///usr/local/src/linux/fs/btrfs/reflink.c
    title: Btrfs remap preparation, writeback and extent-same call path
  - resource: file:///usr/local/src/linux/fs/remap_range.c
    title: Generic dedupe folio comparison and per-destination result handling
  - resource: file:///usr/local/src/linux/fs/ioctl.c
    title: Dedupe ioctl page bound and userspace copy behavior
verification:
  method: Read both commissioned accounts fully, inspect named current code and prior research, and trace dedupe in local Linux 7.3 source; Markdown and provenance check
  scope: Proposed design only; local source is not proof of the running benchmark kernel; no implementation, new tests, benchmarks or privileged operations
---

> **Scope correction, 2026-11-06:** There is no intent to perform deduplication;
> `FIDEDUPERANGE` and verify-and-merge were a misunderstanding. Effect ideas below
> are historical, not a proposed future stage or decision. See the
> [comparison-only direction](equality-checks-pitch0.gpt6ax.md).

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

## Resolution strategies: what question is actually answered?

The accounts above describe the FIEMAP predicate but underdevelop the broader
resolving strategy. The [JW braindump](file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md)
adds held fingerprints and source-to-many verify-and-merge. These are meaningful
possible levels of the same observation → assessment → selected work → receipt
pipeline, **not** interchangeable implementations of one equality question.
They should be selectable compositions, not an automatic ladder every file pays.

| Strategy | Input and acquisition; domain and group | Predicate / receipt; result and lifetime |
| --- | --- | --- |
| Metadata filter | Existing kind, size and requested attributes; one source fact reused across admitted targets. All supported filesystems. | Known unequal size rules out equal whole-file bytes and the chosen equal-EOF backing relation. Equal stat is only a candidate, never a content or sharing proof. Errors retain causes. Ordinary retained stat facts follow existing cache/stability contracts. |
| Held layout fingerprint | Canonicalized supported FIEMAP intervals, logical offsets, addresses, holes, flags and EOF, hashed with versioned domain/profile; calculate while reading pages, then hold a compact fingerprint per source and candidate target. Source-to-N amortizes source acquisition/hash. Same verified live filesystem address domain only. | Unequal complete fingerprints reject identical normalized layouts; equal hashes are candidates, not collision-free proof. Equal supported maps can instead be checked interval-by-interval to establish the conditional backing relation. Independently allocated equal bytes normally have different layouts; unsupported or incomplete maps yield unknown, not mismatch. Reuse only while object, mapping, domain and observation profile remain stable; writes, remap, dedupe, relocation, changed mount/domain or ambiguous lifetime invalidate. A retained fingerprint cannot turn a stale map into proof. |
| Held content digest | Hash bytes through an explicit bounded streaming reader, or capture a digest in a trusted producer/receive pipeline under a defined logical-byte contract. Reuse a source digest across N; content digests can compare across address domains if algorithm, canonical byte range and trusted binding match. | Different complete same-algorithm digests reject byte equality; matching digest is a candidate unless the consumer explicitly accepts a named collision-risk contract. It says nothing about backing or prior sharing. Bind to object/version, EOF and observation time; a receive-time digest identifies bytes received, not automatically subsequent file state. Unavailable digest falls back only by explicit policy; I/O errors remain errors. Persistent digests need a trustworthy immutable object/version or fresh verification, not just stat stamps. |
| Direct corresponding FIEMAP | Supported descriptor-bound maps or streams plus verified live address domain; one source can be shared within one stable group. | Interval-normalized address and hole comparison gives the conditional **backing** result above. Different means different backing, not different bytes; unsupported encoding or unverified domain is unknown. Maps are observational evidence and are invalidated by mapping-changing activity. No effect is authorized. |
| Authorized dedupe verify-and-merge | Selected source range, N separately authorized destination ranges and bound writable objects on one supported filesystem. Prepare/validate authority and compatible range geometry before calls. | Kernel compares actual ranges and may remap matching destinations; success is an **effect receipt** for the established range, not proof of prior sharing or a read-only comparator. `DIFFERS`, unsupported and per-destination errors remain distinct. Partial changes may precede failure; record per-range/lane progress, invalidate affected layout evidence even on uncertain attempts, and do not infer whole-file success from a partial range. |

Hash-of-layout is useful for repeated lookup and cheap candidate grouping, but it
does not eliminate the first map read or establish equivalence from hash equality.
Canonicalization must coalesce semantically equal contiguous mappings before
hashing or harmless extent segmentation creates false negatives. Physical location
may move independently of bytes, and equal logical bytes with different extents
are not a layout match. Conversely a content digest is independent of physical
placement and cannot establish sharing. A filesystem checksum-tree-derived
fingerprint is a **research alternative**, not a drop-in content digest: privilege,
compression, holes, NODATASUM, offset mapping, encoding and stability must be
established; checksums of physical storage are not automatically canonical
digests of logical file bytes. No `TREE_SEARCH`-based guarantee is established here.

For the requested snapshot check, prefer metadata eligibility → supported direct
FIEMAP correspondence → truthful relation report. A streaming normalized layout
hash can be evaluated when repeated source-to-N comparisons justify it, with a
direct interval check for positives. A content digest answers a different useful
question—whether independent candidates plausibly contain the same bytes—and may
filter a future reclaim operation, but building or persisting a digest inventory
is not a prerequisite for a pairwise backing check. Do not require byte equality
before comparing backing or treat a digest mismatch as an I/O failure. Declining
unsupported evidence produces incomplete coverage unless a separately selected
stronger resolver can legitimately answer the **same** question.

### Fan-out: useful, effectful, and not already implemented

`FIDEDUPERANGE` can make a valuable one-source-to-many verification-and-reclaim
operation: choose candidate peers from an admitted joined group; partition by
verified source object, filesystem, range/offset and authorization; validate
each destination, aliases, writable bindings, route and fallback **before any
effect**; then issue bounded destination chunks. A differing destination may be
reported without action, or an independently authorized policy can choose a
replacement/fallback. An unsupported destination is not a mismatch. A hard
failure or interruption must return the actual completed and uncertain range/lane
receipts; it cannot roll back earlier destinations or assert all-or-nothing.
No automatic clone fallback, dedupe, native refresh or JW behavior is selected.

The existing coordinated `next_group_prepared` can collect per-lane live
preparations and has a group control window; its lowering callback is explicitly
pure, has unspecified order and can precede later lane failures. It is therefore
**not** the place to issue fan-out ioctls. A later authorized executor could
collect the group, build validated source-to-N requests after lane outcomes are
known, perform them under explicit physical effect binding and join results
before advancing the relevant group barrier. This needs a real cross-lane
selected-work/authority representation, bounded live descriptor/request ownership,
per-lane/range receipt and partial-failure/continuation semantics, plus a decision
about how a failed lane affects healthy peers. Existing per-lane preparations,
source reuse and barrier help, but they do not already supply this fan-out effect
or turn a comparison selection into an effect grant. Decide whether the current
sync owner can express these obligations before designing a wider scheduler.

On the inspected local 7.3 source, [`ioctl.c`](file:///usr/local/src/linux/fs/ioctl.c)
limits the entire request to `PAGE_SIZE`; with a 4 KiB page, 24-byte header and
32-byte destination entries this is 127 destinations, **not a universal 127**.
The generic [`remap_range.c`](file:///usr/local/src/linux/fs/remap_range.c)
clamps one request to 1 GiB, continues after ordinary per-destination errors, and
initializes all entries to SAME/zero before its loop. A pending fatal signal can
break that loop: an unprocessed SAME/zero is not a successful nonzero range.
More subtly, this version writes `bytes_deduped = len` after any nonnegative
per-destination return, rather than the returned progress, so that field alone
is not a reliable universal full-coverage proof. A zero-length request has no
coverage. The ioctl can also fail copying results back **after** effects, leaving
outcomes uncertain. Investigate supported kernel behavior and design conservative
receipts, chunking and postcondition checks before relying on multi-range full
coverage; never extrapolate one destination's success to its siblings.

### Reconciling the benchmark's mechanism claim

The [benchmark README](file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md)
and braindump state that differing extents are refused by checksums without data
reads. That explanation is **not supported by their timing** and conflicts with
the local 7.3 source path: Btrfs [`reflink.c`](file:///usr/local/src/linux/fs/btrfs/reflink.c)
calls generic remap preparation, which writes/waits and, for non-DAX dedupe,
obtains folios and executes `memcmp` until the first mismatch. Folios can
already be cached; a page-cache access need not cause physical disk I/O. The
observed ~1.6 µs 4 KiB mismatch and 4 MiB differing-first-block case therefore
cannot distinguish checksum rejection from early cached-byte mismatch. The code
constructs variant PRNG data and uses `dest_count = 1`; the retained results
are one host's single-destination benchmark on Linux 7.1, not proof of 127-way
speedup or of 7.3 behavior on that running kernel. It also uses incompressible
payloads under a compressed mount: it does not establish compressed-extent
coverage. The measured comparison and cost patterns remain useful bounded
observations; source version and cache/writeback conditions belong beside them.

The prior [FIEMAP/dedupe synthesis](/design/comparison/dedupe-fiemap0-syn0.glm53max.md)
is consistent with this distinction and highlights relation-aware resets.
Before any future performance claim, measure actual fan-out versus equivalent
single-destination calls, hot and cold/dirty states, matching, early/late
mismatches, fragmentation and outcome coverage; separately validate topology
and compression. Do not conduct that benchmark as part of this design wave.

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
