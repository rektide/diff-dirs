---
type: ReviewResponse
title: "Last call on RFC2: what does a smaller walk still let us say?"
description: "A response to Carbon's leans: move the cross-tree experiments forward, separate requests from evidence of coverage, and test the return contract before fixing its Rust shape."
resource: /design/architecture/post-013-fronts-response0.gpt63a.md
status: proposal
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-14" }
sources:
  - resource: "opencode://ses_d91e561fcffexje7cNrE7ZXVJa"
    title: "Operator requests pushback on Carbon's leans and final architectural considerations before committing to a direction."
  - resource: /design/architecture/post-013-fronts-and-leans0.gem4ch.md
    revision: 7cfe2841
    title: "The choices and revised priority order under discussion."
  - resource: /design/architecture/correspondence-and-returns-rfc2.gem4ch.md
    revision: 94bbe775
    title: "Concrete correspondence, hybrid manifest, return and auxiliary-evidence proposals."
  - resource: /design/architecture/assessment-first-zoomed-out0.gem4ch.md
    revision: 71daea1b
    title: "Carbon's five alternative architectures and the physical-declining argument."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    revision: bb2e2d33
    title: "Pick Two, sparse layer linking, a publisher and substitutable returns."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    revision: 1186a0e9
    title: "Earlier request for a borrowed selection result and a return fold."
  - resource: /design/architecture/jw-native-evidence-rfc0.gem4nh.md
    revision: d22a1b78
    title: "Projected command costs and the proposed tracked and ordinary dirty-set applications."
  - resource: /tree/inspect/src/observation.rs
    revision: 175c9c22
    title: "Input resolution, pre-lookup states, group slots and lane-local views."
  - resource: /tree/compare/src/walker.rs
    revision: 175c9c22
    title: "Accumulator placement and the distinction between presentation, commitment and return."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 175c9c22
    title: "Shape of the live sealed operations versus the read-only preview."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 175c9c22
    title: "Publication, staged accounting and failure after publication."
  - resource: "file:///home/rektide/src/jj-waltz/design/performance/slice5b-cutover-comparison0.gem4nh.md"
    revision: f1fd1a4f
    title: "W6 tracked replacement controls, timing boundaries and separate captures."
verification:
  method: "Compared the proposal texts with the 0.13 source and prior measurement records. The examples below are design counterexamples and proposed experiments."
  scope: "No new runtime or performance claims; no implementation or acceptance decision."
---

# Last call on RFC2: what does a smaller walk still let us say?

I like [Carbon's leans](post-013-fronts-and-leans0.gem4ch.md) better than
the initial five-slice plan. **I'd move the Front C experiments to the
front, keep their API changes at the back, and split B1 in two.** I would
also qualify my own earlier recommendation for a generic writer fold.

JW gives us an excellent way to tell whether we've made the common case
expensive. It is a poor way to discover what a directory library could be
for. In particular, JW already knows which tree it wants. The interesting
new users may be walking trees **in order to decide what they want**.

## B · A work list is not a coverage argument

**Yes to early admission.** Sort the [existing lightweight listing entries](../../tree/observe/src/listing.rs#L220-L245)
by borrowed name, retain their relative metadata access and cached facts,
then allocate a donor cell if anyone needs it and a target cell only for
an admitting target. A admits `x` and B prunes it: there's no reason to
build B's cell just because the row survived. Try the two-way merge and a
sparse N-way control. Keep the source-only fast path.

The [8,154 requests](../performance/cutover-log0.gem4nh.md#entry-8--slice-5a-diff-dirs-0130-whole-engine-cutover--complete-legacy-retirement-2e2ec856)
are a whole-arm count on [512 rejected siblings and a small payload](../../perf/operation/src/bin/stream-guard.rs#L1128-L1205),
not 8,154 proven avoidable allocations. Vary **rejected width at fixed
admitted work**. Measure the slope in requests, bytes, CPU and peak handles.
Keep all-admitted wide and tiny-directory controls. I wouldn't demand literal
zero percent wall-time change on a noisy host. I would demand no gratuitous
new acquisition on the common path.

**Yes to exact routing into a physical subtree. No to promising `O(dirty)`
from the variant.** Consider one query with two receivers:

* S, A and B previously agreed. S changes `docs/a`. Only B acquires an
  extra `cache/local` inside a selected mirror. The donor's change list is
  identical in the world where B acquired that file and the one where it didn't.
* An exact route to `docs` followed by a physical walk can correctly answer
  “refresh `docs`.” Nothing seen on that walk distinguishes the two worlds.
  It cannot answer “both mirrors are satisfied.” Even for `docs`, one
  dirty name can cause a million-entry physical listing.
* A second example: two identical JJ trees, a receiving file with a different
  mtime, and a refresh predicate that includes mtime. An empty tracked tree
  delta needn't imply the same work as the [selected refresh predicate](file:///home/rektide/src/jj-waltz/docs/reseed.md#one-off-use).
  Reusing content identity can still be a fine *different* contract.

Call the primitive **focused traversal**. Price it as routing and lookups +
entries enumerated in reopened regions + requested evidence and effects.
An external producer can narrow that cost. To claim full equivalence it must
also account for relevant changes on **each** side, membership and policy
changes, deletions and both ends of moves, from an appropriate baseline.
On a gap widen the affected region or return a narrower answer. JJ history
doesn't describe the live ignored payload.

Two decisions matter more than the enum spelling:

1. **Does a route authorize work?** A structural prefix used only to reach
   `packages/x/cache` must not by itself authorize replacing a blocking
   `packages` leaf or removing its other children. A parent can also be a
   requested endpoint; say which. [Exact requests enter `names` as requested,
   not known present](../../tree/inspect/src/observation.rs#L1788-L1846).
   A policy that drops `!presence.source` on physical listings, like [JW
   Search](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L320-L340),
   needs a deliberate interpretation of that difference.
2. **Whose scope widens?** A wants a census under `d`; B wants only `d/x`.
   Today's [input map is keyed by path](../../tree/inspect/src/observation.rs#L409-L442),
   not by lane. A union can widen *acquisition*, not B's answer or deletion
   authority. Specify whether `Physical` means one level or inherited subtree,
   how an exact override resets inheritance, and how unmentioned descendants
   behave. I'd start with one shared focus per walk, explicitly, before
   promising unrelated per-lane foci.

This is where I'd push **B3's idea forward while deferring its hook**.
For a region the caller didn't enter, distinguish *out of question*,
*answered by supplied evidence*, and *still unknown*. [The earlier
reduction work](../transfer/modes0.gpt6am.md#4-reduction-and-saved-mode-state)
gets this exactly right: satisfaction doesn't imply a leaf count. The
caller can carry this distinction in its own return value today. No cache
service or certificate framework required.

## C · Test the meaning of a missing member first

I agree with C1. Start [Pick Two](assessment-first-zoomed-out0.gpt63ax.md#pick-two)
and the [Directory Linker](assessment-first-zoomed-out0.gpt63ax.md#a-linker-for-directories)
*before* changing the merge. Otherwise we will optimize the representation
that today's consumers happen to expose and then ask tomorrow's users if
they like it.

My extra Linker case: A claims `lib/z`. In one run B lists `lib` completely
and has no `z`. In another it has `z` but declines to expose it. The same
row, `{A}`, can support “unique among exposed claims” in both runs, but
“unique in these trees” in only the first. **The absence of a row member
isn't a negative observation.** Don't invent a dense matrix of reasons;
make the domain and required completeness expressible alongside the sparse
result. A failed required lane must make the stronger answer unavailable.

Carbon is right that [slots already align names](../../tree/inspect/src/observation.rs#L775-L829).
The index runs from lane entries **to** slots, not from each slot to all
admitted lane entries. Physical target presence isn't admission either.
An allocation-free implementation is plausible; a cheap sparse one is a
measurement question. Try merging lane cursors by integer slot ID with
caller-reusable scratch. Compare 20 nearly disjoint trees with 20 identical
ones. Count slot probes per *emitted member*, not just allocations. Retain
only rows exposed by a requested member, preserve masks, and keep slot IDs
local to that borrow.

Promote `bind_peers`, a row reader, and joint return support **independently**.
The Linker can expose collisions while a group is live; it needn't require a
joint postorder result. Pick Two needs postorder but has a natural master
domain. If neither needs a sparse joint return, leave `CoordinateFold` in
the examples. Neither an 80-line implementation nor two examples, by itself,
is a reason to freeze all three APIs.

## A · Keep the fold, change what it is allowed to forget

I still want [a borrowed selection and return](assessment-first-annealing1.gpt63a.md#what-the-library-should-own-next).
I no longer think the first decision is A1 versus A2. **Make small, truthful
receipts the internal contract. Use them for built-in reports. Let a second
real reducer show which borrows should become public.**

The [RFC2 sketch](correspondence-and-returns-rfc2.gem4ch.md#pillar-3--zero-cost-syncstream-selection--return-fold-returnfold)
reports sealed choices and successful directory finishes. I'd insist on
three examples before accepting that shape:

| Sequence | Answer owed |
| --- | --- |
| A child finishes inside a private root, then a sibling fails | Child work succeeded locally, **nothing published**. |
| Root rename succeeds, then wrapper cleanup fails | **Published**, operation failed. [This ordering is real](../../transfer/sync/src/stream/scope.rs#L1610-L1624). A success-only callback misses the publication. |
| Two selected roots require one lazy `packages/` ancestor | One shared routing creation. Count it at `packages/`, link both dependents if requested. Neither charge it twice nor let traversal order decide ownership. |

The distinction is **local completion, visibility and final disposition**.
Fold provisional work into its publication owner. Supply partial visible
progress and cause on failure/unwind without manufacturing a successful
`Finish`. Preview can project *would need*; unperformed checks stay pending.
For example [previewing `Collapse`](../../transfer/sync/src/stream/policy.rs#L1019-L1050)
selects the action, it doesn't establish that the intact census will pass.

Two costs hidden by a default type parameter: an `&[(usize, PlannedAction)]`
isn't the [live bound-op representation](../../transfer/sync/src/stream/policy.rs#L309-L354);
lend an iterator rather than requiring a second vector. And [pending siblings
already carry `A`](../../tree/compare/src/walker.rs#L336-L361). Initialize
expensive reducer state on entry. A ten-thousand-child directory should not
construct ten thousand index builders. Keep custom persistent state out of
V6 until a caller explicitly supplies its save/restore semantics.

For the clean-input publisher, decide whether an index failure invalidates
only the index, stops a writer, or withholds activation of the generation.
The answer belongs to the app. An infallible reporting callback isn't yet a
fallible beside-writer program. That is the useful test for spending the
extra API complexity of A1.

## D · Agree on separation, qualify the promises

* **D1a, with a correction:** `Equal` means *satisfies the selected recipe*,
  which [can already include layout](../../tree/inspect/src/recipe.rs#L39-L79).
  Don't redefine it as byte identity. An xattr belongs to one endpoint;
  “shares with donor” is a relation between **two** bound endpoints.
  Cache reusable inputs per side, evaluate the relation per pair. Prefer
  `FullyShared | NotFullyShared | Unknown(reason)` to `Independent`:
  one differing extent disproves full sharing, not all sharing. Preserve
  [vacuous cases and inode privacy](../comparison/reflink0.gpt6a.md#independent-inode-and-metadata-are-separate-obligations)
  separately. Demand this evidence only where it changes the answer.
* **D2b, with a portability decision:** defer wholesale executor unification.
  [Listed publication](../../transfer/sync/src/listed/walker.rs#L216-L259)
  should distinguish absent-only from replacing an owned name. Specify the
  unsupported case before substituting [an OS-specific primitive](../../transfer/sync/src/platform.rs#L17-L22).
  A strict guarantee must refuse where unavailable; a stable-tree contract
  must be named as such. Share the small physical rule when it has two
  callers. Don't make a tracked-heavy benchmark wait for JW's JJ migration.
* **JW is a parallel track.** I endorse the stronger stock-CLI control.
  [W6](file:///home/rektide/src/jj-waltz/design/performance/slice5b-cutover-comparison0.gem4nh.md#isolating-batched-reconcile_listed-tracked_install_ms-on-w6-separate-5-round-json-capture)
  has a separate tracked capture, 104 ms serial / 103 ms parallel. The
  1,843 ms wall median is serial. That's good scale evidence, not a measured
  decomposition. The [152 launches](../../perf/results/assessment-first-013/traces.csv)
  include real repository work. Treat 150–300 ms end-to-end as a hypothesis,
  not a prerequisite for a library decision.

## My last-call vote

Keep the recipe invariants as a gate for relying on exact comparison.
Repair the reading paths in parallel. Start the two user programs against
today's API, and give the early-admission prototype their dense and sparse
inputs. Have the facade and JW consume the same small receipts before
committing to a public fold. Then try **a second question on the first
answer**: let the Linker send only contested names back for exact checks,
and let Pick Two request only comparisons that can change the winner.

That last test is the one I most want. If a caller can ask less, get an
honest partial answer, and cheaply ask **just what remains undecided**, the
library has a distinctive architecture. It can do that without knowing
anything about drives, package managers, JJ, or the policy for choosing a
winner.
