---
type: ArchitectureInquiry
title: What can these trees do together?
description: "A library direction beyond independent diffs: join the evidence at a name, fold choices at directory boundaries, and carry only the remaining demand into a new operation."
resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
status: proposal
generated: { by: "model:openai/gpt-6.3-astra#xhigh", at: "2026-12-14" }
sources:
  - resource: "opencode://ses_d897d96aaffezlXfCzth2NqCTF"
    title: "Independent library architecture commission, source reading, drive-selection example and arithmetic check, design judgment and discriminating experiment."
  - resource: /README.md
    title: Library-first intent, ordinary drift model and trust boundary
  - resource: /design/index.md
    title: Sequence of design decisions, research and delivery
  - resource: /doc/architecture/README.md
    title: Current unified engine and preserved wider architectural intentions
  - resource: /design/roadmap/brief0.gpt6a.md
    title: Original human premises and questions about ordinary work, composition and shortcuts
  - resource: /design/architecture/scenarios0.gpt6am.md
    title: Original ordinary, receiving-workspace and generated-assessment compositions
  - resource: /design/architecture/statement0.gpt6a.md
    title: Early bets on origins, actions and completion
  - resource: /design/architecture/draft0.gpt6a.md
    title: Typed work, generated claims, residual modes and source sharing
  - resource: /design/architecture/draft1.gpt6a.md
    title: Independent destination projection as the test of a coordinated walk
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: Accepted replacement direction, D1–D4 and locked operator decisions
  - resource: /design/architecture/assessment-first-annealing0.gpt63a.md
    title: Reader beside a writer, active state and explaining an operation
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    title: Prior proposal for a borrowed selection and return fold
  - resource: /doc/consumer/jj-waltz.md
    title: Actual 0.13 consumer roles and coverage gates
  - resource: /design/execution/assessment-first0.sol62h.md
    title: Earlier grouped assessment experiment and scope of savings
  - resource: /design/execution/contracts0.gpt61sxh.md
    title: Ordered acceptance, typed goals and the walking specimen
  - resource: /design/actions/generated0.gpt6am.md
    title: Output reservation, satisfaction and when virtual discovery earns its cost
  - resource: /design/actions/protocol0.gpt6am.md
    title: Clean-tree generated output and separate installation obligations
  - resource: /design/transfer/modes0.gpt6am.md
    title: Scoped substitution and sufficient reduction evidence
  - resource: /design/transfer/multi-target0.gpt61sxh.md
    title: Demand isolation, distinct costs of facts, bytes and installations, and the case for detaching receivers
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Human-corrected meaning of selectable evidence and transient comparison state
  - resource: /design/comparison/delivery0.gpt6ax.md
    title: Pre-cutover evidence on source reuse and sampling
  - resource: /design/performance/cutover-log0.gem4nh.md
    title: Entry 8 allocation, listing and timing controls at the unified engine cutover
  - resource: /tree/api/src/lib.rs
    revision: f0c6a1501de903942cf15d4f8c2463d25e4bba00
    title: Embedding surface for the proposed consumer
  - resource: /tree/inspect/src/observation.rs
    revision: f0c6a150
    title: Physical and declared domains, native union, masked lane views, selection of comparison and listing attribution
  - resource: /tree/inspect/src/recipe_acquire.rs
    revision: f0c6a150
    title: Cheap rejection, source memo, bounded scratch and paired exact-byte reads
  - resource: /tree/compare/src/walker.rs
    revision: f0c6a150
    title: Group borrow, lane state, child membership, parent accumulator, failure and cleanup
  - resource: /transfer/sync/src/stream/policy.rs
    revision: f0c6a150
    title: Local selection, preview and publication inheritance
  - resource: /transfer/sync/src/stream/mod.rs
    revision: f0c6a150
    title: Mixed read-only and writer loop, lazy scopes and live sealing
  - resource: /transfer/sync/src/seed.rs
    revision: f0c6a150
    title: Create-absent installation of a supplied leaf list
verification:
  method: "Read the provider at f0c6a150 and its delta from 1186a0e9. Independently enumerated the seven nonempty drive subsets and per-project minimizing assignments with inline Python."
  scope: "Worked arithmetic and source-level feasibility only. The applications, Rust sketches and alternative I/O schedules are proposals, not executed prototypes or benchmark results."
---

# What can these trees do together?

I would make the next flagship example of `diff-dirs` **a program that
lets you unplug the comparison drives before you decide what you want**.

Three field drives have different subsets of a master collection. You can
take two. Which two? How much needs to go on a little fourth drive? What if
one project has to run off a single base drive? Can you give me *just* the
missing files? None of these questions asks for a mirror. None requires
another filesystem traversal engine. The answer to the second question can
change the purchase order; the answer to the third can change the first.

My bet is that **correspondence** is the library's most valuable product.
Put the right facts about the same name in several trees in reach of a Rust
program at the same instant. Let that program make a small result for the
name, throw the facts away, then combine those results at a directory.
The result can be a *choice still open to the caller*. Once the caller
chooses, feed the remaining names back into an ordinary, freshly bound
operation.

I would invest in that composition before adding another kind of writer, a
general virtual filesystem, or a durable catalog. I would also keep competing
for the fastest ordinary two-directory walk and the fastest fresh local
copy. The case for the architecture depends on being able to **decline**
most of it.

## Pick two

Here is the entire planning problem. Six regular files under a stable
master `S`, sizes in arbitrary units. A letter means that drive can supply
the *corresponding* file: same native relative path through real directories,
same regular kind, exact logical bytes. Extra names on a drive don't matter.
We don't require modes, timestamps, empty containers or allocation layout.
The files have to be supplied whole; no compression, renaming or reuse across
different paths. These are the field application's terms.

| Master path | Size | Good copies |
| --- | ---: | --- |
| `north/day` | 8 | A B |
| `north/night` | 6 | B C |
| `south/day` | 7 | A |
| `south/night` | 5 | C |
| `common/legend` | 2 | A B C |
| `common/calibration` | 1 | none |

A has 17 good units, B 16, C 13. Take the two best drives individually
and you leave five perfectly usable units behind. **Take A and C** and
your supplement is just `common/calibration`. Even all three drives together
can't do better.

Now the operator says: “The field reader mounts one base drive per project,
plus the supplement. We can't switch base drives between files in a project.”
The three top-level directories are projects. The master and drives are
identical to a minute ago. **Take A and B.** Use B for north and A for south.
Put `south/night` and `common/calibration` on the supplement.

| Bases available | Supplement, free mixing | Supplement, one base per project |
| --- | ---: | ---: |
| A | 12 | 12 |
| B | 13 | 13 |
| C | 16 | 16 |
| A B | 6 | **6** |
| A C | **1** | 12 |
| B C | 8 | 8 |
| A B C | 1 | 6 |

The distinction is **where the choice is made in the tree**. For each file
`f` form the bit mask `M(f)` of good copies, and let `w(f)` be its master
length. For a nonempty set of available drives `P`:

```text
free(P)   = sum over files f:     w(f) if M(f) & P == 0, else 0
base(P)   = sum over projects d:  min over j in P: missing(d, j)
missing(d, j) = sum over files below d not supplied by j: w(f)
```

The free-mixing answer fits in **eight counters**: add `w(f)` to `H[M(f)]`,
then sum the buckets disjoint from `P`. For the other answer, carry three
missing-byte totals up each active directory. **At a project return** add
the minimum for each allowed `P` to a small table at the root. Don't take the
minimum at each leaf or wait until the whole tree returns. The first permits
drive switching and the second prohibits switching even *between* projects.
Track file counts too: a missing zero-byte file needs a name even when the
quote is zero. Use checked arithmetic and a stable drive ID to break ties.

Every *clean* entry participates. We need the *inside* of a missing subtree.
Even an empty project can return a valid zero-cost assignment. Two kinds
of streaming make the calculation small:

* **Across a name** we can discard the individual observations as soon as we
  have the mask. Independent final totals lose this information. Two drives
  with one good file apiece may have the same file or different ones.
* **Up the tree** we can discard the file masks as soon as the appropriate
  totals have absorbed them. A global mask histogram loses project boundaries.
  Returning *only* the cheapest drive at a child loses the alternatives a
  parent may need.

The output can be a tiny function of future inputs. Choose a subset after
unplugging the drives, change the capacity constraint, price a spare, or ask
what happens if A stays home. We had to anticipate the **family** of questions,
including the project boundary. An eight-counter result cannot answer a new
question about arbitrary subdirectories tomorrow.

### Getting the files costs something different

I want the caller to see the price of turning a quote into a construction.
Here is the application interface I would like to write; `survey`, `choose`
and `supplement` are **application** functions, `seed_leaves` is real:

```rust,ignore
let survey = survey(&master, [&a, &b, &c], Save::Witnesses(&spool))?;
// Close the survey. The candidate drives can leave now.
let trip = survey.choose(2, OneBasePerProject)?;
let paths = survey.supplement(&trip, &spool)?;
seed_leaves(&master, &empty_patch_root, paths, CopyPolicy::Copy, NoCheck)?;
```

`Save::QuoteOnly` would retain no paths. To make the supplement after the
drives leave, also stream `(project, native relative name, good mask)` into
an application-owned file and keep or emit the three totals per project.
Record the ordered drive identities, master generation, domain, predicate
and project rule once. For a chosen trip, pick each project's winning base
from its totals; keep precisely the rows lacking that bit. For free mixing,
keep rows with **no** chosen bit set. This file also tells a field reader which
drive to try for every other name. There need be no new tree at the field
end: a mapping plus a directory of exceptions may be the finished product.

That's linear output in the names. If the drives will stay, another scan
after the choice may be cheaper. If the choice is already known, emit only
the exceptions as they arise where the rule permits it. For one base per
project, the winner isn't known until return: spool a project, retain its
rows or reread it. No iterator design abolishes this dependency.

The [existing seed operation](/transfer/sync/src/seed.rs#L119-L166) binds
the master and an existing, disjoint patch root, prepares a
[real manifest](/transfer/sync/src/listed/manifest.rs#L22-L98), and installs
declared absent leaves, refusing occupied leaves. Charge memory for **all
selected paths and their index**. Charge fresh route and installation I/O.
The field program keeps the master frozen through that call and uses the
survey only for the named drive generations. If it can't do that, a historical
quote can still be useful; the old file list no longer establishes a usable
kit. `seed_leaves` doesn't verify a trip, make a partial kit publishable or
grant the right to overwrite anything on the drives.

Here is the architectural trick I like most: **a read of four trees generated
an input to an operation on two trees, one of which did not even exist at
survey time**. We needed no cross-drive transaction, transferable write
permission, generated file kind, or new variant of `PlannedAction`.

## How much of this is already in the library?

I read provider `f0c6a1501de903942cf15d4f8c2463d25e4bba00` (0.13.0),
including its changes after the [previous assessment](assessment-first-annealing1.gpt63a.md).
The [architecture home](/doc/architecture/README.md#current-architecture-0130-unified-rfc1-engine)
and [design map](/design/index.md) distinguish the cutover from earlier
designs. I take [RFC1's engine choice](assessment-first-rfc1.gem4nh.md#core-architectural-verdict)
and [operator decisions](assessment-first-rfc1.gem4nh.md#54-locked-operator-decisions-ready-for-slice-2-locked)
as ground: one traversal owner, sync-free observation, soft stops, cheap
direct writes, separately chosen isolation, forward-only quiet checkpoints.
The following interpretation and new applications are my proposals.

The named prior `design/architecture/assessment-first-zoomed-out0.gem4nh.md`
was absent from this checkout and its visible history, including on the
document pass. I couldn't compare directions with that inquiry.

### The interesting data is already together

The [physical observer](/tree/inspect/src/observation.rs#L1442-L1601)
builds a native-name union with a donor cell and relevant target cells. If
no target needs listing it can go straight from a sorted source listing.
The [declared and census paths](/tree/inspect/src/observation.rs#L1602-L1763)
give the same machinery radically different questions: look up exactly
these names or ask what is really here on the receiving side. The
[public view](/tree/inspect/src/observation.rs#L960-L1077) projects back
*by lane*, with demand masking. A lane is one participant's interpretation
of the coordinate. Its slot number is local. Never join two general lane
views by array index.

The [walker](/tree/compare/src/walker.rs#L375-L432) lends the group before
it [regroups chosen edges by child name](/tree/compare/src/walker.rs#L1775-L1846).
The [postorder return](/tree/compare/src/walker.rs#L618-L651) owns this
lane's accumulator and can borrow its parent's. The two dimensions we need
are already there. The public programming model leads the reader down each
lane; the more unusual opportunity is to read *across* them while they meet.

The [earlier group experiment](/design/execution/assessment-first0.sol62h.md#what-sharing-and-optional-cost-actually-mean)
asked whether two assessors could get their own results with fewer source
acquisitions. The current [mixed-lane fixture](/tree/compare/src/walker_tests.rs#L24-L95)
shows the lending loop and separate empty-directory returns to build on.
The [coordinated design's projection invariant](draft1.gpt6a.md#projection-invariant)
is still exactly the right test for that job. I want a **second** test:
can a caller compute a result no *individual* lane owns, without retaining
all those results by path? An independent walk per drive followed by a
correct name merge is a perfectly good oracle. Sums of independent reports
aren't.

### A first implementation entirely in user code

Start with the [tree facade](/tree/api/src/lib.rs#L37-L55), `file-comparison`
enabled, sequential, no prefetch. Use one real lane per drive. Require all
roots to be real directories. Choose `DirectoryInput::Physical`. A small
`ObservationPolicy` can make this a dense join **by construction**:

1. In `names`, admit every master name and drop drive-only extras. Use this
   rule only with physical listings. A requested exact name has a different
   pre-lookup state. Keep the master domain identical in every lane.
2. In `shape`, enter a master directory with `BOTH` if the counterpart is
   a real directory. Otherwise enter `SOURCE_ONLY` carrying `NoBaseHere`:
   the missing or blocking path means this drive cannot supply any descendant
   at that coordinate. Still discover the master children, even when *every*
   drive is missing that directory. Never follow a link to get a match.
3. Ask for source file attributes for weights, including for a file missing
   everywhere. Choose `ComparisonRecipe::exact_bytes()` for regular pairs.
   A missing or incompatible counterpart supplies no bit. Require supported
   master kinds; reject an indeterminate required comparison. Directory
   `Equal` is structural. The [evaluation path](/tree/inspect/src/observation.rs#L2101-L2264)
   distinguishes the compatible leaf, structural and omitted cases.
4. While `Step::Group` is borrowed, require the expected set of participating
   lanes. Check equal lengths **and native names** across these intentionally
   dense views. Compute rows and the local totals without cloning paths for
   a quote. End the immutable borrow; install the local value once, then
   `commit_default()`. No stateful work in `names`, `shape` or `validate_lane`;
   these may run speculatively.
5. Dedicate one of the three real lanes to carrying the *joint* accumulator
   in addition to its own observations. Every master directory has that
   lane by construction. `LaneSpec::with_state(root, (), None)` with
   `A = Option<Box<Totals>>` lets pending siblings start small; allocate
   the totals on entry only for the carrier. Reduce through its `Finish`
   and `parent_acc`. No parallel stack shadowing the walk. No dependency on
   the order of the other lanes' finishes: all inputs to this answer were
   **read-only group facts**. It would be wrong to fold future peer write
   successes this way.

In outline, using the existing pull shape, eliding error plumbing:

```rust,ignore
while let Some(step) = walk.next_step()? {
    match step {
        Step::Group(mut g) => {
            let local = read_aligned_master_names(&g, &mut tentative_output)?;
            *g.lane_acc_mut(CARRIER).unwrap() = Some(Box::new(local));
            g.commit_default();
        }
        Step::Finish(f) if f.lane == CARRIER => {
            let subtotal = *f.acc.unwrap();
            if let Some(parent) = f.parent_acc {
                parent.as_mut().unwrap().absorb(&f.relative, subtotal)?;
            } else {
                candidate = Some(subtotal);
            }
        }
        Step::Finish(_) => {}
        Step::Cleanup(f) => invalidate_survey(f.primary_error),
    }
}
// Accept the candidate only after checking every required lane and the spool.
```

For this strict application, a failed required lane voids the quote. On
local or spool failure discard tentative output, abort remaining work and
drive cleanup; don't use the sketch's early `?` as a cleanup protocol.
Never append a presented group twice if it is dropped and presented again.
Publish the output only on joint success. This is **application** acceptance,
not a demand for stronger cancellation in the library. Pruned extras may
rightly make physical-union coverage partial. A successful quote must
account for every *master* name, independently of that flag.

This fairly plain implementation is my control. It also exposes the cost
of pretending this is three separate questions: under a wholly missing
subtree it carries three logical lanes to say “no” three times. It needs
one master inventory there. With a hundred drives I'd want to retire each
impossible base at the ancestor, inherit a negative mask, and keep just
one inventory path when the last contender leaves.

## The seam I would make valuable

**Offer two readings of a group, and one way to advance it.** Keep the
existing lane view. Try a small borrowed projection over chosen lanes in a
consumer first. Make it pleasant enough to implement the field survey and
the [layer linker](#a-linker-for-directories) below. For example:

```rust,ignore
// Proposed read-only view; not a new callback in ObservationPolicy.
for row in group.correspondences(&participants) {
    let name: &OsStr = row.name();
    for (lane, entry) in row.members() {
        // entry is the fact-masked EntryView for this lane and name.
        consumer.note(name, lane, entry);
    }
}
```

The contract I'd be prepared to carry:

* Rows are in native basename order at **one** coordinate. Members are in
  stable binding order. A row is the union of exposed names in the chosen
  views. No raw donor slab, no universal source facts, no resurrection of a
  name pruned by every chosen lane. The caller already has access to these
  lanes. This is an easier way to read them, not authority for one policy
  to inspect its peers.
* A missing **member** means no view here. A member can explicitly report an
  absent counterpart. These are different. A sparse join cannot tell you
  whether a missing lane failed, declined the region, never asked for the
  name or had no corresponding child. A consumer needing a negative answer
  must bring the domain rule, actual observations or an inherited exclusion
  like `NoBaseHere`. A query must not read peer facts through an unrequested
  side. A stat match and an exact-byte match can't silently enter the same
  mask.
* Reading a row does no I/O and advances nothing. It borrows the group.
  Drop the view before explicit enrichment or a consuming commit. No indices
  survive as path identities, no per-row allocation contract baked into a
  return type. A simple implementation merges ordered lane cursors with one
  head per lane. A denser implementation can exploit private slot indices.
  **No transposed copy of the directory** is the goal; extra cost is for the
  requesting reader only.

This leaves an important asymmetry. We can **read together** before we can
**finish together**. For the survey a carrier works. For sparse, overlapping
domains, there may be no lane visiting every relevant child. If a second
consumer really needs that return, try one extra *optional aggregate per
active coordinate* in a fold adapter. Initialize it on accepted group entry,
merge child values in native order, close when the agreed child obligations
settle. Give it its own required membership and failure rule. Don't call the
last lane's `Finish` a joint success, invent a synthetic writable target, or
multiply cleanup work into a separate traversal. I wouldn't enlarge every
`Step` or checkpoint to save the survey's carrier trick.

### The line between reading and acting

The newest provider revision gives a useful example of the right separation.
[`SelectionBuilder::preview`](/transfer/sync/src/stream/policy.rs#L433-L456)
runs a real selector with exhaustiveness checking and returns lane-local
planned operations, kept-leaf count and descents without execution-only
payload enrichment. It can price some *proposed work* on a borrowed group.
It neither proves those operations will succeed nor prices a choice among
combinations of trees. The field survey needs no effect policy at all.

Similarly, [`CreateMode::Default` versus explicit `VisibleDirect`](/transfer/sync/src/stream/policy.rs#L67-L120)
lets an application distinguish inherited and chosen publication;
[`LaneError::is_abort`](/tree/compare/src/walker.rs#L183-L192) distinguishes
an explicit stop; the [donor listing split](/tree/inspect/src/observation.rs#L1595-L1601)
describes a physical group's shape. Don't multiply that listing by the
number of consumers. Selection, execution and acquisition are answering
different questions. I would keep the [earlier suggestion of a writer return
fold](assessment-first-annealing1.gpt63a.md#what-the-library-should-own-next)
available for callers needing actual publications. I would resist routing
all interesting results through that fold.

In particular, **a cross-lane answer should have less power than a local
writer**. If the result of a survey says to do something, express it as
remaining demand: a finite set of desired names, an output value, a region
to examine, a predicate still needed. Bind it to the roots and authority of
the *next* operation. This is cheap when the remainder is small. When every
file in a fresh checkout is wanted, making a list first is an expensive way
to express “all.” Use the [direct stream](/transfer/sync/src/stream/mod.rs#L591-L705).

## Other users that pull the design apart

### A linker for directories

A toolchain builder has an SDK, compiler tools and a sysroot, unpacked by
different teams. “Can I expose these trees under one prefix? Who claims
`lib/libz.so`? Does someone's file hide someone else's `include/`? Which
overlaps are byte-identical?” There is **no canonical donor** and there
may never be a destination. The deliverable could be a conflict view in a
build UI or an application-owned mount description.

Use target-only lanes for the layers and `DirectoryInput::TargetCensus`.
Today's [root binder](/tree/compare/src/walker.rs#L745-L806) still takes and
probes a source path: supply one real layer root there too for this read-only
experiment. No source side enters traversal; the census requests no donor
child lookups. Descend each directory where it exists. Ask for kind, omit
pair comparison, and merge **sparse** exposed members by name. Single-owner
leaves need no content access; directories may combine. Even with no explicit
attribute demand, unknown listing hints can still cost a stat.

For an exact, case-sensitive prefix the application can report a directory
versus leaf conflict immediately and decide whether to inventory the hidden
subtree. Uniqueness requires complete relevant layer listings. A refused
layer leaves an incomplete answer. Case folding, precedence, permitted
overlays and whether equal payloads with different modes are compatible
belong to the builder. If its destination aliases native names, the builder
must regroup by that destination's rules before treating claims as disjoint.

There is no target-to-target verdict in a census. Here's a cheap way to
obtain one without a peer-comparator framework: collect just contested
regular names, pick the first actual claimant of each as reference, group
by `(reference, other)` and do exact-name walks with those real roots,
declaring the routing prefixes as well as leaves. For *all identical?*,
comparing each to the reference suffices. For *which equivalence classes?*
two losers can still equal each other. Ask more or stop at the weaker answer.
Count repeated root/prefix binding and reads. I'd bet on a second pass when
the contested set is tiny; if most names collide this argues for live
comparison between selected members of a row instead.

This consumer wants a sparse union and selective escalation. The field survey
wants dense correspondence and every candidate examined. They can share a
borrowed reading without sharing an ontology of “best file.” If these are
both good users, I'd give a **collection of peers** a first-class read-only
binding before giving it a generalized writer. Keep a privileged source for
the very common asymmetric case.

### A publisher whose inputs compare clean

A documentation server publishes a static tree and a search index per
language. The next generation starts as a private copy of the previous
pages. A release changes the tokenizer but no page bytes. The correct page
diff is empty; every language still owes an index. An editor wants to know
what will appear under a language with no pages. This scales up the
[empty-root output experiment](../actions/protocol0.gpt6am.md#clean-physical-inputs-with-selected-work-complete-trace):
empty and unchanged are useful positive results.

The application chooses and freezes page inclusion, language boundaries,
tokenizer version, external inputs and output names. A read-only group
selects page work. An application reader does the actual parsing outside
speculative policy; do not pretend a comparison hash supplies text or saves a
parse. A child returns a compact index fragment reference or a mergeable
partial value. On language return the producer emits the index, on root
return an index of languages. Store large fragments in an explicit app-owned
output area; the traversal need only carry outstanding references. If the
tokenizer requires global statistics, pay for a second phase or a larger
intermediate result.

Use the regular writer for an ordinary payload generation. Use disjoint,
reserved outputs for indexes. The publisher activates a generation only
when it has both results; an earlier page write isn't activation. A first
version can run two operations. If repeated enumeration matters, now there's
a real case for the [reader beside a writer](assessment-first-annealing0.gpt63a.md#what-i-would-insist-on-keeping-for-other-callers)
to return something richer than [stock read-only counts](/transfer/sync/src/stream/mod.rs#L605-L649).
If every source byte has to pass through a tokenizer and a byte copier,
*then* examine shared byte flow. A CoW clone that never needs userspace
bytes is an excellent reason not to impose such a pipeline on all copies.

This puts a sharper point on [generated discovery](../actions/generated0.gpt6am.md#result-and-recommendation).
A generated **result** need not be an **input slot**. If generated language
directories must themselves be traversed, joined with physical candidates
and reconciled under the same prefix, explicit origins, complete declared
domains, destination reservations and satisfaction rules earn their keep.
Until then, a real finish value and an ordinary installer go a long way.

### A consumer that should ignore almost all of this

A test runner has a prepared dependency directory and several new, isolated
sandboxes. It wants required reflinks on a compatible filesystem, a few
pair-wide exclusions and a usable result as soon as each sandbox is ready.
It can select a source-only descent, inherit a uniform region, and use the
ordinary stream's direct creation under whichever root publication contract
the runner chose. No survey, file reads for comparison, mask, name spool or
generated finish. A slow network mount joining the cohort may be worse
than running it separately. The [ready-cohort alternative](../transfer/multi-target0.gpt61sxh.md#2-bound-and-deliberate-lag-policy)
is a good trade for independent consumers willing to reobserve. It gives
up precisely the simultaneous evidence the first two users value.

[JW's real contribution](../../doc/consumer/jj-waltz.md#current-contextual-adoption)
is to demonstrate how far this last style can go: inherited selection,
ordinary and declared work, multiple receivers, and an outside owner that
cares deeply about complete coverage and final identity. Keep using it to
test the cost of the infrastructure. It has no obligation to become a
customer for a multi-tree question just because the library can ask one.

## Fast paths are choices about information

I would draw the cost boundary around the *answer requested* rather than
the number of hooks a user filled in. These choices are materially different:

| Answer | Work we can decline | Work we have elected to buy |
| --- | --- | --- |
| Ordinary drift | One-sided interiors, regular bodies, writer state | Paired discovery and the selected stat heuristic |
| Is at least one chosen copy good? | Later candidates once a positive witness suffices, **if scheduled that way** | Possibly every candidate to establish a negative |
| Which combinations are good? | Path retention for a quote, uninteresting extras | Every relevant membership, including overlaps and holes |
| Where are the exceptions for this choice? | Unrelated names on subsequent declared execution | Names or another observation; fresh physical write checks |
| Fresh population | Comparison against an empty interior, general policy where the region is uniform | Source discovery unless supplied, required payload facts, one installation per destination |

The distinction between *membership* and *a witness* is a potential large
fast path. Today's [`shape` and acquisition schedule](/tree/inspect/src/observation.rs#L1773-L1930)
has already paid for selected checks before a group reader can stop looking.
Breaking out of a row loop saves no such reads. A future existence-only
request could check cheap candidates first, then request the next exact pair
only while the answer is open. Its omitted checks must stay unobserved. It
cannot replace an independently promised audit of every lane. Try explicit
rounds on the residual names before adding interactive demand to the engine.

For **all** matches there is a different opportunity. The
[exact comparator](/tree/inspect/src/recipe_acquire.rs#L334-L359) reads a
source and a counterpart in bounded chunks for each pair. Suppose a file of
length `B` has `k` exact, equal candidates. Ignoring probes, that's `kB`
logical source bytes and `kB` target bytes. A bounded group of `q` candidates
could read a source chunk once, compare it to their individual chunks,
retire mismatches and continue. The equal-case source term becomes
`ceil(k/q) B`. One source buffer and one reused target buffer suffice for
serial comparisons within a chunk; keep at most `q` target objects open per
active group. Preserve short-read handling, actual EOF and binding checks,
per-target errors and result order. A slow peer now stalls the chunk.
This is a competing physical schedule for **one predicate**, not a claim of
less device traffic or a reason to funnel a clone through userspace.

The human-corrected [equality direction](../observation/equality-checks-pitch0.gpt6ax.md#application-control-is-the-feature)
is essential here. A named probabilistic hash may be quite sufficient for
one user. Layout, stat and content answer different questions. In the
[earlier N=8 campaign](../comparison/delivery0.gpt6ax.md#verification-and-measured-tradeoffs),
joined full-content comparison returned 43.75% fewer bytes on one mostly
equal fixture, while the short samples saved little and often cost latency.
That is earlier-engine evidence, not a prediction for a grouped exact reader.

Sharing can even **increase** pressure at the point we want to add a view.
At `2e2ec856`, [clean-wide joined versus serial A+B](../performance/cutover-log0.gem4nh.md#entry-8--slice-5a-diff-dirs-0130-whole-engine-cutover--complete-legacy-retirement-2e2ec856)
halved donor listings (4 to 2) and cut allocation requests (379,968 to
263,802), yet peak requested-live delta rose from 14,077,804 to 20,649,828
bytes. One lent group isn't a byte bound. Charge current listings, per-lane
views, pending edges, active accumulators, speculative results, file scratch
and caller-retained output separately. A new unconditionally materialized
row matrix would be a poor bargain.

For three drives dense masks are lovely. For 40 drives a dense table has
over a trillion buckets. Use only observed masks with a cap, accumulate
only the chosen candidate sets, or change the question. The best arbitrary
subset under a budget is an application optimization problem. I don't want
the core solving it or hiding its cost.

### A faster question: do we already know enough to choose?

There's a more ambitious use for explicitly unasked questions. Suppose we
deliberately haven't read A's `north/night` yet. Every pair contains B or
C, each of which has it. **All three free-mixing pair prices are already
exact.** Under the single-base rule A+C might now cost 6 or 12. A+B still
costs 6 and B+C costs 8. If any cheapest pair will do, choose A+B now. If
the field team prefers C in a tie, that one read can change the trip.

For each file keep two masks: definitely good and possibly good (including
the definite bits). Run the same two reductions on both. Optimistic
availability gives a lower cost bound, definite availability an upper one.
If a trip's upper bound beats every rival's lower bound, its identity is
settled even when its price isn't. To *construct* it, resolve its remaining
unknowns or deliberately supply a conservative, possibly larger supplement.
No extra observation is needed to prove the losers' precise prices.

This assumes a complete master inventory and honest bounds on the unknown
members. A failed listing doesn't bound the missing master bytes. In an
experiment, withhold selected comparisons explicitly and ask for decisive
names in a second declared pass; don't reinterpret a failed lane as a series
of successful omissions. The application knows which choices are still live.
The library can make the follow-up cheap without learning what a trip is.

## The other big fork: can a return replace a visit?

If this direction works, I would next try to make selected directory
answers **substitutable**. This is a more interesting incremental architecture
than keeping last run's file metadata in a map.

Imagine the field team receives a new master generation. North is immutable
and its identity is unchanged on the master **and each relevant drive**.
The application can supply the old north answer if it covers the same domain,
predicates, binding identities and choices. A per-drive missing vector can
stand in for a north project in the single-base calculation. It **cannot**
answer the free-mixing question: it lost overlap. A histogram answers that
one but cannot manufacture the patch names. A referenced immutable witness
segment could satisfy the latter. A previous publisher's page fragment can
be reused under the matching tokenizer, even if the site's release banner
changed elsewhere.

This extends the [earlier scoped reduction argument](../transfer/modes0.gpt6am.md#4-reduction-and-saved-mode-state).
The caller supplies identity and evidence. The reusable rule is narrow:
**supply what this parent would have consumed from a fresh child, or enter
the child**. Apply it at child selection, before paying for its listing.
For an order-sensitive result, occupy the child's normal return position;
don't fold a later known child ahead of earlier unfinished siblings. For
commutative counters the application can often do this today by incorporating
the known contribution locally and withholding that descent. Report supplied
versus observed regions separately. If another participant still needs to
enter, only the covered demand disappears.

The granularity matters. Replacing C invalidates a joint `ABC` histogram
for questions involving C. Project its masks onto A and B to answer questions
about those two; a separate new total for C can't reconstruct its correlations
with A and B. Regain them with matching per-name evidence or a fresh joint
walk. The summary you chose is also a decision about **what can change
cheaply next time**.

I'd keep this a read-side experiment. A source revision alone, directory
mtime or a stale report doesn't bind a live receiving subtree. A previous
answer never closes a new writer's permission scope. No recurring donor
audit or cache service belongs in ordinary use. A stored answer is also a
different object from [quiescent continuation](/doc/continuation/README.md#current-quiescent-continuation-quiescentsync--partsv6-0130):
the former can be input to a *new* question; the latter resumes one unfinished
run under its own assumptions. The [component-built walking specimen](/examples/walk/README.md#library-builder-and-manual-stepping)
and [ordered acceptance design](../execution/contracts0.gpt61sxh.md#one-ordered-owner)
are good precedents for explicitly owning the state a later step needs.
I would leave codecs, invalidation and the decision to retain answers with
the application until two real consumers need the same contract.

## What I would commit to while the shape is still open

The [original scenarios](scenarios0.gpt6am.md#three-component-compositions)
put ordinary copying, a native lifecycle and a generated continuation side
by side. The [early architectural bet](statement0.gpt6a.md#actions-and-generated-contents)
gave extensible action descriptors a large role. The [broader draft](draft0.gpt6a.md#1-design-position)
made the distinction between observations, wanted results, selected work and
progress explicit. I would take the latter further: **make it as normal for
a traversal to return an input to someone else's program as to run an action**.
Rust values, scoped borrows and ordinary functions give us a lot of this for
free.

| Make load-bearing | Keep open |
| --- | --- |
| Explicit naming domain, native coordinates, real origin and per-lane fact demand | How a caller stores identities, maps names or supplies a generated namespace |
| Access to the current whole group, including clean and one-sided work; one owner for child admission and returns | Exact row iterator, dense versus sparse storage, prefetch and physical batching |
| Local validation, success versus unwind, writer-owned publication and freshly bound authority | Which outputs must activate together and who hosts a composite read-side return |
| A cheap way to leave with a small owned answer, including the possibility of no answer on incomplete coverage | Its shape, later optimization, durable evidence, transport and any external executor |

The strongest competitor is to be **only** the superb local comparison and
copy library, with raw `Walker` as an expert escape hatch. I'd take that
future if these applications fit in a few clean functions over existing
views. A general tree-provider interface would instead pay off if unpacking
archives or materializing remote objects just to discover their names became
the dominant cost. The test for that future is a real *foreign naming
domain*, with ordering, completeness and acquisition costs of its own.
Neither a generated index nor a set of drives demands that abstraction.

My preference is a third direction: a superb local engine with a **small
public vocabulary for computing across trees**, starting as recipes users
can read. This favors hierarchically aligned work. Arbitrary rename matching,
global duplicate-content search, many-to-one mapping and dependency graphs
that cross unrelated subtrees will need an index, a different owner of
ordering, or both. I would rather interoperate with such a program through
explicit outputs than drag its data model through every directory visit.

## The first demonstration that could change my vote

Build **Pick Two** as an example against the existing public crates first.
No new trait. Make the master the six files above, in bytes, and let B lack
`south/` entirely. Make A's `north/night` a same-length, same-mtime wrong
copy. Put a directory where C needs `north/day`, an empty subdirectory
under `common/` on the master alone and an extra name on a drive. In a
second tiny fixture, give two drives one equal-size good file apiece;
switch from both having the same one to each having a different one.

1. Run the dense survey and an independent exhaustive oracle. Compare masks,
   project returns and all seven quotes. Permute the drive order with stable
   IDs. Show that the second fixture defeats a totals-only implementation.
2. End the walk, make the drive roots unavailable, **then** choose both
   winners. From the optional witness output and the unchanged master,
   construct the two supplements under separate empty roots. Verify their
   exact names and bytes and reconstruct each project's readable inputs
   against the oracle. Reprice in quote-only mode with no path spool. A
   required read failure must withhold the strict result. Separately try
   [the deliberately unanswered cell](#a-faster-question-do-we-already-know-enough-to-choose)
   and show when the choice survives it.
3. Compare the dense control with a sparse reader that retires impossible
   bases and retains one inventory path. Use a wide absent branch and a
   nearly identical set of drives. Count donor and target listings, admitted
   lane entries, actual comparison bytes, retained names, peak live bytes
   and what the *consumer* had to implement. Keep the ordinary two-tree
   and fresh-copy paths as cost controls if trialing provider changes.

What would persuade me? If dense alignment and one carrier read naturally,
**ship the example as the architecture lesson**. If sparse reading saves
substantial lane work but the application has to reconstruct the union or
fake a participant, try the borrowed row view and coordinate fold against
the layer linker too. If the dominant work is rereading the same large
master file, move the next experiment below the API to bounded exact fan-out.
If users always know their bases in advance, the more valuable feature may
be asking *less* through staged existential checks. If users mostly need
to revisit a choice after their inputs have disappeared, invest instead in
the explicit witness output and what an independently stored tree can say.

The most valuable result would be a caller who didn't think they were
looking for a directory diff library, who can now answer a new question
without writing a walker, storing a filesystem, or touching a tree they
only meant to read.
