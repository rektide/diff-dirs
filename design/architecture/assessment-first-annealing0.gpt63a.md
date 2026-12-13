---
type: ArchitectureAssessment
title: "Keep the walk. Make the right to change a tree explicit."
description: "A pre-Slice-4 judgment on diff-dirs and jj-waltz: what the rebuild buys, which capabilities are in danger, measured costs, reproduced failures and the sequence I would use to finish the cutover."
resource: /design/architecture/assessment-first-annealing0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-13" }
sources:
  - resource: "opencode://ses_d91e561fcffexje7cNrE7ZXVJa"
    title: "Operator's pause for architectural review; traced both projects, measured clean paths and reproduced boundary failures after the audit fixes."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    revision: 58b853b7
    title: "Replacement intent, four integrated witnesses and locked operator decisions."
  - resource: /design/architecture/assessment-first-audit0.gem4nh.md
    revision: 6812edd6
    title: "Earlier audit and revised allocation of work to Slices 4 and 5."
  - resource: /doc/consumer/jj-waltz.md
    title: "Consumer history, adopted refresh behavior and operator priorities."
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    title: "What the real JW experiments did and did not isolate."
  - resource: /tree/inspect/src/observation.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "Physical versus declared evidence, lane-local demands and assessment."
  - resource: /tree/compare/src/walker.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "Membership, commit, finish, pruning and unwind."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "Current writer binding, application, controls and reporting."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "Physical scopes, permission leases, publication and collapse."
  - resource: /transfer/sync/src/listed/walker.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "Tracked renewal, remaining legacy bridge and manifest completion."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: "Real receiving transitions and conditions on adoption, restore and reparent."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: "Ordinary region semantics and tests that the new consumer must address."
  - resource: /perf/results/assessment-first-cb851f62/README.md
    revision: 13a88110
    title: "Review evidence: archived probes, raw samples, filesystem results and replay."
verification:
  method: "Source review, focused default-feature nextest, public-API probes on owned Linux/Btrfs trees, strace and separate release timing/allocation runs."
  scope: "Provider cb851f62 after the follow-up fixes; JW source at 644c20e3. No integrated candidate, fresh-process V6 trial or new JW command timing."
---

# Keep the walk. Make the right to change a tree explicit.

**I would continue the replacement. I would change what lands first in Slice 4.**
The rebuild solves the right problem, and there is already a measurable return.
The part I would stop and reshape now is the handoff from a live observation to
a writer. It both throws away some hard-won guarantees and makes the fast path
do work it shouldn't have to do.

Three observations changed my recommendation:

* On two clean tree shapes the new stream beat the current `mirror()` in
  **all 24 matched rounds**. Two receivers sharing one stream also beat two
  serial streams in all 24. There is a real reason to keep going.
* With stable trees and the supplied policies I got a successful mirror that
  **deleted the receiver's file when the donor root didn't exist**, and another
  that **wrote through a symlink target root**. A second receiver's deletion
  preflight consulted the first receiver's lane number. These are ordinary
  inputs, independent of races or the choice to tolerate partial writes.
* After one pull over 64 absent directories I had **two live routes, zero live
  observation batches and 64 private stages on disk**. The route redesign
  worked. Its most important lesson hasn't reached the writer yet.

My recommendation is **bind the writer once, let policy choose among legal
operations on observed slots, and start a child writer only when that child
enters execution**. Then add private publication and parallelism. This can
make the library smaller, faster *and* harder to misuse. It doesn't require
going back to a persistent plan, an extra scan or a second traversal engine.

For the decision, read [why the model works](#why-this-feels-so-much-better),
[what to keep](#what-i-would-insist-on-keeping-for-other-callers) and
[how I'd resume](#how-i-would-resume). For implementation, start with
[the writer handoff](#the-join-i-would-change-before-slice-4) and
[the real JW cases](#jw-is-the-best-design-test--bring-it-forward).

## Where we are

I reviewed diff-dirs **`cb851f62`**, including the fixes *after* the
[Slices 2–3 audit](assessment-first-audit0.gem4nh.md), and JW source
**`644c20e3`**. JW's [path dependencies](file:///home/rektide/src/jj-waltz/transfer/workspace/Cargo.toml)
still say `=0.12.0`; that version alone doesn't identify which implementation
ran. [RFC1's closing decisions](assessment-first-rfc1.gem4nh.md#54-locked-operator-decisions-ready-for-slice-2-locked)
are the direction. The [architecture home](/doc/architecture/README.md)
records the transition. The [existing public contracts](/transfer/sync/README.md)
and the receiving code tell us what we stand to lose. This is my judgment on
the candidate, not a report of defects reproduced in an installed `jw`.

| Work | Where it actually stands |
| --- | --- |
| 1 → 2 | The prototype became a real [observer](/tree/inspect/src/observation.rs) and [pull walker](/tree/compare/src/walker.rs). Plain `walk` and `audit` use it. The reader can drive a reduction without importing sync. |
| 3 | [Streaming effects](/transfer/sync/src/stream/mod.rs), direct writes, conditional creation, coupled transitions and [quiescent continuation](/transfer/sync/src/stream/checkpoint.rs) exist. [Listed renewal](/transfer/sync/src/listed/walker.rs#L383-L460) uses the walker, but still binds through the older epoch, selection and kernel. `opaque/cohort.rs` and `listed/runner.rs` are gone. |
| After the audit | The follow-up fixed, among other things, exclusive-create collider cleanup, unknown paired verdicts, pinning relaxed directories, restored route chaining and several secondary-error paths. It deferred relative-path construction and changed mkdir mode handling. Don't implement the audit's opening fix list a second time. |
| 4 ahead | Finish the publication contract, parallel absent/private work and bounded read-only lookahead. `PrivateStaged` today is a [sibling hook with check-then-rename](/transfer/sync/src/stream/scope.rs#L913-L935), not the two-tier contract. `Frontier` still owns an old reduction path. |
| 5 ahead | Cut over real add, reseed, tracked batching, preview, examples and performance callers; remove the remaining schedulers and old representations. The [public mirror](/transfer/sync/src/lib.rs#L474-L481) still goes through `Applier`, JW ordinary through [the cursor](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs), tracked through [one listed target per call](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs). This is a real midpoint, not a gate-complete release. |

## Why this feels so much better

The old organizing question was *what should I do with this difference?*
That worked beautifully for a drift reporter. It made four normal jobs
exceptional: inspect the inside of an added directory, produce a result for
an empty directory, renew a comparison-equal file, and drive two receivers
which disagree about whether this is a copy or a comparison.

The new organizing question is *who needs to know something here, and what
will each of them owe when we leave?* A missing `packages/a/node_modules` at
A, an existing one at B and a read-only inventory at C now have a natural
joint lifetime. They can share discovery, make different demands, decline
different children and return different results. C needn't simulate a
mirror. A needn't hand the tree off to a copier that lists it again. Empty
and clean are interesting results. **That is a gain in what the library can
express, not just less plumbing.**

Keep three different units:

| Unit | Owns | Should not decide |
| --- | --- | --- |
| One directory observation | Native names, actual physical facts, shared acquisition, lane-masked views | Who owns a name or may delete it |
| One lane at one coordinate | Interpretation, authorized work, child obligations and eventual return | Whether some other receiver may proceed or is satisfied |
| One publication or native transition | When a prepared result becomes visible, what was retired, what remains owed | Whether the entire workspace operation succeeded |

The expensive architectural mistake would be to force these units to coincide.
A private root can span ten thousand observations. A single observation can
serve three independent publications. A tracked manifest can cover a million
leaves without owning any of their unlisted neighbors. **One walk means one
owner of order, membership and return. It doesn't mean one kind of proof or
one transaction.**

This is also why I'd keep the [whole-replacement decision](assessment-first-rfc0-response0.gpt62a.md#what-retires-in-the-cutover).
Retaining a second scheduler would multiply the semantics every future feature
has to get right. Keep the old *questions* as tests, the old binaries as
controls, and delete the machinery.

## The join I would change before Slice 4

### 1. Observation is allowed to be partial. Mutation needs a reason.

**Reproduced, stop before wider writer adoption.** The [case source](/perf/results/assessment-first-cb851f62/cases.rs)
and [actual results](/perf/results/assessment-first-cb851f62/cases-0022.txt)
use disposable trees, no concurrent changes. The first two cases use
`ObserveAll::including_one_sided()` with `MirrorEffectPolicy::default()`.

| Trigger | What happened | Required distinction |
| --- | --- | --- |
| Missing donor root, real receiver with `local` | `Completed`, one removal, `local` gone | A missing binding is not an explicitly empty source. |
| Donor has `new`; receiver root is a symlink to a real directory | `Completed`, `new` appeared in the referent | A side not selected for listing is not a vacant destination. |
| Donor file `d`, receiver `d/local`, `remove_target_only=false` | `Completed`, `local` deleted to install `d` | This switch cannot implement the old [Update guarantee](/transfer/sync/src/visitor.rs#L70-L84). A collision needs descendant authority too. |
| Receiver 1 alone has `d/local`; `shape` refuses `local` on lane 1 | Preflight saw **lane 0**, receiver 1 lost `local`, both completed | A subwalk's local array index is not the identity of the receiver. |

The first two share a cause. [ObserveAll](../../tree/inspect/src/observation.rs#L324-L337)
selects whichever roots are directories. That's a useful reader.
[Stream binding](../../transfer/sync/src/stream/mod.rs#L139-L181) separately
asks whether the target exists. The [walker](../../tree/compare/src/walker.rs#L635-L669)
only admits routes for selected sides. [Unselected physical sides](../../tree/inspect/src/observation.rs#L1837-L1880)
can become `Absent`, and [mirror](../../transfer/sync/src/stream/policy.rs#L342-L366)
quite reasonably acts on that answer. Each step sounds plausible in isolation.
No one has established the proposition the writer actually needs.

**Bind a write operation, not just two paths.** Keep the general reader.
For ordinary mirror, require a real donor and real disjoint receiver or
validated absent placement; check existing ancestry, root identity and
overlapping writer/reader lanes at bind. Allow independent read aliases.
Make explicit clear, create-only, root transition and listed ownership distinct
requests. Carry the useful checks from [EffectBinding](../../transfer/sync/src/binding.rs#L20-L35)
and [path binding](../../transfer/sync/src/paths.rs#L25-L73) forward. Do this
once, using the root facts already needed. An absent physical subtree can then
derive its children's vacancy from exclusive creation. No target scan required.

Apply the same rule to declared names. [Exact input](../../tree/inspect/src/observation.rs#L1508-L1533)
sets early presence from *requests* before resolving them; a target not
requested can later look absent. “Look this up”, “I looked and it is absent”,
and “the parent proves it can't exist” have different consequences. Give the
early view an explicit unknown/requested state, or a separate declared-name
view. Keep `NotRequested` symmetric. Preserve the [listed guard's](../../transfer/sync/src/listed/walker.rs#L233-L247)
ability to forbid donor work on obsolete-only names.

### 2. Let policy select slots; let the library construct executable work

**Source-derived, high consequence.** [PreparedEntry, PreparedGroup and LeafPayload](../../transfer/sync/src/stream/policy.rs#L97-L199)
are freely constructible. A policy can independently supply index, basename,
relative path, source path and metadata, comparison, old kind and child sides.
The [driver](../../transfer/sync/src/stream/mod.rs#L286-L417) trusts the returned
entries, [joins the supplied name](../../transfer/sync/src/stream/scope.rs#L713-L767)
and performs effects before `visit.commit(plan)`. That commit records descent;
it doesn't authorize or roll back the writes. The [walker commit](../../tree/compare/src/walker.rs#L1394-L1455)
also accepts free-form child names and active lane numbers. A typo in a
trusted adapter can detach a decision from the observation it was based on.

I would change the *output* of policy, not add a large validator to an
arbitrary work list. Conceptually:

```text
bind once       operation + roots + lane identities + frozen caller inputs
borrow group    inspect slots; request only needed extra facts
select          slot → keep | descend | create | replace | renew | remove ...
seal lane       check legal choices and required facts for the immediate batch
execute         consume bound slots; derive paths and payloads from the live group
return          fold result, publish or unwind; release the scope
```

Here “seal” means finishing a checked in-memory choice, **not** hashing a
context. Policy can inspect the whole batch, but it edits choices on existing
slots. Give it a borrowed batch builder or an indexed sink scoped to this
visit/lane. Derive name, physical source, old shape, comparison and allowable
sides internally. Only a checked child slot creates a traversal edge. A
private, single-use execution value can be a sparse list of slot indices and
choices. An invalid late choice stops that lane's immediate batch before its
first write. No second listing, durable selection, path round trip or repeated
root check. The [old legality table](../../tree/inspect/src/selection.rs#L560-L623)
and [bound kernel](../../transfer/sync/src/kernel.rs#L129-L179) are useful
specimens of the questions, not types the observer should absorb.

This gives `Keep` a cheap representation: record the count while walking the
live slots and emit **nothing** for a settled equal leaf. Today even that leaf
[clones name, relative path and context](../../transfer/sync/src/stream/policy.rs#L328-L341)
into work. Keep explicit child and finish obligations, including equal-but-renew
and metadata-only work. “No diff” is never the fast-path predicate; **no
remaining obligation of this kind** is.

### 3. Make a receiver mean the same thing everywhere

My strongest proposed acceptance test is **project a cohort back to one
receiver**. With stable inputs, disjoint effects and independent completion,
running B alone, in `[A,B]`, or in `[B,A]` should give B the same admitted
names, decisions, logical error, coverage, installed tree and finish result.
Compare by receiver identity, including remapping the policy when permuting
lanes. Allow different physical acquisition totals, timings and stage names.
For soft abort compare only through the declared stopping boundary.

This one law tests the reason for having a cohort. It catches selection leakage
even on a successful run. The [collapse adapter](../../transfer/sync/src/stream/scope.rs#L1399-L1481)
shifts the parent for `names/shape` but starts a fresh one-lane walker, forwards
its `input.lane`, and hands the effect check a subtree-relative entry. The
default check accepts everything; it doesn't consult the mirror's retention
choice. The [removal pass](../../transfer/sync/src/stream/scope.rs#L1533-L1616)
then removes what it encounters. Reusing the same walker *type* did not
preserve the same policy interpretation.

Carry an immutable **original lane + logical base + inherited region** into
every subwalk. Preflight by asking the same removal decision used for ordinary
target-only work, including administrative names, special kinds and guards.
Inside ordinary removal, a preserved child keeps its necessary ancestors;
inside collapse, it vetoes the whole replacement before the first deletion.
Test both with `d/a-removable` and `d/z/protected`, including a protection
which applies only to B. Keep the bounded second pass: this is a good place
to spend I/O because acting early can destroy the evidence of a veto.

## Pay for the active child, not the possible future

The most consequential structural change left is **lazy writer entry**.
[Today](../../transfer/sync/src/stream/mod.rs#L321-L399) the parent opens
created and expanded siblings, including filesystem effects, then stores their
states on pending edges. [Only the route](../../tree/compare/src/walker.rs#L1273-L1359)
waits for entry. With 64 empty siblings and the current private hook, my first
`step_once()` created 64 stages; `drain_and_pause()` published **all 64**.
This is permitted by the current pin test. It makes the practical pause unit
depend on siblings you haven't visited yet.

Two more [reproductions](../../perf/results/assessment-first-cb851f62/cases.rs#L200-L259):

* Dropping a stepped writer after a write under a `0550` receiver left it
  `0750`. Explicit cleanup works only if something continues driving it.
* `stream.walker_mut().prune_top_children(0)` after opening one private child
  discarded its state, returned `Completed` with partial coverage and left the
  stage behind. [Prune uses `retain`](../../tree/compare/src/walker.rs#L959-L981);
  a perfectly good operation on inert edges is not a resource destructor.

**Store intent on a pending edge; put a lease on an active frame.** The edge
needs a name, membership, child context, sides and small opening parameters
such as desired mode. At entry, admit the route and acquire the scope. On an
empty directory entry still create an explicitly requested empty directory;
`CreateIfNeeded` still waits for an actual descendant write. Recheck
absence by exclusive creation/publication, not by trusting a stale `exists`.
An unentered pending edge then has nothing physical to clean up. Once work
has started, join and finalize or unwind it exactly once.

This deliberately changes when siblings first appear and when their failures
surface. It also revises the prototype's `was_visited=false` witness: **account
for every acquired resource**, not “always acquire resources for pending
siblings.” For V6 either encode inert opening obligations with their validated
meaning or keep those edges pinned until supported; never restore them as
ordinary existing directories. Don't trade early opening for a queue of
prepared subtrees.

Give `SyncStream` a narrow `abort_and_drain` that admits no fresh work and
returns cleanup errors. Keep raw mutable traversal controls off a live
writer. Make ordinary consumption drive cleanup on all structured exits;
use best-effort scope guards as a backstop for abandonment. No requirement
for preemption, crash rollback or error reporting from `Drop`. On return from
a failed step distinguish a stop requiring drain from a terminal report.

`SoftFailFast` also needs one definition. I made lane A refuse in `shape`;
B still copied **a later directory** and completed. The [walker records
observation failures](../../tree/compare/src/walker.rs#L1183-L1208) internally;
the [stream's abort trigger](../../transfer/sync/src/stream/mod.rs#L219-L303)
is set on its own preparation/application/finalization failures. Honor the
same cheap stop boundary for observation and route failures too. For JW I'd
stop admitting effects once failure is known, drain started work, and report
each receiver's actual state. [Today's test](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1243-L1270)
expects an untouched pending peer across an entire opaque subtree. Directory
interleaving necessarily weakens that guarantee. Change that expectation
deliberately; don't promise it by keeping the same flag name.

## Speed: where the bet is paying, and where to look next

I ran [a same-build comparison](../../perf/results/assessment-first-cb851f62/README.md#clean-api-comparison)
with 8,192 clean empty files per tree, standard backend, sequential, 12 warm
rotated rounds per shape. Median wall milliseconds:

| Layout | Current `mirror` | New stream, one | New stream, two together | Two new streams serially |
| --- | ---: | ---: | ---: | ---: |
| One child × 8,192 | 34.89 | **28.18** | **46.81** | 55.51 |
| 1,024 children × 8 | 64.66 | **41.81** | **65.57** | 84.23 |

The paired median reductions were **19% / 35%** for one stream versus
`mirror`, **16% / 22%** for sharing versus two serial streams. The latter is
the cleaner comparison. The former includes differences in binding, checks
and reporting. Repeat it **after** restoring equivalent guarantees. Neither
measures JW, cold files, parallel scheduling, dirty replacement or the savings
of any single mechanism.

The memory result is more interesting. On the sharded fixture, one stream
used about **288k vs 504k allocation requests**, yet peak requested live
bytes **rose** from 2.25 to 2.41 MB. Two together peaked at 4.00 MB versus
2.41 MB serially. On the wide fixture one stream improved 18.38 → 13.52 MB;
two together reached 19.82 MB. These are separate allocator runs, not RSS.
The faster representation can have the higher peak. Budget the actual
simultaneous states before multiplying them by a worker count.

My order of attack:

1. **Stop statting the same writable parent.** A [separate trace](../../perf/results/assessment-first-cb851f62/README.md#boundary-cases-and-trace)
   of 64 one-byte files in one new payload showed 64 successful `FICLONE`s,
   zero target observer metadata acquisitions **and 64 no-follow `statx`s on
   that exact output directory**. [ensure_writable](../../transfer/sync/src/stream/scope.rs#L475-L491)
   remembers a *changed* mode, not a successful unchanged check. Use
   `Unchecked | Writable | Relaxed(original)` per scope. A known writable
   creation can start admitted under the chosen mode contract. The
   [older lease](../../transfer/sync/src/kernel.rs#L337-L351) already remembers
   both outcomes. Charge eligibility and actual permission work separately;
   only restoration debt pins. Keep strict revalidation meaningful.
2. **Remove work before adding threads.** The default [fault injector](../../transfer/sync/src/stream/scope.rs#L30-L109)
   locks empty maps on writes and clones. Make the inactive path inert. After
   sparse lowering, measure a native-name merge for the common paired case:
   [already sorted listings](../../tree/inspect/src/observation.rs#L2089-L2104)
   go into [another ordered map](../../tree/inspect/src/observation.rs#L1368-L1468).
   `names()` borrows, but [listed cells](../../tree/inspect/src/acquire.rs#L413-L428)
   already own full paths. Try leaving names with the listing and constructing
   cells/paths only for the union of admitted demands. Count allocations on
   a mostly pruned search as well as on a fully selected tree.
3. **Make evidence cheap to decline.** [Every finish path](../../transfer/sync/src/stream/mod.rs#L453-L480)
   is retained, [cloned at report](../../transfer/sync/src/stream/mod.rs#L545-L568)
   and [copied into V6](../../transfer/sync/src/stream/checkpoint.rs#L533-L572).
   Stream optional traces to a sink. Default to folded counts, failure paths
   and outstanding obligations. `peak_queued_prepared: 0` is a literal, not
   an independent measurement. Nested collapse walkers also have their own
   counters. Measure live bytes, active stages, handles, first publication,
   attempts and waits across the operation, including nested passes.
4. **Separate lookahead from commitment.** Port the [frontier's](../../tree/compare/src/frontier.rs)
   J/K limits, demand reserve and seals, not a second DFS reducer. A read-only
   consumer can still override descent at `commit`; speculation may not make
   those decisions irrevocable. Distinguish one *lent* group from K physical
   results. Start parallel writes with a bounded batch of disjoint leaves under
   one admitted parent. Add concurrent child directories by granting a bounded
   number of active edges, not by resurrecting a recursive copier. Test K=0,
   one worker, a very wide parent, many tiny directories and a lagging lane.
   [Earlier results](../performance/fclones0.gpt6ax.md#3-bounded-scheduling-probe)
   explain why one granularity cannot win both shapes.

## Decide what failure means before implementing publication

I agree with the fast defaults for expendable work. Keep named, quiescent
trees, stat heuristics, direct absent construction, direct replacement where
loss on failure is accepted, and soft stops. The [real JW experiment](../performance/private-subtree-jw1.sol62h.md)
found 29.6% and 23.2% paired median command reductions for **direct versus
staged inner leaves inside the same private boundary**. It didn't measure
unlink-first replacement of occupied names. Don't spend that result twice.

| Operation | What I would promise |
| --- | --- |
| Create absent visible | Exclusive final names, possible partial visibility. On Unix create regular files initially owner-only where appropriate: [the default open](../../transfer/sync/src/stream/scope.rs#L1243-L1282) requests `0666` before setting donor permissions. A restrictive creation mode costs no additional syscall. |
| Publish absent private | Decide `PreferPrivate`/`RequirePrivate` eligibility **before** parent relaxation or stage creation. Use RFC1's private sibling or wrapper, finalized modes and real no-replace. No visible retry after starting. Rename success transfers credit immediately, even if wrapper cleanup fails. |
| Replace existing leaf | `DirectReplace` can lose the old name. My injected clone failure left it absent with zero removals and zero visible completions. Preserve the successful-replacement counting convention, but report **old name retired, new installation failed** on this path. Open the source before unlink where possible. Use staged replace when that loss is unacceptable. |
| Expand or collapse | Private preparation protects the old leaf *until* [unlink then rename](../../transfer/sync/src/stream/scope.rs#L886-L911); no-replace alone cannot atomically exchange unlike occupied kinds. Collapse preflight prevents policy veto after deletion, not I/O failure. Preserve partial removal credit and restore surviving directories even when the inner pass fails. |

Use one small accounting rule: **effects accumulate in the nearest unpublished
owner; transfer them once at publication**. A child needn't guess ultimate
visibility. With `d/sub/file` I got two directories and one file in both
modes, yet `visible_completed` was 2 private vs 3 direct. [Nested direct
scopes suppress credit](../../transfer/sync/src/stream/scope.rs#L494-L529)
before it can reach the stage. Test one more nesting level, a failed second
root, failure immediately after unlink, and failure *after* successful rename.
Keep typed I/O and refusal causes through the live path; [stringification](../../transfer/sync/src/stream/policy.rs#L51-L87)
should be a rendering decision, not how JW distinguishes an obstruction from
an unsupported primitive or failed cleanup.

One mode wrinkle worth settling now: under a `2755` parent I got a `2755`
child from a `0755` donor with umask `0022`, but `0755` with `0077`. The
[umask shortcut](../../transfer/sync/src/stream/scope.rs#L1114-L1149) sometimes
skips the chmod which clears inherited setgid. State the supported mode
contract and handle exceptional parents there. Don't impose an unconditional
post-mkdir lookup or a general ACL copier on every caller.

## What I would insist on keeping for other callers

These are capabilities, not requests for compatibility shims. I'd make the
simple public paths `walk → report`, `walk → fold` and `bind → reconcile`.
The lending protocol is the escape hatch for a caller who really wants the
wheel. A caller who just wants to update a directory should never have to
pair an observer with an effect policy and guess whether they fit.

| Capability under pressure | Smallest forward contract worth carrying |
| --- | --- |
| **A useful library without a writer** | Keep the tiny diff loop, ordered error/prefix, prune-before-replace, native-byte paths and audit. Also export a convenient postorder fold over *all* admitted directories. `Walker<P,S,A>` has the right shape; mixed `SyncStream` currently fixes the reader to `ReadOnlyCounts`. Let a caller fold a custom result beside a writer without taking over cleanup. |
| **A real answer about coverage** | I pruned `p/skip`; the root report's `last_coverage` was `Complete`. That's [local coverage](../../tree/compare/src/walker.rs#L1235-L1241), not a subtree answer. Fold exclusions, stopped edges, omitted/unresolved/unsupported assessments, policy satisfaction and returned effects separately. Keep `Completed` about control. Never infer equality from zero writes. |
| **Policies beyond mirror** | Preserve seed, update, prune, explicit clear, selected-root transitions, and meaningful dry-run via the same checked selection. Allow early refusal as well as prune. Retain a pure post-fact decision point: the [custom comparator](../../tree/inspect/src/comparison.rs#L53-L63) has more expressiveness than [the finite recipe choice](../../tree/inspect/src/observation.rs#L191-L226). A caller can fold its own verdict without changing built-in comparison; keep that verdict usable for selection and reporting. |
| **Voluntary continuation** | Accept losing the old [A-applied/B-unstarted window](../../doc/continuation/README.md#inspect-a-real-a-acceptedb-unstarted-checkpoint), independent application budgets and old codecs. Preserve a truthful, portable next position, including different lane heads, typed residual context, folded results and no replay of accepted effects. JW needn't serialize anything. |

**V6 needs a cold boundary, not a heavier hot path.** After accepting the root
with target-only removal disabled, I paused before paired `d/`, dropped the
stream and resumed with default mirror. It accepted the switch and deleted
`d/local`. That's a deliberate violation of frozen-policy assumptions which
the API cannot detect today. A pending child with mismatched name and relative
path also [passed validation](../../transfer/sync/src/stream/checkpoint.rs#L300-L328);
direct JSON serialization of a real `0xff` directory failed.

At voluntary save/rebind, bind stable roots and lane identities, input/manifest
identity, observation/effect settings, comparator and context schema. Check
parent-child structure, ordered unique memberships, terminal states and legal
pending sides **before I/O**. Reacquire physical routes; don't replay accepted
policy. Encode native names losslessly. Test across actual processes, changing
one setting, working directory and one edge at a time. A compatible descriptor
is a caller promise, not proof of historical bytes. No per-directory hash, old
reader, effects journal or exactly-once claim is needed.

## JW is the best design test — bring it forward

I'd pull a thin slice of **real JW policy** into the next build, before the
writer vocabulary freezes. Use the existing [consumer account](../../doc/consumer/jj-waltz.md)
and these three specific differences from the future-JW specimen.

**One selector, different permissions.** In [real Search](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L264-L379)
an unqualified or vanished donor root doesn't authorize deleting a receiver
payload. Inside a qualified mirror, source absence can authorize deletion.
`.jj`/`.git` outside are skipped; inside they are a **refusal**, not the
[specimen's unconditional prune](../../transfer/sync/tests/streaming_sync.rs#L326-L335).
Qualification checks source and desired ignores, tracked overlap and active
links; blocked routing is different from an occupied selected root. `add`
must reject that occupancy, `reseed` can replace it. Keep the cheap inherited
`Search → Selected` transition, including the actual lane's exceptions.
Drop JSON/SHA sealing on local walks. Don't discard [creation's frozen proof,
no-match success and pre-creation checks](file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/ignored.rs#L93-L166)
just because reseed discovers regions as it goes. A compact list of selected
**roots** can be a useful proof and rollback input without a payload inventory.

One interface test: where does [JW's device check](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L379-L402)
go? `shape` requests attributes but cannot see them. If the check goes only
in `EffectPolicy`, the read-only assessor misses it. Give the two projections
one pure post-fact admission function, run before committing child edges or
writes. Keep JW's [topology check](file:///home/rektide/src/jj-waltz/docs/reseed.md#safety-and-recovery)
too; `st_dev` alone misses same-device bind mounts.

**A preview has to say which world it observed.** [Today's dry-run](file:///home/rektide/src/jj-waltz/docs/reseed.md#check-readiness-before-refilling)
is cheap declaration planning. With `--prepare` the donor may not exist in
its eventual state yet; native restore and explicit clear can also change
the receiver before ordinary work. Keep `PLANNED` cheap. Offer live **observed
drift** against named current roots and, where inputs are resolved, a
**would-apply** projection of the same choices without executing. A reader
alone can't predict renewal of an equal file, a create-only obstruction or
a conditional ancestor. Fold conditional counts at return. Don't promise
post-prepare counts, successful clones or bookmark coverage from a scan.

**Batch the filesystem work, preserve JJ's ordering.** The valuable Slice 5
change is a common donor feeding distinct receivers. The price is more
receivers can be between native states on failure. Today [establish](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native.rs#L124-L264)
rechecks pins *because an earlier JJ operation can rewrite history*. Don't
move all the checks to the front when splitting the loop. I'd use:

1. Preserve all old tips **O**, history guards and receiver identities. Freeze
   source **S**, desired **D**, manifests and link/ignore inputs once.
2. Establish each eligible receiving child serially, keeping its route-specific
   checks. After the last JJ operation, revalidate the shared source and every
   participating child/registration before one multi-target listed call. Avoid
   snapshotting an intermediate payload as if it were user work.
3. Record **every** lane result before propagating the first error. Gate each
   adoption on [success **and** complete S coverage](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs#L105-L127),
   including retained executable conformance and retired obsolete O paths.
   Recheck identity around native mutations. Preserve D-only obstruction
   admission, adoption, optional restore, reparent and final tracked verification.
4. On a lane-local failure I'd finish already-covered, still-valid native peers
   to a verified state before returning, **if shared S/history remains valid**;
   stop on a shared failure. Don't start the ordinary cohort after native
   failure. This is a proposed change in failure scope, worth an explicit JW
   decision. Report intermediate receivers and their recovery coordinates.
   For new `add` workspaces instead register rollback ownership as each is
   created, before the cohort, and exercise [outer rollback](file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/lib.rs#L808-L850)
   after a later receiver's link failure.

My decisive test: A and B have **different O**, share S, **D ≠ S**. A retains
a stat-equal tracked executable needing correction. B has an unowned local
below a would-be collapse. Verify both coverage vectors, preserved local,
adoption decisions, exact child identities, donor stability and what a user
can do next. Repeat with receiver order reversed. A count of shared stats is
useful only if the resulting workspaces are intelligible.

## The opportunity beyond this cutover

I'd make **explaining a reconciliation** the second flagship use, alongside
doing one fast. Ask “why is this 8 GB workspace slow to refresh?” An optional
fold can return, per selected root, retained vs renewed bytes, routing vs
payload work, exclusions, the first obstruction, and the difference between
logical equality and storage evidence. Let one lane audit and another install
from the same donor observations. Return a small result even for an empty
directory. No global path catalog or permanent event log. That one consumer
would exercise nearly everything that makes this design distinctive.

For example, [today's recipe](../../tree/inspect/src/recipe.rs#L183-L229)
is a short-circuit conjunction. Adding layout to a stat predicate can make
the *combined* verdict different. It doesn't yield independent answers to
“content satisfactory?” and “storage shared?” The [future-JW test](../../transfer/sync/tests/streaming_sync.rs#L426-L439)
assigns a reason on an equal file; it doesn't measure sharing. Keep the
baseline verdict and request **optional, separately interpreted evidence**
only for survivors where it can change the decision. Unknown layout is
neither proof of sharing nor of different bytes. This preserves the
[sharing option](../comparison/reflink0.gpt6a.md) and gives xattrs, custom
audits and generated [finish results](../../examples/walk/src/program.rs)
a place to grow without turning every concern into a mandatory comparison
stage or a new walker. Defer a general plugin system and a new scheduler.

## How I would resume

1. **First change:** pin the four destructive cases above as negative witnesses,
   recover operation binding and slot-bound lowering, and drive one real JW
   selector through it. Include the lane-permutation test and a failing last
   choice with no earlier write from that immediate batch.
2. **Then Slice 4:** lazy opening, one writable lease, abort/drain, publication
   credit and typed errors. Run the two-tier matrix including a late collider,
   read-only interiors, failed second publication and post-rename cleanup.
   Add bounded workers and prefetch against this lifecycle. Require the same
   logical results with one worker and with completion order permuted.
3. **Then Slice 5:** batched native and ordinary JW, real drift/intent preview,
   cold V6 restore, custom reader beside a writer, facade and tooling migration.
   Port listed execution to the same physical primitives while keeping its
   stronger proof. Retire the old paths and rewrite the [root specification](../../README.md)
   and [continuation guide](../../doc/continuation/README.md) against the
   surviving guarantees. Run [all four integrated witnesses](assessment-first-rfc1.gem4nh.md#53-the-four-integrated-acceptance-witnesses-whole-cutover-verdict)
   including real command wall/user/system, memory, handles, clean, sparse
   dirty, fresh and mixed N1/N2. Use revision-pinned external controls.

**What would change my mind?** If preserving authority requires every reader
to construct a mirror plan, or sharing a donor requires a second traversal to
explain what happened, the seam is wrong. If one topology loses, tune its
execution policy with measurements. Neither outcome is an argument for
keeping eight owners of recursion.

The most encouraging result here is that the best fixes all move in the
direction you already chose. Know once that a root is legitimate. Know once
that a parent is writable. Know which receiver owns a decision. Let unused
work stay cheap and unstarted. **The thing to preserve from the old library
is the precision of its decisions, not the cost of carrying them around.**

---

**Review evidence.** [Replay, raw samples, allocation counts and case outputs](../../perf/results/assessment-first-cb851f62/README.md).
The corresponding default-feature workspace check ran 47 tests, all passing:
`cargo nextest run --offline --locked -p diff-dirs-transfer-sync --test streaming_sync --test listed -p diff-dirs-tree-compare -p diff-dirs-tree-inspect --lib -E 'binary(streaming_sync) | binary(listed) | test(/walker_tests::|observation_tests::/)'`.
The extra cases are public-API diagnostics on Linux/Btrfs. Claims about the
next JW lifecycle, other platforms, integrated speed and worker scheduling
are proposals or source analysis, not results from those runs.
