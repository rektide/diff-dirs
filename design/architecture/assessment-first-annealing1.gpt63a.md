---
type: ArchitectureAssessment
title: "After Slices 4 and 5: one walker, several answers"
description: "Post-cutover verdict on diff-dirs 0.13 and its JW consumer, with real command measurements, checked-collapse and permission failures, continuation behavior and a smaller next design."
resource: /design/architecture/assessment-first-annealing1.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-14" }
sources:
  - resource: "opencode://ses_d91e561fcffexje7cNrE7ZXVJa"
    title: "Continues the pre-Slice-4 assessment after both cutovers, tests the resulting APIs and compares real release commands."
  - resource: /design/architecture/assessment-first-annealing0.gpt63a.md
    revision: 8e3f705e
    title: "Previous decision, reproduced defects and recommended witnesses."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: "Operator decisions and integrated acceptance witnesses."
  - resource: /design/architecture/assessment-first-handoff1-jw.gem4nh.md
    revision: 361c02b7
    title: "Receiving goals, sequencing and expected limits."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: 3687a7b3
    title: "Prior provider measurements through retirement; separate from this review's real CLI controls."
  - resource: /tree/compare/src/walker.rs
    revision: 361c02b75db404424c0e9e5cfbfc16d037dbd92b
    title: "Membership, pruning, returns and prefetch integration."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: 361c02b7
    title: "Root binding, slot-bound selection, staging and report construction."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 361c02b7
    title: "Permission handling, publication and nested preflight."
  - resource: /transfer/sync/src/listed/walker.rs
    revision: 361c02b7
    title: "Distinct listed writer, cleanup and coverage."
  - resource: /examples/reconcile/src/main.rs
    revision: 361c02b7
    title: "Cold-process pause and cursor publication boundary."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 286a7e63003b88c364055b6c4c6a544388f04e21
    title: "Which policy and reporting responsibilities moved to JW."
  - resource: /perf/results/assessment-first-013/README.md
    title: "Paired timings, separate syscall traces, provider and JW diagnostics with sources and replay."
verification:
  method: "Source review, focused nextest, standalone public-API cases, three-process continuation, old/new release JW runs."
  scope: "Local Linux/Btrfs. Defaults on JW; parallel and file-comparison enabled in the selected provider tests. No live workspace mutation."
---

# After Slices 4 and 5: one walker, several answers

**Keep the cutover. Stop reorganizing traversal. I would make one more
correctness pass before relying on 0.13 for general-purpose destructive
sync.** The main remaining risk is that two paths through the *same* engine
can answer the same policy question differently.

I tried a checker that refuses a file named `protected`. With an extra
directory on the receiver, the checker saved that file. With a donor **file**
at the directory's name, `mirror_checked` returned success and deleted it.
I reproduced the same asymmetry with the new post-observation hook. This
matters more to me than any of the deferred exotic filesystem cases.

On the other hand, the speed bet now has evidence at the right boundary.
At 12,000 ignored files and two receivers, **real `jw add` took about half
the time**, and clean and mixed reseeds improved in every matched round.
At 2,048 files the transfer was also much faster, but reseed as a whole
usually lost. The [JW review](file:///home/rektide/src/jj-waltz/design/coordinated-refill/cutover-review0.gpt63a.md)
explains the 26 additional JJ invocations I counted, the native protocol
worth protecting, and where I would spend the next performance effort.

My advice in one sentence: **make authorization and results travel as far
as the work does.** The policy that protects a name must survive a change
of operation; the result that explains it must survive a change of audience.

## What changed my mind since the last review

At [the previous stop](assessment-first-annealing0.gpt63a.md) the same group
could serve a reader and a writer, but the writer could reconstruct its own
coordinates. The design now has a much stronger center:

| Earlier concern | Evidence at `361c02b7` | Judgment |
| --- | --- | --- |
| Missing donor, symlink root, update deleting a protected interior, wrong receiver on collapse | [Negative witnesses and permutation case](../../transfer/sync/tests/streaming_sync.rs#L1383-L1735) pass. [Binding](../../transfer/sync/src/stream/mod.rs#L297-L464) distinguishes operations and checks root participation. | Real fixes. Keep unselected, absent and not-requested separate all the way down. |
| Freely assembled executable paths and heavy clean work | [SelectionBuilder](../../transfer/sync/src/stream/policy.rs#L450-L536) selects slots; the driver derives names from live facts. `Keep` needn't make an operation. | The most important API improvement. Keep the flexibility to inspect the whole group before deciding. |
| A forest of speculative stages, abandonment, failure in a peer, private credit | [The 64-sibling, cleanup, fail-fast, credit and coverage cases](../../transfer/sync/tests/streaming_sync.rs#L1906-L2362) pass. An inert edge acquires its scope on entry. [WriteAccess](../../transfer/sync/src/stream/scope.rs#L762-L789) remembers unchanged permission checks too. | Right lifetime. The old 64 parent stats fell to zero on the [recorded fixture](../performance/cutover-log0.gem4nh.md#entry-8--slice-5a-diff-dirs-0130-whole-engine-cutover--complete-legacy-retirement-2e2ec856). |
| Real private publication, not check-then-rename | [Tier, collision and partial-root cases](../../transfer/sync/tests/streaming_sync.rs#L2953-L3361) pass. I traced both placements in JW. [Publication](../../transfer/sync/src/stream/scope.rs#L1433-L1479) transfers credit before wrapper cleanup. | Keep strict CoW independent of visibility. Do not generalize this guarantee to every replacement. |
| Retirement | Plain/pooled comparison, audit, ordinary effects, listed renewal and the process example reach `Walker`. JW actually uses both writer paths. | The cutover happened. A separate proof for declared ownership is a strength. |

The old question was whether one traversal could support radically different
consumers. **Yes.** The next question is whether those consumers need to
understand the internals of each other's interpretation. Today too often
they do. That is where the next round of incremental layering would begin.

## Where I would stop the release

These are [public-API reproductions](../../perf/results/assessment-first-013/cases.rs)
with [actual output](../../perf/results/assessment-first-013/cases.txt), on
stable, owned trees. These findings concern particular library compositions.
JW supplies additional protections; see the scope of each result.

### P1 · A collapse can bypass a refusal

Target `d/z/protected`; either leave `d` absent at the donor or make it a
regular file. Everything else, including policy, stays fixed.

| Refusal expressed as | Ordinary recursive removal | Directory → file collapse |
| --- | --- | --- |
| `mirror_checked` callback on basename | Error, file survives | **Success, file gone** |
| `ObservationPolicy::validate_lane` with default mirror | Error, file survives | **Success, file gone** |

The [facade](../../transfer/sync/src/facade.rs#L203-L249) runs checks in
`select`, but its [collapse hook](../../transfer/sync/src/facade.rs#L303-L318)
only consults scope and the inner mirror. The [subwalk adapter](../../transfer/sync/src/stream/scope.rs#L2102-L2202)
does translate `names` and `shape` back to the original receiver and base.
It doesn't forward `validate_lane`. Ordinary observation [does](../../tree/inspect/src/observation.rs#L1909-L1929).
Neither a second read-only pass nor a shared walker type can make up for a
missing decision.

**Fix the contract, not just the example.** Provide one target-removal
admission path, with the original lane, full logical coordinate, inherited
context and demanded facts. Ordinary removal and collapse preflight must
both call it. A checked facade passes actual metadata and any requested
literal link to `Check` at that coordinate. A batch guard needs a correctly
rebased view; forwarding a subwalk's local lane 0 unchanged would recreate
the earlier defect. In ordinary removal a protected child can keep a necessary
ancestor. In collapse it vetoes the entire replacement. Test a removable
earlier sibling, a late protected child, both lane orders and a parallel build.

This is **not evidence that JW deletes nested administration**. Its selected
region refuses `.jj`/`.git` in `shape` and separately repeats the device check
in [its collapse hook](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L838-L850).
That duplication is exactly how a generic API gap becomes a permanent burden
on each consumer. Tracked listed collapse also has a different census guard.

### P2 · Permission restoration is an outstanding obligation

I removed `dir/remove`, early-preserved `dir/skipped` and started with a
`0550` target-only `dir`. **Completed, one chmod, final mode `0750`.** At
[finalize](../../transfer/sync/src/stream/scope.rs#L1366-L1377) the condition
calls `take_relaxed()` *before* deciding whether this is a `Visible` scope.
The [retained RemoveDir arm](../../transfer/sync/src/stream/scope.rs#L1480-L1504)
then has nothing left to restore. The same premature consumption matters
when `rmdir` or restoration fails.

Keep the lease until restoration succeeds or the directory actually ceases
to exist. Make the owner settle it on retained success, failed removal and
unwind. Use the same owner to support lazy creation under an existing
read-only parent: [`LazyAncestor` still assumes writability](../../transfer/sync/src/stream/scope.rs#L242-L272).
I reproduced that second problem in **real JW**: an existing `0550 packages/`
prevented creation of `packages/app/cache`, after native work. Activate a
lease on the nearest existing ancestor only when a descendant first needs
materialization. An unmatched wildcard must do zero chmods.

### P3 · Check overlaps against the whole set of reads

`[clear(S), mirror(S → T)]` with a policy admitting target-only for the first
lane and both sides for the second **bound successfully with default options**.
I stopped at bind. [The exception](../../transfer/sync/src/stream/mod.rs#L382-L410)
checks whether the *writer itself* is a clear, not whether **any peer** reads
the shared donor. Standalone clear needs a dummy source; a donor consumed by
another lane is not dummy. Compute the active read set once and check each
writer against it. Include a read-only donor consumer. Preserve the explicit
overlap opt-in for callers with a stronger exclusion argument.

These three corrections require no extra per-file pass on ordinary mirrors.

## The missing distinction: selected out or still owed?

Early policy exclusion, caller pruning and a failed obligation all leave
something unvisited. They mean different things. A selected subset can be
fully delivered. An abandoned required edge cannot.

I stepped into `d/` with `d/sub/file` still pending, called
`prune_pending_children(0)`, then ran to completion. On a `RequirePrivate`
create I got an empty published directory. On expansion **the old file was
replaced with that empty directory**. Both returned `Completed` with
`Partial { pruned_children: 1 }`. The [prune API](../../transfer/sync/src/stream/mod.rs#L519-L535)
does promise partial coverage. The unresolved product decision is whether
that also authorizes publication. [Finalization](../../transfer/sync/src/stream/scope.rs#L1406-L1482)
uses coverage to decide removal but not expansion or private publication.

I would make pruning an outstanding required edge inside a coupled replacement
refuse publication by default. Either forbid the control while pinned or
explicitly abort that publication and drain. Allow a deliberately selected
subset via policy. **Don't simply test `coverage == Complete`**: this would
break legitimate scoped copies. Track “contract fulfilled” separately from
“everything assessed.” The same distinction lets an ordinary JW success
truthfully coexist with most of the checkout being excluded.

Two smaller failures are good tests of this principle:

* `walk_scoped` preserving only `""` still yielded a difference. [Scope](../../tree/inspect/src/scope.rs#L16-L24)
  promises root suppression after structural checks; [WalkPolicy](../../tree/compare/src/walk.rs#L165-L187)
  tests child names, not the empty root. Apply the policy at binding for
  plain and pooled projections.
* `mirror` with a target-only Unix socket returned success and left it there.
  [Mirror's catch-all](../../transfer/sync/src/stream/policy.rs#L1051-L1065)
  chooses `keep`; the [published contract](../../transfer/sync/README.md#mirror)
  says unsupported entries fail. Require explicit preservation or refusal,
  and count the distinction. JW's selected-region special-kind check is stronger.

## Pausing a library is different from ending a process

The new inert pending edge is exactly what I wanted for a cheap pause. The
process example exposes a different bug. With existing empty `T`, source
`S/new/file`, and an external cursor, I ran **the same lineage**:

```sh
reconcile start --source "$S" --target "a=$T" --copy-policy copy --cursor "$C" --steps 1
reconcile resume --cursor "$C" --steps 1
reconcile resume --cursor "$C" --steps 0
```

| Return | Disk and cursor |
| --- | --- |
| `Paused`, exit 0 | Root accepted; `new` is pending. Cursor written. |
| `BusyPinnedRegion`, exit 0 | `T/new/file` exists. No cursor written. Report says zero visible completions. |
| `Done`, exit 2 | Previous cursor retried `mkdir new` and failed `EEXIST`; failed outcome written. |

The [test](../../examples/reconcile/tests/process.rs#L142-L170) exercises busy
and drain on **different fixtures**. In process, busy can safely return control
to the owner of live scopes. [The CLI](../../examples/reconcile/src/main.rs#L164-L224)
instead exits. [Snapshot accounting](../../transfer/sync/src/stream/checkpoint.rs#L700-L733)
folds open frames; [into_report](../../transfer/sync/src/stream/mod.rs#L1036-L1061)
is documented for a finished stream and misses their progress.

For a hard process budget, stop **before entering** a pinned unit unless the
caller authorizes draining. If already inside, make explicit that the saved
cursor has been superseded by visible work; don't present it as reusable.
Expose a non-consuming prefix report sharing the snapshot's fold. Add the
three-invocation case. This is normal return semantics, not a request for a
crash journal.

The earlier cold-boundary findings remain [explicitly deferred](../../transfer/sync/src/stream/checkpoint.rs#L395-L437).
I rechecked two: an inconsistent child name/path passed validation, and
switching retention policy on resume deleted a pending local. The latter
deliberately violates frozen-input assumptions. Keep descriptor and structural
checks at save/rebind. Also reapply writer prefetch sealing there: [initial bind](../../transfer/sync/src/stream/mod.rs#L412-L423)
forces it, [resume](../../transfer/sync/src/stream/checkpoint.rs#L636-L668)
passes caller configuration directly. JW does not need V6 on its hot path.

## What the library should own next

**A small common answer about each visited group.** Right now the library
seals a good choice and then throws away information its clients need.
Three symptoms:

1. [Facade projection](../../transfer/sync/src/facade.rs#L404-L465) sets
   `planned = visible_completed`, `observed = None` and defaults most policy
   fields, even though [Report](../../transfer/sync/src/model.rs#L50-L91)
   gives those fields different meanings. An earlier `mirror` returned a
   real comparison summary. Equal allocation counts between facade and
   stream are not parity of the answers.
2. JW now counts proposed work through per-entry atomics, guesses attribution
   from lane visits and reimplements selection in preview. On one tiny
   success its [public result](../../perf/results/assessment-first-013/projections.jsonl)
   described six donor listings for five actual opens, predicted one directory
   and created three. The provider has the information to avoid both mistakes.
3. [Listed cleanup](../../transfer/sync/src/listed/walker.rs#L1121-L1168)
   does not fold the walker's primary observation error into its own result.
   `seed_leaves(["sealed/file"])` with a non-searchable source directory
   produced `finish listed coverage` at the receiver root instead of the
   actual `PermissionDenied`. Coverage correctly failed; the explanation
   disappeared. Require a successful walker outcome **and** the manifest
   equations. Preserve the original cause once, even through multiple
   cleanup frames.

I'd expose a borrowed **selection result** and a small optional **return
fold**. No general event bus. An interested caller needs four distinct
answers:

| When | Answer | Owner |
| --- | --- | --- |
| Acquisition | One physical donor read, consumed by this set of lanes | Observer; count once even for mixed shapes |
| After validation | Relation, chosen operation, conditional or unconditional child | Sealed slots, before mutation |
| On return | Which conditions fired, what became visible or was retired, outstanding failure | Writer scope; conditional ancestors count once, unpublished children stay provisional |
| At the command boundary | Did this fulfill my declared objective? | Caller: ordinary mirror, manifest, or native workspace |

A no-op fold should compile away. A counting fold needs no paths except
errors. A preview can consume the same selected operations without opening
writers, and resolve “would need parent” bottom-up. A richer client can
explain **why** a file stayed put without retaining a global inventory.
This is more useful than adding another switch to `MirrorEffectPolicy`.

### Keep different policies; share the physical commitments

`listed` has its own [scope, lease, staging and destination checks](../../transfer/sync/src/listed/walker.rs#L104-L318).
It is right to require exact ownership, preflight a complete census and gate
adoption on installed + retained + obsolete retirement. It is also reasonable
to stage occupied tracked replacements while ordinary disposable data uses
direct replacement. But both writers must agree what “restored,” “published,”
“retired” and “failed” mean. Factor those small physical transitions and their
failure receipts, not the two policy languages. In particular, listed
`AbsentOnly` does a destination check then ordinary rename; it does not have
the absent-private-root no-replace guarantee. Name that boundary.

Keep fast direct leaves. For dirty replacement [open the donor before
unlink](../../transfer/sync/src/stream/scope.rs#L1318-L1348) and distinguish an
old name lost before failed installation. For expansion distinguish preparation
failure from failure between unlink and rename. Preserve the existing
stable-tree premise and soft cancellation. None of this asks for universal
atomicity.

## Where I would spend the next build

1. **Correctness first:** P1–P3, publication on prune, and the same-lineage
   process test. Port semantic tests by invariant, not by old API name.
   The cutover also deleted the large `tree/inspect/src/recipe_tests.rs`;
   recover its high-value unsupported/unstable, sample-versus-full, and
   unequal-lane cases against the surviving observer before adding stronger
   predicates. `file-comparison` compiling is weak evidence of that contract.
2. **One results path:** let the facade and real JW preview be the first
   consumers of the fold above. Keep a direct assessor beside a writer.
   Replace the retired visitor and cursor instructions in the
   [sync specification](../../transfer/sync/README.md) and
   [root coordinated example](../../README.md#coordinated-multiple-destinations).
   A new caller shouldn't have to read a handoff to know the supported API.
3. **Performance next:** JW's repeated native queries first. On the provider,
   measure physical buffered groups, retained route/handle bytes, and slow-lane
   behavior before investing in more concurrency. The [prefetch worker](../../tree/compare/src/walker_prefetch.rs#L612-L664)
   runs sequentially inside a directory, holds real observations and predicts
   edges. One lent group is not one resident group. The [parallel sync
   facade](../../transfer/sync/src/facade.rs#L556-L586) accepts `_limits` it
   does not use. Put budgets on the paths they actually govern.

My verdict on [RFC1's four witnesses](assessment-first-rfc1.gem4nh.md#53-the-four-integrated-acceptance-witnesses-whole-cutover-verdict):
mixed observation and one provider traversal owner are convincing; the two
private placements and real rollback have substantial evidence; the resource
verdict is **workload-dependent and incomplete**. We now have measured command
costs and syscall counts, not end-to-end peak bytes/FDs, every failure
combination, or a full representative repository trial. I would resolve the
specific semantic failures above, not reopen the engine choice.

**Basis.** [Results, exact builds, probes and replay](../../perf/results/assessment-first-013/README.md).
At the named revisions 142 provider tests passed (`cargo nextest run --offline
--locked -p diff-dirs-transfer-sync -p diff-dirs-tree-compare -p diff-dirs-tree-api
-p diff-dirs-tree-inspect --features parallel,file-comparison`), plus four
`examples/reconcile` tests and 16 focused JW tests. The additional cases
describe gaps those passing runs did not exercise.
