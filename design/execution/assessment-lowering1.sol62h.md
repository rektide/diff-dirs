---
type: ExperimentReport
title: Action-free acquisition and optional mirror lowering at one mixed coordinate
description: A pinned Linux specimen tests neutral descent and caller-owned finish, late execution demand, and actual A-only effects without a repeat donor listing.
resource: /design/execution/assessment-lowering1.sol62h.md
status: exploratory
generated: { by: "model:openai/gpt-6.2-sol#high", at: 2026-12-05 }
sources:
  - resource: "opencode://ses_dbc4a80d5ffePHejlNYW2n3jTe"
    title: Commission, implementation, and verification of the mixed-coordinate lowering experiment
  - resource: /design/execution/assessment-first0.sol62h.md
    revision: 22ecb404987f28eaa93dfa413b5d9d73c1529853
    title: First-wave observation projection, grouped descent and stock mirror controls
  - resource: /examples/assessment-lowering/README.md
    title: Runnable experiment, patched source, and fixture assertions
  - resource: /tree/inspect/src/shared.rs
    revision: 22ecb404987f28eaa93dfa413b5d9d73c1529853
    title: Shared listing, physical selection, and completion of execution inputs
  - resource: /tree/inspect/src/source.rs
    revision: 22ecb404987f28eaa93dfa413b5d9d73c1529853
    title: Active source leases, retention, and diagnostic units
  - resource: /transfer/sync/src/opaque.rs
    revision: 22ecb404987f28eaa93dfa413b5d9d73c1529853
    title: Bound execution gate, recursive directory preparation, and physical dispatch
  - resource: /transfer/sync/src/apply.rs
    revision: 22ecb404987f28eaa93dfa413b5d9d73c1529853
    title: Physical execution demand and preflight of selected facts
  - resource: /design/observation/returns0.sol61h.md
    title: Prior distinctions among accepted observation, directory return, and accepted application
verification:
  method: Run the pinned patched workspace's Linux specimen and the existing inspector and sync tests with the experiment feature off
  result: Eight specimen tests and 195 feature-off regression tests passed; Clippy, formatting, and document checks passed
---

# Action-free acquisition and optional mirror lowering

**Yes, for this mixed coordinate under stable, bound inputs.** One donor
listing at `new` fed A's source-only counts and B's paired counts. A then
lowered those same cells through the existing mirror selector and the actual
effect preflight. A's mirror completed using the existing mutation kernel
with zero additional donor listings. The stock opaque recursion performed
two additional listings when the preflighted children were withheld from it.
Making lowering genuinely optional required a seam before action construction;
using it through execution also required an internal handoff into opaque
recursion.

[Run the specimen](/examples/assessment-lowering/README.md). The patch is
applied only to a scratch archive pinned at the first wave's `22ecb404`. The
production checkout and default feature set are untouched.

## One coordinate and its return

The donor has `new/{a,empty/,link -> a}`. A lacks `new`. B has
`new/empty/` and `new/a/old`; the latter `a` is a directory, whereas the
donor's `a` is a regular file. Neither receiver has `link`.

The action-free path reuses the actual source lease, physical listings,
ordered union, shape resolution, fact cells, structural comparison and
`StatKey`. Its entries contain name, shape, relation and demanded runtime
facts. It makes no `Choice`, baseline `Action`, install/removal authority,
selected interior, or `DirectorySelection`. The physical child sides come
from the observed directory kinds, including the directory side of a
collision. The bounded caller visits those edges and owns the count and
finish; an empty directory is a successful zero result.

| Lane | Postorder finishes and counts (equal, changed, source-only, target-only) |
| --- | --- |
| A | `new/empty` (0,0,0,0) → `new` (0,0,3,0) → root (0,0,4,0) |
| B | `new/a` (0,0,0,1), `new/empty` (0,0,0,0) → `new` (1,1,1,1) → root (2,1,1,1) |

The containing directory's slot is counted by its parent. Under the same
coverage, the stock staged inspector with `NoExecutionDemand` agrees on
all nine name/shape/relation projections but publishes nine selected slots.
Both observations acquire three donor listings (`/`, `new`, `new/empty`)
and four donor entry metadata units on the default Linux backend, with no
link acquisition. Avoiding action construction is a distinct result from
reducing physical comparison acquisition on this fixture.

## What lowered, what ran

| Run | A work disposition | Additional donor work after assessment |
| --- | --- | --- |
| Observe | No selection or effects | None |
| Validate only | Three live batches, with four validated action slots; real execution-input gate passed. No effects. | One literal-link acquisition |
| Inject lowering failure | A's late link acquisition refused; no ready set or effects. Both lane finishes still match the observe-only run. | One failed literal-link attempt |
| Apply preflighted A | Real report and filesystem checks: two directories created, one regular file copied (6 logical bytes), one symlink installed | One literal-link acquisition during lowering; zero opaque donor listings/entry facts during effects |
| Apply with stock opaque recursion | Same preflight and completed effects; keep the original recursive inspection in place for both child batches | One literal-link acquisition during lowering, then two opaque listings, three metadata acquisitions and one more link acquisition during effects |

A's `new` entry in the observed root proves both the donor container and A's
absence there; it is the source of the ordinary create action. A's descendant
batches use `Purpose::Copy` with a missing observed target derived from that
parent, not from an arbitrary caller-provided absence flag. Actual selection
uses the extracted stock finalizer, unchanged entry and directory validators,
and `PhysicalExecutionDemand`. The effect gate still checks the live roots,
relative placement, generation, policy, context schema, comparator, domain
and executable facts. The positive preparation exposed the known literal
target `a`. That input was still undemanded in both neutral snapshots,
including after A enriched its preparation.

The negative probe injects an error in the late `read_link` acquisition
backend after the selection step and before a child batch can be published
ready. Preflight ended there; no effect invocation took place. `SourceSession` counts the attempted read,
including the failure. A finishes its pre-effect observation before this
choice; B subsequently finishes its target-only collision and returns
normally. In the converse test, an unsupported socket in B's collision
interior is an observation error: B can finish its empty sibling but has no
collision or ancestor finish, while A still finishes and validates. A lane
absent from a coordinate has no outcome there.

Each group holds its original source lease through the choice to lower;
child groups borrow their actual parent. The bridge rejects another
receiver binding or another acquisition of the parent, even at identical
paths. The experiment drops all groups before applying; active and idle
donor batch counts are then both zero. A scope-local, single-use handoff
supplies the prepared `new` and `new/empty` batches to the normal recursive
copy kernel. It checks placement, accepts only those coordinates, and has
no rescan fallback in reuse mode. The stock control uses the same root
preparation and deliberately withholds the already-preflighted children so
that the existing recursive kernel inspects them again. Zero opaque listing
or fact acquisitions in reuse mode does not count no-follow route checks,
namespace calls, or the regular payload read required for the copy.

Tests compare pre-effect namespace, content, link text, inode, mode, mtime
and ctime for all three roots; atime is excluded. After success donor and
B still match their snapshots. A has exactly the new subtree, including
the empty directory, matching donor modes and file mtime. These are checks
on privately owned, unchanged inputs until the effect barrier. Borrowed
lineage and path admission do not guarantee safety under unrelated
concurrent writers or turn these observations into durable capabilities.
The successful test does not prove effect-time failure atomicity.

## Implication for the interface split

The first wave demonstrated a neutral *view* over selected work. This one
supports a separate observation interface that can publish the physical
edges and let an assessor finish without a work model. Keep an optional
live, bound lowering seam for a caller that wants to reuse the cells:
lowering may need new facts and should fail independently of the
observation. The [return map](/design/observation/returns0.sol61h.md#accepted-observation-is-not-directory-return-or-application-acceptance)
distinguishes these events; the fixture demonstrates that their outcomes can
differ on the same coordinate.

For execution, the concrete choice is whether to accept preflighted
one-sided descendants at the current copy boundary. Exposing only neutral
descent and finish is already useful and leaves stock recursive preparation
valid; it does not deliver this experiment's no-relist application. A
general handoff would still need a retention/admission policy: this one
pins three donor batches during analysis and holds three prepared A
batches until dispatch. It does not settle arbitrary policy/context replay,
late incompatible comparison recipes, retained-width limits, removal or
replacement execution for B, cross-call refresh, or a generic traversal
scheduler. B's collision was only assessed. No timing claim is made.

## Verification

Run `examples/assessment-lowering/run.sh --regression` from the repository
root. On Linux with Rust 1.102.0-nightly it passed all **8 specimen** and
**195 feature-off inspector and sync tests**, and Clippy with
`-D warnings` on the opt-in specimen. Rustfmt and the Markdown/OKF
checks also passed. The regression run uses a short on-disk archive and
canonicalizes one fixture path there: the original nested archive exceeded
Linux's Unix-socket path limit before that test reached inspection. No
assertions or implementation were changed for that workaround.
