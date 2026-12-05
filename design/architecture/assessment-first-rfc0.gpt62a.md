---
type: ImplementationRFC
title: Make observation the unit of a directory walk
description: A reviewable implementation proposal for neutral source-to-many traversal, consumer-owned finishes, bounded preparation of optional effects, and private publication for eligible fresh JW payloads.
resource: /design/architecture/assessment-first-rfc0.gpt62a.md
status: draft
generated: {by: "model:openai/gpt-6.2-astra", at: "2026-12-06"}
sources:
  - resource: "opencode://ses_dbcc9638affefZGBdTPog9KFRu"
    title: The operator endorsed the experimental directions and requested a handoff RFC for discussion before building.
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    revision: 6e775ddb
    title: Two rounds of experiments, controls, and candidate decisions.
  - resource: /design/execution/assessment-lowering1.sol62h.md
    revision: 3da80888
    title: Mixed-receiver action-free observation, independent lowering failure and single-use prepared child handoff.
  - resource: /design/performance/private-subtree-jw1.sol62h.md
    revision: a0f6bb42
    title: Whole-command private publication, immediate-parent eligibility and outer JW rollback.
  - resource: /design/performance/parent-memo1.sol62h.md
    revision: 43ea8a39
    title: Live scope admission reuse, competing controls and parent substitution behavior.
  - resource: /design/observation/route-lifetime0.sol62xh.md
    revision: 8b6afced
    title: Actual lookups versus modeled lifetime/peak effects of active-only retention.
  - resource: /doc/continuation/README.md
    title: Existing distinctions among observed, accepted, finished and applied; restoration obligations.
---

# RFC: Make observation the unit of a directory walk

**Status: draft for comment.** The operator wants to pursue the direction. This
document proposes contracts and a landing sequence; the API, publication policy,
and defaults below are up for review. Baseline: diff-dirs `6e775ddb`, JW
`644c20e3`. The [experiment assessment](transfer-boundaries0.gpt62a.md) records
what actually ran. The [current architecture](/doc/architecture/README.md)
remains the account of what ships.

**Decision requested:** make a directory observation useful on its own. The
walk supplies facts, offers descent on either physical side, and returns a
consumer-defined result when a directory finishes. A mirror becomes *one
consumer*: it asks for more facts and validates an operation for a particular
receiver. A reporter never constructs `InstallLeaf` to learn that a file exists.
For writers, let the operation maintain the few facts it establishes, for the
scope that will use them. The first substantial write-side application is a
fresh ignored payload built privately and published once.

**Read for review:** [worked example](#the-example-every-implementation-must-pass)
→ [walk and preparation](#walk-contract) → [operation facts](#operation-owned-facts)
→ [private publication](#private-publication) → [landing gates](#build-order)
→ [decisions for comment](#decisions-for-comment). Each can be reviewed independently.

## Why change the model?

The public `walk()` is already read-only. Underneath, [it projects a plan
walker](/tree/compare/src/walk.rs); inspection can build a baseline mirror
action even when a caller only needs a relation. The stock coordinated frontier
recurses through paired directories, while sync owns other interiors. This is
sensible for a mirror, awkward for an assessor counting a newly added subtree.

The copy regression exposed the same coupling on the write side. The original
33:41 JW add triggered two full route-index scans per published leaf. The
prefix-index fix at `f7893927` removed that cost. What the later work established:

| Evidence | Design consequence |
| --- | --- |
| [Route traces](/design/observation/route-lifetime0.sol62xh.md): no post-finish revisits in the serial trials, but the wide parent had already admitted 1,500 children before descent. Active-only **replay**, not a timed implementation, reduced the fresh effect index peak from 1,517 to 18. | Treat admission of unentered children and retirement after finish as separate decisions. Route entries are not the same as source observations. |
| [Neutral acquisition](/design/execution/assessment-lowering1.sol62h.md): the same relations as nine stock selected slots, with zero actions constructed. A prepared-child handoff avoided two repeat donor listings but held three prepared batches. | Expose the earlier observation seam. Make reuse an opportunity with a lifetime, not a promise to hold every batch until the caller decides. |
| [Scoped parent reuse](/design/performance/parent-memo1.sol62h.md): one positive admission avoided seven of eight sibling checks. Uncached plus memo used less CPU than both memo-off controls in 25 matched blocks; wall results varied. | Preserve a live parent's route fact separately from its attributes. There is no evidence to turn off caching for all consumers or to require an FD per parent. |
| [Real JW adds](/design/performance/private-subtree-jw1.sol62h.md): direct versus staged leaves inside the same private root reduced paired median whole-command time by 29.6% on 12,000 files and 23.2% on a 4,201-file dependency snapshot. | Change the unit of publication when the caller owns an absent root. A single root rename on top of per-leaf renames did not yield that gain. This is not a repeat of the full incident checkout. |

## The example every implementation must pass

The donor contains `new/{a,empty/,link -> a}`. Receiver **A** lacks `new`;
**B** has `new/empty/` and a directory at `new/a/`, where the donor has a
file. A drift reporter may report “directory added” at A and stop there. An
inventory consumer may enter the source-only `new` for A and the paired
`new` for B, inspect the directory side of B's type collision, count the
children, and finish the empty directories too. These are different, valid
coverage requests.

When the two lanes reach `new` together, enumerate the donor once. Let A
choose mirror work and let B remain read-only. Preparing A needs the literal
link text; counting the source-only link did not. If that extra read fails,
A's preparation fails, A's successful **observation** remains true, and B can
still finish. No A effect from that failed preparation starts. A later failure
while actually writing is a different result and may leave completed effects.
The [runnable prototype](/examples/assessment-lowering/README.md) demonstrates
these distinctions. This RFC makes them first-class rather than baking this
fixture's two lanes and three batches into the API.

## Walk contract

**One acquisition, potentially several interpretations.** `tree/observe`
continues to own physical I/O. In `tree/inspect`, factor the existing
[shared inspector](/tree/inspect/src/shared.rs) before action finalization.
Give a caller a borrowed view of an immediate group: bound coordinate, native
names, participating sides and receiver IDs, comparison result (including
unassessed), and only the facts that consumer requested. A missing lane, a
known-absent path, an unrequested observation and a failed read are four
different things. A different lane's stronger demand must not strengthen an
already delivered view. Keep established comparison recipes, native name
ordering, early pruning before expensive reads, and no-follow physical binding.

**One recursion owner per selected edge.** `tree/compare` owns the ordered
walk. Let the consumer choose which available physical directory sides to enter
and the child context **per receiver**. A type collision has a directory edge
on just one side. A symlink to a directory has none on that side. Offer an
immediate-inspection entry point for callers that already own recursion.
The paired-only drift view remains available; a full inventory is a different
request. Neither should have to express its choice as `Copy` or `Remove`.

**Caller-facing sketch** (pseudocode; names and Rust borrowing mechanics are
reviewable). The walker is pulled by the consumer. A live group is lent only
until its choices are committed; policy inspection may be speculative, but
committed visits and finishes are delivered in deterministic order.

```text
on directory(group):
    for each participating receiver:
        count the observed entries using that receiver's facts
        choose child edges and child contexts from the sides actually present
        optionally ask the mirror adapter to prepare selected work for this receiver
    return the descent choices and each receiver's local accumulator

on finish(receiver, coordinate, accumulator, coverage):
    fold the completed child's value into its parent, or yield a root result
```

Return one finish per successfully visited directory per lane, postorder, even
if empty. Fold children as they return; do not make the library retain an array
of every child result. An explicitly pruned edge leaves the boundary observed
and the unseen interior marked partial for a consumer requesting full coverage.
A failed observation cannot generate a successful finish for its unfinished
ancestors. Deliver the lane error and preserve completed independent lanes.
JW may still choose ordered fail-fast application. Finish is neither proof of
full-tree equality nor acknowledgement of a filesystem write.

The reporter and reducer can use only the core facade. Consumers may retain
their own result or use their own effect handlers under their own binding.
The optional `transfer/sync` adapter keeps the finite mirror vocabulary and
its validator. Do not create a second comparison engine, a global registry of
operations, or a generic filesystem mutation callback in a speculative visitor.

**Implementation seam.** Split the current code where it already has a joined
name union and per-entry fact cells. Reuse the physical kinds and comparator
result in two projections. One projects observed entries and possible directory
edges; the other runs the existing policy and constructs a validated selection.
Do not implement the first projection by constructing the second and stripping
its actions. Suggested Rust boundaries (signatures are illustrative):

```text
tree/inspect    observe(group request, comparison demand) -> live group with per-lane results
tree/compare    visit(lane view, input context)            -> accumulator + chosen child contexts
                finish(accumulator, coverage)              -> consumer value
transfer/sync   prepare(bound lane view, effect binding)   -> validated preparation or error
                apply(preparation, destination scope)       -> existing report or failure
```

Only inspection can construct the live view; only the bound preparation path
can produce an executable input. The core projection must have no dependency
on `transfer/sync`. Rich existing policies that steer a comparison **before**
acquisition still choose their demands at that point; the proposal does not
turn a late request for a different comparator into a cache hit. First support
the demonstrated physical-union, stat-comparison case, then test parity
before using the new path behind other public entry points.

### Preparing work from a live observation

Selection (what to do), preparation (whether it may run), application (what
was done), and publication (when a prepared name becomes visible) are distinct.
A consumer's count or a serialized `DirDiff` cannot be turned into write
authority. The adapter uses the existing selection/grant validation and
[effect gate](/transfer/sync/src/apply.rs). Bind to the actual source generation,
target, physical/logical placement, parent acquisition, input context, comparator,
and copy policy. A matching path string is insufficient. Complete the chosen
lane's additional execution inputs for the immediate batch before its first
effect. In particular, a failed read must not be translated into absence.

Offer the kernel a **single-use, bound child preparation** when the consumer
already has one. It either consumes the matching child or reports a binding
error; it must not quietly reinterpret mismatched facts. If no preparation
was retained, existing recursive preparation remains valid and its rereads
are accounted for. Do not both descend via the assessor *and* dispatch a
second opaque walk for the same live, accepted handoff. Effects address the
selected physical output (possibly staging); assessment reports the bound
logical coordinate and the pre-effect relation.

### Retention rule: spend memory only on unfinished work

For the first build, admit **one current group**, plus active DFS frames and
their compact pending child names/lane memberships. Drop fact slabs once
immediate demand is settled; frames carry just child contexts, accumulators,
needed finish data, and any live directory lease. A receiver consuming work in
step with descent may borrow the current preparation. A receiver that wants to
defer work past the group boundary must either take an explicitly budgeted
handoff or reacquire it later under the normal validation rules. Start with
**zero queued future prepared groups**; do not pin a whole subtree just to
reproduce the fixture's zero-relist count. Consider a bounded queue only if
the mixed-lane measurements justify it. Budget exhaustion chooses *before*
effects between immediate consumption and later reinspection; it never converts
old observations into a looser grant.

A current wide listing can still be large. Pending names and caller-owned
aggregates are real costs; do not advertise constant memory. Measure active
batches, retained capacity, and width separately from route-entry counts. Keep
the [bounded donor cache](/tree/inspect/README.md#contextual-inspection-and-shared-selections)
separate: share demanded donor facts among participating lanes; release or
reacquire when a lagging lane arrives. A destination scope retires independently
after its children, cleanup and permission restoration have joined. No live
metadata, parent memo, raw FD, private-stage authority or prepared handle may
cross a saved cursor boundary.

## Operation-owned facts

The kernel that actually performs the syscall owns the cache update. Let it
record specific facts about **this receiver and physical path** at each successful
step. A final `Result` is too late for partial work; a policy's planned action
is too early. Updating live state and reporting visible progress are separate:
creating a private file changes staging state but earns no public installation.

| Actual outcome | Retain or assert | Invalidate or acquire on demand |
| --- | --- | --- |
| Keep a leaf; permission change found unnecessary | No mutation. Retain applicable observations. | Nothing solely because the operation was considered. |
| Publish a leaf into a live parent | Parent remains a directory; its permission bits are unaffected by this child rename. The staged name is gone and the final name has the prepared kind. | Parent timestamps/full metadata can be stale. Keep the final-name collision/grant check. Do not allocate a permanent cache cell per published file. |
| Create a directory or change its permissions | Record the completed creation or the permission bits the setter actually guarantees. An earlier “missing” answer is stale. Keep the original mode separately for restoration. | Requested creation mode is not the effective mode after umask/inheritance. Read effective permissions if a lease needs them. Never synthesize a full `Metadata` from a syscall argument. |
| Move/remove a directory | Change the affected names and retire dependent observations at the old and new endpoints. | Fall back to indexed subtree invalidation for facts the operation cannot maintain. Do not move cached errors containing the old path. |

For ordinary leaf publication propose a positive-only memo inside the existing
[`DirectoryScope`](/transfer/sync/src/kernel.rs), not a new process-wide cache:
first use admits the full no-follow parent route; sibling writes may reuse
that success. A failed admission sets nothing. New scope/new epoch means new
admission. Synchronize concurrent first use and publish updates before dependent
work; do not hold the index lock across I/O. Donor facts and other receivers
are not updated by a target write. Preserve the indexed path for callers asking
for current attributes and for operations outside this narrow rule.

**A behavior choice, not just a speed flag:** the library requires stable
caller-managed trees. Under an unsupported parent substitution, a memo can
miss a symlink that ordinary re-admission detected in the measured sequence.
A held FD can instead write into the moved object while name-based cleanup
looks elsewhere. Propose named-path semantics plus explicit stable-parent
reuse for eligible writers; keep ordinary checks elsewhere. Do not select
new global uncached defaults from fresh-add timings. See [review R3](#r3).

## Private publication

The generic sync adapter offers a **requested publication policy for an absent
selected directory**; JW supplies the workspace-specific authority. First
landing: Linux, serial, one selected root, stable caller-owned namespace,
existing no-follow/mount and tracked-overlap guards, required CoW, and a live
immediate parent owned by the effective UID with mode `0700`. Mode alone does
not establish exclusive control. A private grandparent alone is insufficient.
Existing/merge/replacement targets, multiple selected roots and other platforms
keep their established paths. Never alter a workspace's umask or permissions
to manufacture eligibility.

1. Before root construction, establish that the ordinary visitor selected
   absent-only `Create` at that coordinate. Freeze the route choice and reserve
   a noncolliding private sibling in the **same parent**. Continue honoring the
   ordinary visitor for every admitted interior. Keep the private stage distinct
   from the source, logical final coordinates, and unrelated existing names.
2. Create files exclusively at their final *relative* names inside the newly
   owned subtree. Preserve the existing reflink requirement, literal symlink
   spelling, file mode and exact regular-file mtime checks for the configured
   policy. Finalize directory modes postorder. Keep progress provisional.
3. Use one kernel no-replace rename to the final name; on Linux this is
   `renameat2(RENAME_NOREPLACE)`. Do not substitute a check followed by an
   overwriting rename. A same-parent stage matters: a cross-parent move of a
   finalized `0550` directory failed in the experiment. Success transfers
   ownership and credits the subtree once; it is not a durability guarantee.
4. Before successful publication, report the primary failure, clean only the
   owned stage, and preserve cleanup failures as secondary causes. No completed
   payload credit; earlier **visible** ancestor work still counts. If a final
   occupant appears, preserve it at the provider boundary. After publication a
   subsequent failure must report the already-visible work; do not discard it
   as failed preparation. Never switch to a visible copy after a failed attempt.

For adoption, distinguish an explicit *require private publication* request
(ineligible → refuse) from a prospective JW *prefer when eligible* choice
(known ineligible → select existing visible construction before attempting this
root). An unsupported primitive discovered during publication is a failure,
not permission to restart visibly. First expose the required path to an
opt-in caller; choosing the preference as a JW default is a separate decision.
Missing matches retain existing no-payload behavior. An occupied selected
create-only root remains an obstruction on **either** route; “prefer” must
not turn it into permission to merge or overwrite.

JW already created the tracked checkout, bookmark and management record before
this point. Its configured links run afterwards. In the [injected collision
and missing-link cases](/design/performance/private-subtree-jw1.sol62h.md#two-failure-boundaries)
the provider preserved the collision or published a complete payload, respectively;
JW's ownership-checked rollback then removed the workspace. Document both
observations. Do not promise to preserve concurrent third-party writes through
outer rollback, hide the whole workspace until commit, or automatically recover
an orphan after abrupt process termination.

## Build order

Each row is a reviewable delivery with a stop condition. The private-writer
track can start against today's validated selections; its performance result
does not depend on replacing the public walker.

| Slice / owner | Deliverable | Gate before advancing |
| --- | --- | --- |
| 1. Immediate observation — `tree/inspect` | Factor joined acquisition and comparison out of [`shared.rs`](/tree/inspect/src/shared.rs). Publish a read-only borrowed group; adapt existing plan construction to consume the same acquisition. | On the mixed fixture: nine matching relations, zero selected-action slots for observation alone; no added link/byte reads merely to count. Missing, unsupported, refused and unassessed remain distinguishable. |
| 2. Descent and finish — `tree/compare`, `tree/api` | Add caller-owned context, coverage and finish; reuse the ordered frontier rather than shipping a competing walker. Keep the existing paired diff as a projection with its old coverage and summary. | [Assessment-first cases](/examples/assessment-first/README.md) for equal/changed, empty, one-sided, collision, prune and lane error; deterministic per-lane results. Read-only build has no sync dependency. Shared donor acquisition beats two separate traversals on the fixture with idle cache disabled. |
| 3. Optional preparation — `tree/inspect`, `transfer/sync` | Lower a live group through the existing validators; let the copy executor consume a bound child preparation once. Enforce retention rules and expose when reinspection was necessary. | [Mixed lowering cases](/examples/assessment-lowering/README.md): reject foreign receiver/parent/generation; late failed read gives no ready work; real A effects leave B and donor intact. Demonstrate both reuse and budget-driven reobserve. Widen the fixture and stall one receiver: no unbounded queue of prepared descendants. |
| 4. Private construction — `transfer/sync`, then JW lifecycle | Add explicit absent-root policy to the real paired path; integrate JW eligibility before dispatch. Keep visible creation as a control. | [JW harness](/perf/experiments/private-subtree-jw/README.md): rerun public/private parent matrix, late file/link/empty-dir collision, interior refusal, injected clone failure, read-only finalization, cleanup failure and post-payload link rollback. Check required shared extents, independent writes, literal links, file mtimes/modes and the visible progress at each boundary. |
| 5. Live parent reuse — sync kernel | Introduce only the successful route/kind fact needed by a sibling write. Reuse it independently of the choice of route index; keep the explicit name and attribute checks. | [Memo factorial](/perf/experiments/parent-memo/README.md): first-use refusal/retry, fresh leaf collision, disjoint scopes and join, no-op and failed publication, named-path semantics. Compare fresh, clean and mixed-update runs before enabling on any existing-target path. |

**Compatibility and rollout.** Begin with additive library interfaces and an
opt-in sync route. Move the existing diff/visitor and JW call sites onto shared
internals only after matching their observable records, selection and error
ordering, prune/coverage, and partial-progress behavior. Preserve early/late
visitor ordering, source-before-target failures where promised, and JW's
fail-fast receiver order. Declared native manifests still have their separate
ownership, complete-coverage and adoption checks. New neutral traversal starts
in-process; existing cursor formats and their [refresh and restoration
rules](/doc/continuation/README.md#what-restoration-validates-refreshes-and-trusts)
continue to work. A resumable neutral reducer requires an explicit versioned
contract for caller state, not serialization of a live batch. Coordinate a
provider version and JW's exact dependency pins when shipping; keep selecting
the old route possible until consumer acceptance. No experiment environment
switch becomes the production API by accident.

**Verification at integration.** Use real command entry points on disposable
Btrfs fixtures; time plain release builds separately from traces. Compare
stock, enabled-but-inactive, private-staged and private-direct on the same
donor, including a small case and directory-heavy 750/1,500 × 8 cases. Record
provider and whole-command times, CPU, clones/renames, plus clean reseed and
a mixed existing-target control. Do not add private-publication and memo speedups;
a combined claim requires all four combinations. Use [route counters and
optional traces](/perf/experiments/routes/README.md) to attribute reads,
live/finished scope hits and peak index entries; separately count donor
listings, late facts, action slots, live/queued preparations and retained bytes.
Observer-off remains the default. Run affected default and feature-on nextest,
Clippy and docs; use real reflinks for JW creation tests and preserve
fresh-process continuation tests for existing APIs. A faster run with missing
effects, incorrect coverage, or changed rollback outside the agreed boundary
fails the gate.

## Decisions for comment

Use the stable IDs below in review comments. Cite a workload, caller or failing
case and the contract you would change. Record a decision and its reason here
when the responsible owner makes it; until then these are recommendations.

| ID | Proposed resolution | What would change it? |
| --- | --- | --- |
| <a id="r1"></a>**R1 · Public walk** | Make neutral observations, explicit side membership and consumer-owned postorder finish the primary new API. Keep the paired diff projection and optional mirror. | A real reader cannot obtain its coverage or ordering without rebuilding the frontier, or a current caller cannot preserve its callback/error contract. |
| <a id="r2"></a>**R2 · Retention** | Stream the live group with zero queued future preparations initially. Reinspect for a deferred receiver; a retained preparation must have an explicit budget. | A measured mixed-lane workload justifies a bounded handoff window. Specify who charges bytes, what happens on overflow, and what survives a pause. |
| <a id="r3"></a>**R3 · Parent identity** | Keep named-path, stable-tree semantics. Offer narrowly scoped positive admission reuse; defer held-object execution and a global cache policy change. | A consumer needs to detect a replaced ancestor on every write or follow a moved object. Decide how staging, publication **and cleanup** will agree before promising either. |
| <a id="r4"></a>**R4 · JW visibility** | Pilot required private publication under the measured preconditions. Recommend the eligible preference for fresh JW creation only after review of failure visibility. | JW requires a partially visible payload, publication under a shared parent, preservation of colliders through rollback, or cross-platform parity. Each is a distinct contract. |

**Handoff:** start the library review at R1/R2 using the mixed A/B example;
start the independent JW/provider review at R4 using the two failure boundaries.
R3 can proceed as a separate opt-in candidate. Choose those contracts before
spending a release on type names, a new cache backend, or a new checkpoint format.
