---
type: ReviewResponse
title: One observation-driven engine — response to the assessment-first RFC review
description: Positions on D1–D4 and the operator's decision to evaluate a complete replacement of the traversal engines and their JW callers as one cutover.
resource: /design/architecture/assessment-first-rfc0-response0.gpt62a.md
status: draft
generated: {by: "model:openai/gpt-6.2-astra", at: "2026-12-06"}
sources:
  - resource: "opencode://ses_dbcc9638affefZGBdTPog9KFRu"
    title: Author's review response, local wrapper rename probe, and operator's direction to retire the existing engines in one change of architecture.
  - resource: /design/architecture/assessment-first-rfc0-review0.gem4nh.md
    title: Gemini review of policy, streaming execution, route lifetimes, staging placement and parallelism.
    sha256: 5b615f059ee6ef7b963ddc355458f35c1c4b185693e9c89e9d2beadecbd6b3df
  - resource: /design/architecture/assessment-first-rfc0.gpt62a.md
    revision: 9de3972b
    title: RFC under review, including its earlier additive rollout.
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    revision: 6e775ddb
    title: Two rounds of experiments and adoption limits for the provider and real JW commands.
  - resource: /design/execution/assessment-lowering1.sol62h.md
    revision: 3da80888
    title: Shared neutral observations, prepared-child handoff, and its retention cost.
  - resource: /design/observation/route-lifetime0.sol62xh.md
    revision: 8b6afced
    title: Live lookup counts and modeled retirement policies.
  - resource: /design/performance/parent-memo1.sol62h.md
    revision: 43ea8a39
    title: Scope reuse, CPU controls, and changed behavior under parent substitution.
  - resource: /design/performance/private-subtree-jw1.sol62h.md
    revision: a0f6bb42
    title: Tested private-parent publication, eligibility matrix and outer rollback.
---

# One observation-driven engine

**I accept the [review's](assessment-first-rfc0-review0.gem4nh.md) central argument: let the same walk that discovers a directory drive its readers and its writers. I withdraw my recommendation to defer retiring the old engines.** The operator has chosen a whole-replacement strategy. [RFC0's additive rollout](assessment-first-rfc0.gpt62a.md#build-order) and my earlier “first slice” advice are superseded on that point. The technical choices below are my recommendations for RFC1, open to comment.

The best test of the idea is a donor directory that is missing at A and present at B. The walk enumerates the donor once. A builds its copy as children arrive; B assesses its existing tree from the same observations. At return, A finalizes the directory and B folds a count. Neither caller delegates the subtree to a second walker, and the library never constructs a mirror action on B's behalf.

## What retires in the cutover

There should be one owner of **which coordinate is visited next, which receivers participate, and when each directory returns**. That does not make the walker responsible for `chmod`, JJ rollback, or computing the consumer's result.

| Existing machinery | Disposition in the replacement |
| --- | --- |
| Paired `Walk` / `PlanWalk` / `PolicyWalk` and the coordinated traversal implementation | Replace their independent scheduling paths with one pull engine over receiver-specific edges. A small `walk()` that yields drift records is worth offering on its merits; it is a projection of that engine. |
| `SyncCursor` as an execution driver; `opaque.rs` and `opaque/cohort.rs` as recursive schedulers | Retire their ownership of descent. Writers attach a destination scope to the chosen edge. Keep useful physical primitives and validators; replace their callers. |
| `LegacyFull`, the monolithic visitor schedule, and old checkpoint layouts | Retire the compatibility path, migrate maintained consumers and examples, and version the new interface and stored format explicitly. Reject unsupported checkpoints instead of manufacturing observations or authority. |
| Listed tracked renewal and read-only audit | Make these clients of the same traversal contract, with different inputs and finish obligations. A manifest supplies declared names and ownership evidence; a physical inventory supplies directory entries. An unrequested donor lookup must never turn into evidence of absence. |

The old binaries, revisions and fixtures are **external controls**. They do not ship as a selectable engine in the candidate. If the candidate is worse overall, revert the provider and its coordinated JW changes together. This is a source/release decision; it does not undo filesystem effects from a command already run.

## D1 · Accept observation policy and a lending pull API

Move the split earlier than RFC0's sketch. Let a read-only consumer prune by name **before child stat**; after kind resolution, let it choose omission, comparison recipe and additional facts. Give a writer a separate, fallible preparation step using the same live cells. The core must remain usable without a sync dependency. A failed link read for A does not invalidate B's successful kind observation; a successful read for A does not silently expose link text to B.

This is more than distributing today's methods between two traits. [JW's actual policy](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs) derives inherited search context, requests device attributes, and selects a conditional target directory *in the same shape callback*. The decision to **enter** that directory belongs to traversal; the decision to **create it if a descendant needs it** belongs to A's writer. Keep explicit renewal of an owned, comparison-equal leaf: equality is an observation, not an instruction to keep it. That distinction already exists; no new authority follows from the interface split.

Prefer `next_step(&mut self) → Group | Finish`, with a borrowing group visit and a consuming commit. A convenience driver can serve callers who want one state object. Bind roots explicitly and let each lane refuse or prune its root before listing. Dropping an uncommitted visit leaves it pending; the caller can retrieve it again or explicitly abort. Drop must not silently advance, apply work or report a successful finish. Apply writes only on committed, authorized work, never in speculative policy callbacks.

## D2 · Accept streaming execution; separate finish from cleanup

The [lowering experiment](../execution/assessment-lowering1.sol62h.md) avoided two repeat donor listings by retaining three prepared batches. That proved that facts could be reused, not that a retained subtree was a good execution interface. Open A's writer scope on entry, prepare and apply the **current** group's authorized work, release the group, and settle the scope on return. B's assessor runs alongside it. No queue of future prepared subtrees is needed for this case. A wide current listing, pending child names, and active receiver scopes still cost memory.

**A successful consumer finish and mandatory writer cleanup are different events.** Suppose A has opened a directory and its next batch needs a literal link target that cannot be read. B can finish if its observations succeeded. A must join its started work, release its stage, and restore permissions even though it cannot report successful completion. An earlier visible `mkdir` counts; unpublished private work does not. Keep cleanup errors alongside the primary error. A scope destructor alone cannot deliver that report.

Three consequences for the new engine:

- **Conditional creation, expansion and collapse:** materialize conditional ancestors only on the first required effect. Build a leaf-to-directory replacement privately. For directory-to-leaf collapse, preflight the intact subtree before deleting any child: discovering a preserved descendant at finish is too late. A read-only preflight pass over the same traversal machinery is legitimate; keeping an opaque execution engine for it is not.
- **Continuation:** offer checkpoints only at quiescent boundaries. A hard pause in a live publication region returns “busy”; an explicit drain may perform more writes before returning. Never serialize live facts, leases or a private stage as executable authority. In-process JW should not pay to construct a checkpoint merely to advance.
- **Parallelism:** distinguish concurrent fact acquisition within a group, bounded read-only prefetch across groups, and concurrent effects at disjoint receiver coordinates. Seal target-side prefetch wherever a committed consumer might mutate a pending path. Join started children before parent finish or cleanup; keep deterministic committed results and JW's deliberate fail-fast order. Neither a fixed width threshold nor faster parallel writes is an architectural guarantee.

## D3 · Adopt active ancestry; reject a promised speedup

Build the new traversal around the current directory and its active ancestors. Admit a child when its lane enters it. Separate **this is a real directory on the bound route** from **these are its current attributes**. After a successful leaf rename, the kernel can retain the parent-kind fact and mark its timestamps stale. It still checks the final destination grant. Do not promote every observed child to a route entry, retain closed receivers for their peers, or cache an entire `Metadata` just to answer a kind question.

Specify the lifetime and invalidation rules, not an `Arc` plus an `AtomicBool` per component. A child cannot keep valid ancestry through an invalidated parent. A resumed call reacquires physical authority. A random-access request can validate its path afresh without reviving the old walker. Use named-path semantics under caller-owned stable ancestry; an open-object design would have to bind staging, publication **and cleanup** to the same object. The [memo trials](../performance/parent-memo1.sol62h.md) show both why reuse pays and why a fresh leaf check cannot substitute for checking a changed ancestor.

Read the [trace numbers](../observation/route-lifetime0.sol62xh.md#live-reads-and-replayed-retention) literally. Of 24,026 clean-reseed route reads repeated across groups, 9,006 were on live logical ancestors, 13,518 on shared prefixes, and 1,502 on newly current coordinates. The clean peak of 3,015 entries falling to 17 was a **replay**. Those numbers justify the redesign; they are not measurements of its implementation. Charge active state and compare fresh and clean runs separately, including CPU as well as wall time.

## D4 · Adopt two staging placements; reject publish-then-restrict

Make publication a choice per **absent selected root**, independent of the byte-copy policy. JW continues to require real reflinks. The provider may support ordinary copying for other consumers. I would build both placements into the candidate:

| Immediate parent and finalized payload root | Candidate behavior |
| --- | --- |
| Stable, owner-private `0700` parent | Build at a private sibling name, finalize modes, then rename within the same parent with atomic no-replace. This handles a read-only root. |
| Owner-controlled, non-group/other-writable parent such as `0755`; owner-writable payload root | Use an exclusively created `0700` wrapper. Build and finalize the subtree inside, then move its root out with atomic no-replace. Read-only **children** need not move between parents. |
| Wrapper placement with a read-only payload **root**; shared `0775` parent; or unavailable required publication primitive | Refuse a private-required request. A prefer-private caller may select ordinary visible construction on known ineligibility **before** starting that root. No retry as a visible copy after failed publication. |

In the review discussion I checked the primitive as an unprivileged user on local Btrfs: under a `0755` parent, moving the wrapper's finalized `0755` root with a `0550` child succeeded; moving a finalized `0550` root failed with `EACCES`; an occupied empty destination gave `EEXIST` and retained its inode. This was a rename probe. The [real JW measurements](../performance/private-subtree-jw1.sol62h.md) were for private parents; neither their speedup nor an estimate of how many users qualify transfers automatically to the wrapper case.

**Reject `PublishThenRestrictRoot`.** Making the final name visible with the wrong mode and then failing its chmod is not “published complete.” Reserve stage names and create them exclusively; name reservation is not atomic exclusion. Credit each of several roots on its own successful publication. On failure join workers and remove only owned temporary state. No-replace must be a verified platform/filesystem primitive, never check-then-overwrite. Abrupt termination may leave an orphan; a recognizable prefix alone is not permission to delete it. The provider may preserve a collider and JW may subsequently remove its owned workspace, including that collider. Report the actual boundary.

## One integrated verdict

Build the candidate as a whole across diff-dirs and JW. The unit of acceptance is the replacement, not a sequence of optional releases. Judge it with these four witnesses:

1. **One mixed walk:** early-pruned entries incur no child stat; A-missing and B-paired share the donor listing; B owns its postorder result; A's late failure cleans up and does not manufacture a finish. Show zero queued future prepared groups on that witness, and account for memory on wide inputs and a lagging receiver.
2. **One resource model:** run fresh add, clean and mixed one-/two-receiver reseed, and tracked manifest renewal through real command entry points. Report route reads, listings, peak retained bytes and handles, wall/user/system time, and actual operations separately. Use the [checked-in controls](/perf/experiments/routes/README.md) and observer-off timings. Do not add gains from separate experiments.
3. **One publication contract:** exercise both placements, multiple selected roots, strict CoW, late collisions, a full read-only subtree, an injected failure after an earlier root is visible, parallel cleanup, and failure in JW link setup after successful publication. Verify final name, modes, progress, and state after outer rollback separately.
4. **Actual retirement:** follow the read-only CLI, consumer-defined assessor, mirror, coordinated JW commands and checkpoint restore to their recursion owner. Each must reach the new engine. No legacy scheduler, compatibility-only full-fact path, selectable old engine, or “temporary” fallback may remain in the delivery. Preserve the old revision for comparative runs and a whole-change revert.

My position for RFC1: **accept** the review's single engine and streaming scopes; **adapt** route admission and protected publication around the facts an operation can actually establish; **reject** both publishing incomplete permissions and keeping a predecessor alive as insurance. The substantial remaining risk is whether the *integrated* design earns its complexity on real consumers. The operator's chosen way to answer that is to build it and judge the whole result.
