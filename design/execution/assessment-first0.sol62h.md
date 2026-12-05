---
type: ExperimentReport
title: Assessment-first boundary through three real consumers
description: A fixture-based comparison of read-only report, postorder assessment, and optional mirror at the existing inspection, traversal and effect boundaries.
resource: /design/execution/assessment-first0.sol62h.md
status: exploratory
generated: { by: "model:openai/gpt-6.2-sol#high", at: 2026-12-05 }
sources:
  - resource: "opencode://ses_dbc5dcbc0ffe6Vutf7zN7Rg1OI"
    title: Commission, implementation, common-fixture runs and assessment-first findings
  - resource: /examples/assessment-first/README.md
    title: Checked-in specimen, fixture and reproducible commands
  - resource: /tree/compare/src/walk.rs
    revision: 8b6afced
    title: Filtered paired iteration and internal reduction
  - resource: /tree/compare/src/coordinated/mod.rs
    revision: 8b6afced
    title: Caller-owned immediate projection, paired child admission and internal returns
  - resource: /tree/inspect/src/shared.rs
    revision: 8b6afced
    title: Group acquisition, comparison and selected batch validation
  - resource: /tree/inspect/src/source.rs
    revision: 8b6afced
    title: Source lease, optional idle retention and diagnostic units
  - resource: /transfer/sync/src/coordinated/mod.rs
    revision: 8b6afced
    title: Joined production comparison preparation and applications
  - resource: /design/execution/flow0.gpt6a.md
    title: Earlier split between paired traversal and recursive application
  - resource: /design/observation/returns0.sol61h.md
    title: Current runtime fact, immediate preparation and continuation ownership map
  - resource: /design/actions/dispatch0.gpt61sxh.md
    title: Optional application dispatch and distinct accepted-work returns
  - resource: /design/architecture/statement0.gpt6a.md
    title: Prior bets about observations, postorder results and optional execution
verification:
  method: Fixture comparison and assertions using the standalone package on Linux; rebuilt and ran the existing cursor and walk executables on equivalent roots
  result: 7 default and 8 mirror-feature tests, both clippy profiles, formatting, and default dependency boundary verified
---

# Assessment-first boundary through three real consumers

**The strongest gap is a public all-interior descent and finish seam.** An
ordinary read-only drift reporter already uses a small comparison-only call
site, and a consumer can inspect/count all interiors today without sync. To do
the latter while sharing donor work, the consumer has to own the recursion
or build alongside the paired frontier. The specimen owns a small postorder
fold over the existing grouped inspector. Its caller sees physical presence and
comparisons; the inspector still constructs and validates filesystem actions
internally. Those are two distinct boundaries to evaluate.

The [runnable example](/examples/assessment-first/README.md) is a standalone
workspace; base `8b6afced`. No production interface or architecture is selected
by this experiment.

## Current interfaces on the common fixture

The donor contains a changed file, an equal file and `new/{a,empty/}`. A lacks
`new/` and has `retired/old`. B has `new/empty/` and a directory `new/a/` with
`old`, where the donor has a regular file. The early `new` difference is a
source-only boundary for A, a paired child for B. Tests check content, namespace,
mode, inode, mtime and ctime of stable owned Linux fixtures. Reading may update
atime according to filesystem policy.

| Call site and ownership | Observed result and friction |
| --- | --- |
| [Ordinary `walk`](/examples/assessment-first/src/lib.rs) | A yields the root delta; B yields root and `new`. B's clean empty directory is examined but not yielded. Equal leaves are not drift records. No per-entry `Action`, copy policy, handlers or effect dependency at the call site. A's `Summary::is_complete()` is compatible with only one visited directory: the one-sided pairs entered the comparison as opaque boundaries. |
| [Legacy inspector adapter](/examples/assessment-first/src/lib.rs) | `inspect_directory` can return an empty immediate batch and an all-slot operations view, including equal leaves. Naming `Copy`/`Remove` at the call site matches the existing cursor but isn't required: the same source-only batch inspected with `Purpose::Compare` returns the same diff and proposes two actions. Reading presence and directory kind from facts is sufficient to choose recursion. This call creates a new source session per batch; consecutive receiver calls don't share that session. |
| [Stock coordinated `next_group_with`](/examples/assessment-first/src/lib.rs) | Gives genuine joined acquisition and arbitrary immediate lowering `T` even for clean batches. Membership is A+B at root and B only at `new` and `new/empty`. A's two one-sided edges, and B's directory side of the `new/a` collision, don't reach inspection. A missing lane in a group has no outcome. `settle` folds paired returns into built-in summaries; `T` isn't folded, persisted or delivered to a caller finish hook. |
| [Production `SyncCursor`](/examples/assessment-first/src/mirror.rs) | On fresh roots, `next_group` acquires live prepared inputs, then `apply_many` disposes pending applications before advancing. Sync recurses on opaque work. Both lanes satisfy their requested mirror, each copies two files, and equal leaf identity and donor state are preserved. A's obsolete tree is removed; B's collision is replaced. The independent assertion walk is in the test only. |

I rebuilt the [existing cursor executable](/examples/cursor/README.md) and
ran `start --units 2` and `resume --units 6` on each equivalent fixture. Each
lane finished four directories and produced the same final counts below.
Before/after input snapshots were identical. Its generated summary is an
emitted result, with saved cursor state outside the trees. The same test
geometry on the [existing walk executable](/examples/walk/README.md) illuminated
a different finish: A created two containers, wrote two changed/new leaves
and three external reports, and retained `retired/old`; B blocked on the shape
collision in `new` after updating the root's changed file. Its report counts
settled leaves according to that example's program. Neither this example's
collision refusal nor its target retention is a limitation of the core mirror.

## Small adaptation and coverage

The [prototype](/examples/assessment-first/src/assessment.rs) defines a lane's
directory sides, an immediate count plus child edges, and a postorder result.
The shared driver groups edges by native name. The legacy adapter services
one lane at a time. The staged adapter sends all participating lanes to the
actual `inspect_group` with one `Purpose::Compare`, supplied routes for the
directory sides physically present, `StatKey`, and `NoExecutionDemand`.
It projects the returned shape and comparison, then drops the preparation.
It does not list entries, stat leaves, read bytes, or implement a comparison
algorithm. It does own recursion, so this is not stock coordinated traversal.

| Result coordinate | Sides at that directory | Descendant union slots `(equal, changed, source-only, target-only)` |
| --- | --- | --- |
| A root | both | `(1, 1, 3, 2)` |
| A `new` | source only | `(0, 0, 2, 0)` |
| A `new/empty` | source only | `(0, 0, 0, 0)` |
| A `retired` | target only | `(0, 0, 0, 1)` |
| B root | both | `(3, 2, 0, 1)` |
| B `new` | both | `(1, 1, 0, 1)` |
| B `new/a` | target only | `(0, 0, 0, 1)` |
| B `new/empty` | both | `(0, 0, 0, 0)` |

A directory's own slot contributes to its parent; matched directory slots
are structurally equal, and the file/directory collision is one changed slot.
These are exact counts of the admitted observations, not byte-equality claims.
The two adapters emit the same eight postorder results with one emission per
visited lane and coordinate. Skipping the empty directory in just A still leaves
A's ancestors partial while B finishes that coordinate. Skipping nonempty
`retired` preserves its visible parent slot and excludes its unseen child.
A real unsupported socket in the last scheduled A batch leaves five earlier
valid finishes and no unfinished-ancestor or failed-directory finish. This
toy driver is fail-fast across the group; independent lane failure is a
capability of the existing `Coordinated` machine. There is no claim about
exactly-once external delivery, retries, concurrency or continuation.

### Where selection enters

- The compatible-leaf `Comparator` is already neutral: `ComparisonInput` is
  shape, required facts and paths. The inspector resolves structural equality
  and differences, then derives an action and validates selection.
- On the read-only hot path `Mirror` is a pure staged policy, not an applier.
  `next_group_with` runs with `NoExecutionDemand`. The neutral adapter reads
  the immutable selection's physical shape and relation; it never reads its
  installation/removal grants, action or proposed interior role. Still, its
  input type is `PreparedDirectory`: a batch has already paid for the
  selected-work model. As a negative probe, a staged policy that only does
  `omit_comparison()` refuses with “entry has no assessed baseline or explicit
  policy selection”. Omission suppresses comparator work, but does not ask
  for a published action-free observation. `PreserveTree` is an action with
  coverage implications, not a neutral request to count descendants.
- The legacy cursor's `Copy`/`Remove` labels can be hidden without granting
  authority or moving code. The material coupling is `Coordinated` building
  its frontier from `paired_children()` of the selected body. A richer value
  from `lower` cannot change that. Audit can inventory a single tree, but cannot
  produce these combined relation counts and caller-owned finish values.

This supports the life-cycle split in the earlier
[architecture stakes](/design/architecture/statement0.gpt6a.md#completion-construction-and-continuation)
and sharpens the [return map](/design/observation/returns0.sol61h.md#1-return-and-ownership-map):
immediate projection is already open to callers; acceptance and return are the
missing exposure. The [net flow](/design/execution/flow0.gpt6a.md#16-library-recursive-application-closes-the-one-sided-gap)
describes why effect-owned recursion covers work the paired walker leaves opaque.
The [dispatch experiment](/design/actions/dispatch0.gpt61sxh.md) concerns the later
trusted effect invocation; the assessment fold here had no need for that dispatcher.

## What sharing and optional cost actually mean

Idle donor retention was set to **zero**. Counters are completed acquisition
units in `SourceSession` diagnostics, not syscalls, byte traffic or timings:

| Read-only comparison | One joined A+B run | Sum of independent A and B runs |
| --- | ---: | ---: |
| Stock coordinated, root only | 1 listing, 3 entry metadata acquisitions | 2 listings, 6 entry metadata acquisitions |
| Stock coordinated, all paired directories | 3 donor listings | 4 donor listings |
| Grouped assessor, all interiors | 3 donor listings | 6 donor listings |

The staged adapter observed five donor entry metadata acquisitions in the grouped
full scan on this default Linux backend. Direction matters: B's target-only
collision interior and A's retired interior have no donor listing. A shared
source cell can answer both lanes' demand, and full A+B descent groups
`new` and `new/empty` even though only B is paired. The receiver's enumeration,
observations, leaf predicate evaluations and counts are lane-local. Route
admission is separately cached within an epoch; the counts above omit those
checks and structural root binding. The experiment does not quantify sharing
of content/layout recipes or readlink work; there are no symlinks in the fixture.

The mirror with retention disabled also recorded **3 paired donor listings and 2
opaque donor listings**. A copies `new/` at the root application barrier; B
compares it later at paired boundaries, so a grouped application interface alone
does not merge those dissimilar obligations. [Opaque cohort code](/transfer/sync/src/opaque/cohort.rs)
can join same-source opaque work dispatched together; successful idle retention
can reuse donor evidence across calls under its own lifetime limits. Two lane
installs are still two installs; the fixture's mirror copied 16 logical bytes
per receiver. This is no evidence of one shared content stream.

Both assessment modes exclude content/layout checking and effect-only demands;
the default comparison kernel doesn't open regular file contents. `LegacyFull`
asks for attributes and applicable link text even for many structurally decided
slots. Staged comparison requests attributes for compatible regular files and
literal text for compatible links, with separate kind resolution for admitted
names. On the default Unix listing backend a kind can itself require metadata, so
switching to staged does not imply fewer metadata calls on this fixture. Shape
alone can decide absence/type pairs, and richer recipes, execution preparation,
effects, owned event history and persisted state are optional. Complete union-slot
counts do require listing both present sides and closing their admitted
interiors; projecting a paired diff can't recover their hidden counts.

**Pass boundary:** each assessor mode is one traversal of its declared coverage,
though legacy acquisition repeats the donor listings across receivers. The mirror
runs directly from live preparation and its recursive application path. A caller
who first performs an exhaustive read-only assessment and then invokes the
separate mirror entry point has requested two runs. The scalar count/result
doesn't carry a reusable effect binding; inspection-time metadata or payload
reuse depends on the live prepared evidence and grant contract, not the fact
that the reducer reports success.

## Discriminating follow-on

Probe **one mixed-membership coordinate** (`new`, then its return) with an
action-free observation and explicit neutral directory edges. Have the same
live joined acquisition drive a count-only finish or optionally lower A into
the existing mirror shape, without a repeat donor listing for B. Force an
unrequested execution fact (or a failing acquisition) through that optional
lowering: determine whether it can complete before effect acceptance while
leaving the read-only result and ordering honest. Compare identical coverage and
facts with today's `inspect_group` adapter, and inspect whether the effect path
has to re-observe. If preserving the current live-preparation validation
requires a repeat scan, the evidence favors exposing the descent/return seam
first and keeping mirror preparation separate. If one validated observation
lifetime supports both, it becomes a concrete candidate for splitting
observation publication from action selection. This experiment doesn't choose
between them.
