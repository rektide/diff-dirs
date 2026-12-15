---
type: ArchitectureReview
title: "One way to walk, several ways to lose the question"
description: "Independent round 0 B review: where the unified traversal earns its keep, and how focused requests, reports, resumption and auxiliary repairs change what a caller can conclude."
resource: /design/overnight-review/architecture0.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a48ffdBKujFPO7OW4uMm"
    title: "Independent B review, public-API consumer probes, focused nextest and dependency check."
  - resource: /design/overnight-review/README.md
    title: "Round 0 shared brief and architectural fit questions."
  - resource: /README.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Governing comparison, coverage and embedding promises."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Build claims under review."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Five binding refinements and gates."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: "Single traversal, live frames and publication responsibilities."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    title: "Earlier failure cases and requested changes."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    title: "Two readings of a group, residual questions and authority."
  - resource: /design/architecture/post-013-fronts-response0.gpt63a.md
    title: "Scope, missing members and disposition counterexamples."
  - resource: /design/execution/correspondence-013-findings0.gem4cm.md
    title: "Pre-promotion specimen costs and caller friction."
  - resource: /design/performance/cutover-log0.gem4nh.md
    title: "Entries 9–12, rejected width, peer probes and allocation controls."
  - resource: /tree/inspect/src/observation.rs
    revision: eb54db01a842aa5ae7477a842782b61c195ddce1
    title: "Request normalization, group rows, lane masks and comparisons."
  - resource: /tree/compare/src/walker.rs
    revision: eb54db01a842aa5ae7477a842782b61c195ddce1
    title: "Binding, commits, postorder returns and snapshots."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: eb54db01a842aa5ae7477a842782b61c195ddce1
    title: "Live execution, coverage and public reports."
  - resource: /transfer/sync/src/stream/policy.rs
    title: "Slot guards, selection receipts and auxiliary decisions."
  - resource: /transfer/sync/src/stream/scope.rs
    title: "Physical work and publication boundaries."
  - resource: /transfer/sync/src/stream/checkpoint.rs
    title: "Quiescent continuation projection."
  - resource: /examples/correspondence/src/linker.rs
    title: "Exposure, uniqueness and contested pairs."
  - resource: /examples/correspondence/src/pick_two.rs
    title: "Survey, residual selection and witness consumption."
verification:
  method: "Public Rust API probes on private local trees, six targeted nextest cases, cargo tree and source/history inspection. Reproduction inputs and results below."
  scope: "ecaee572 (code eb54db01) against f0c6a150; sequential Linux probes, not a full matrix or fresh performance run."
---

# One way to walk, several ways to lose the question

**Keep the walker and the cross-tree reader. Hold off on treating a combined
work list as permission to write, or a finished walk as proof of coverage.**
I put a file `a` only on the receiver. Asking to pass through `a` refused to
replace it. Asking to inspect just the receiver's `a` left it alone. Putting
those two requests in the same list **deleted the file**.

The [overnight assessment](../architecture/overnight-session-assessment0.gem4cm.md)
is right about the big simplification: callers can look across trees *before*
choosing what to do. It overstates how well the pieces compose. The three
questions I'd keep separate in the code are **what did we ask, what did we
learn, and what actually changed?** The same traversal can serve all three.

## What a caller now has to understand

1. **Choose a domain.** Bind a donor and receivers, or just peers. Each lane
   is one participant's view and outcome. One `DirectoryInput` chooses names
   for the walk. `names` may decline before stat; `shape` chooses evidence
   after kinds are known. An exact lookup request is not a claim of presence.
2. **Borrow one directory.** Read down a lane or across a name in
   [the same group](../../tree/inspect/src/observation.rs#L1119-L1145).
   Carry away a decision, a small total or another question. Commit *which
   children to visit*; the walker drops the observations, merges the chosen
   children by name and later returns each lane's result to its parent
   ([commit](../../tree/compare/src/walker.rs#L2067-L2137),
   [finish](../../tree/compare/src/walker.rs#L1725-L1785)). A failed lane
   unwinds through `Cleanup`. No joint success is implied.
3. **For writes, bind again with authority.** `SyncStream` checks root roles
   and overlap. For each writer, `EffectPolicy::select` chooses by live slot;
   the builder checks and seals the lane. Leaves run now, directory intents
   open on entry. Crucially, [writes precede the group commit](../../transfer/sync/src/stream/mod.rs#L846-L895)
   [that queues descents](../../transfer/sync/src/stream/mod.rs#L1036-L1092).
   Neither that commit nor a successful child finish is a publication barrier.
   The physical scope owns publication and cleanup.

This is one DFS implementation, **not one pass or one executor**. A simple
[`walk`](../../tree/compare/src/walk.rs#L331-L438) consumer still sees ordered
differences. A checked mirror can invoke two further walkers for a directory
→ file transition. [Listed reconciliation](../../transfer/sync/src/listed/walker.rs#L627-L758)
has its own lowering and effects for exact ownership. That's a good boundary:
the [shared no-replace primitive and explicit stable-tree fallback](../../transfer/sync/src/listed/walker.rs#L240-L300)
are more useful than teaching every mirror about owned manifests.

## 1 · A union can invent write authority

**Demonstrated, high confidence; new `Focused` input, ordinary mirror selector.**
Use two real roots, donor empty, receiver `a` a regular file. Set the root
manifest to `DeclaredDirectory::Focused` with these entries:

| Entries, in `(name, request source, request target)` order | Lane and disk |
|---|---|
| `route_only("a", true, true)` | Refused: blocking leaf; `a` survives |
| `endpoint("a", false, true)` | Completed, not assessed; `a` survives |
| Both | Completed, `files_removed=1`; `a` gone |

[Normalization](../../tree/inspect/src/observation.rs#L2974-L2984) ORs
the two side requests independently and promotes any endpoint. The resulting
both-sided endpoint acquires real donor absence. [Mirror](../../transfer/sync/src/stream/policy.rs#L1783-L1801)
then quite reasonably selects removal. The builder's route guard never sees
the route. A caller might *want* a parent to be both endpoint and route,
but the endpoint here requested no donor. The [accepted distinction](../architecture/rfc2-acceptance0.gem4ch.md#1-five-binding-refinements-to-rfc2)
has to survive **combination**, not just validation of individual slots.
The supplied specimen helper deduplicates both-sided paths; this needs a
hand-built or combined manifest, not a plain `mirror()`.

**Smallest fix:** reject conflicting duplicates during normalization, in both
orders, before selection. Also decide the [inherited `Exact` last-wins case](../../tree/inspect/src/observation.rs#L2922-L2925).
Cost: callers combining lists must resolve conflicts deliberately. If real
callers need wider acquisition, keep endpoint authority alongside it.

The converse matters for incremental writers. With only `T/lost/old` on disk,
route through `lost`, request `old` on both sides. I got **one group, zero
removals, `satisfied=true`**. [Mirror keeps the target-only prefix](../../transfer/sync/src/stream/policy.rs#L1717-L1728);
[the builder disallows navigating it via `keep_dir`](../../transfer/sync/src/stream/policy.rs#L1233-L1253).
Preserving the container is reasonable. Either let a proven missing donor
prefix route to that exact deletion while preserving siblings, or surface
the unanswered endpoint. Don't make callers infer it from the group count.

## 2 · The answer gets stronger when the evidence gets smaller

**Demonstrated, high confidence; new Wave 3/4 interaction with V6.** Put
the same `docs/x` in both trees and `docs/private` only in the receiver.
Use `ObserveAll::including_one_sided().with_recipe(exact_bytes())`, opt into
`collect_observed_summary`, set root `PhysicalSubtree` and `docs` to a
`Focused` both-sided endpoint `x`. Pause after root group, child group,
child finish. Continue directly or `resume` those parts with **identical**
policies and walker config.

| Finish path | Root `last_coverage` | `observed` |
|---|---|---|
| Direct, read-only lane | `Partial { pruned_children: 0 }` | **`is_clean() == true`** |
| Direct, writer | Same partial | `scoped=true`, not clean |
| Resumed, either | **`Complete`**, zero new groups | `None` |

The extra file survives throughout. Three independent projections disagree:

- [Read-only finish](../../transfer/sync/src/stream/mod.rs#L1095-L1140)
  skips the writer's scope and changed-directory fold. Even a full read
  found the extra file but returned empty `changed_dirs` and
  `topmost_divergent`. Both lanes [advertised StatKey](../../transfer/sync/src/stream/mod.rs#L573-L581)
  for exact bytes. [Summary](../../tree/compare/src/model.rs#L59-L86)
  trusts its inputs.
- The walker correctly propagates a finished child's `focused_scope` bit,
  then [omits it from snapshots](../../tree/compare/src/walker.rs#L1143-L1161).
  [Restore](../../tree/compare/src/walker.rs#L1300-L1313) infers focus only
  from the *remaining* frame's own path. The child is gone. [V6 also drops
  the optional summary](../../transfer/sync/src/stream/checkpoint.rs#L719-L727).
  This requires neither a tampered checkpoint nor a policy change.
- Explicitly pruning the pending `docs` on a full writer gave partial
  coverage **and** `satisfied=true`. [The flag follows termination alone](../../transfer/sync/src/stream/mod.rs#L1267-L1294).
  A chosen subset can be satisfied; abandoning required work is different.

**Change:** keep one small per-lane return value for both readers and writers:
focus seen below, policy exclusions, caller-abandoned obligations, and direct/
subtree change bits. Fold on entry/return independently of writer state.
Persist accumulated coverage reasons, not just a count; treat older incomplete
evidence conservatively. Bind a known recipe or mark mixed/unknown. Saving
path-rich summaries should remain opt-in. Cost: a checkpoint contract change
and a few bits; test direct vs pause at **every** legal boundary. Don't add
a public `ReturnFold` to reconcile conflicting built-in answers.

## 3 · The second question works; the caller still owns its meaning

**Keep `bind_peers` and borrowed rows.** With three required layers I exposed
`docs/x` containing `same` in S and T, declined U's different `docs/x`,
and exposed only T's `docs/private`. [Linker](../../examples/correspondence/src/linker.rs#L290-L327)
conservatively weakened the single-owner claim. [Round two](../../examples/correspondence/src/linker.rs#L501-L575)
returned byte-identical **S and T**, one comparison, zero directory listings.
Correct for the claimants, no proof about U. Keep that domain attached when
consuming a verdict. The two examples still build a fresh walk per reference
pair or drive; no shared evidence across rounds is implied.

**Change the side model before widening peer use.** One peer, one file `x`,
same `ObserveAll`: default `TargetCensus` gave `NotRequested / NotAssessed`;
`bind_peers_with_config` with `Physical` or a both-requested focused `x` gave
**`Observed(Absent) / Different`** with no donor. The [parity test](../../tree/compare/src/walker_tests.rs#L1617-L1675)
checks names, members and counters, not their evidence. Conversely, requesting
only the donor of the identical `docs/x` pair yielded one **added file** in
the read-only summary. [Evaluation](../../tree/inspect/src/observation.rs#L3300-L3345)
inherits 0.13's assumption that a disabled traversal side usually means known
absence; [comparison](../../tree/inspect/src/observation.rs#L3500-L3568)
special-cases only unrequested **source**. Peer binding newly exposes that
mismatch. Carry *no counterpart requested* separately from *known empty by
ancestry* through early hints, kind and comparison. Never infer a delta from
an unrequested opposite side. Test all input modes against both states.

**Keep the joint fold in the specimens.** I found two high-confidence limits
in Pick Two's application logic, not in the walker:

- Only A has `p/sure` (100 B) and `p/maybe` (3 B); withhold the latter,
  choose two, free mixing, lexical ties. AB and AC **always** tie; BC loses.
  Yet [independent bounds](../../examples/correspondence/src/pick_two.rs#L353-L398)
  gave `settled=false` and sent A's file back for an exact read (one pair,
  six logical bytes). It affects construction, never the winner. Test both
  completions of each shared unknown against an exhaustive small oracle;
  call these candidates until correlations are handled.
- Add a 14-byte root file only on the master. `OneBasePerProject` quoted
  exactly 14 B, settled, then `supplement` rejected its own fresh spool:
  `missing project base for ""`. [Pricing includes root files](../../examples/correspondence/src/pick_two.rs#L799-L815);
  [assignment](../../examples/correspondence/src/pick_two.rs#L375-L382)
  and [construction](../../examples/correspondence/src/pick_two.rs#L628-L638)
  disagree. Give the root the same project representation throughout.

## 4 · Keep the receipts; close the gap between two physical steps

**Demonstrated.** All three mandatory publication sequences passed, as did
[facade parity](../../transfer/sync/tests/facade_and_semantics.rs#L412-L458):
seven observed actions can mean twelve recursive plans. [Borrowing sealed actions](../../transfer/sync/src/stream/policy.rs#L438-L494)
avoids a second vector. [Crediting the private rename before wrapper cleanup](../../transfer/sync/src/stream/scope.rs#L2124-L2142)
is exactly right.

Apply the same rule to the **first irreversible step**. Inject
`StreamFaults::inject_clone_error("x", …)` on a changed file. Both default
`DirectReplace` and `AtomicStagedReplace` gave failed clone, one planned,
zero visible, identical empty progress. Direct left **no file**, staged kept
`old`. This is inherited. [Progress counts completed installations](../../transfer/sync/src/model.rs#L15-L18)
so zero is defensible; it cannot answer “did my old name survive?”
Record retirement separately [at unlink](../../transfer/sync/src/stream/scope.rs#L1923-L1951),
including expansion's unlink-before-rename. Test failure between those steps.

**High-confidence source inference:** hardening forwarded checked refusal
through [rebased collapse preflight](../../transfer/sync/src/stream/scope.rs#L2904-L2938);
the checked regression passed. But [collapse removal](../../transfer/sync/src/stream/scope.rs#L3059-L3167)
still owns a separate chmod/removal loop. An error after an earlier unlink
loses local progress on `?` and leaves no original-mode lease to restore.
Reuse the ordinary removal lease and return partial credit even on error;
inject failure on the second removal under `0550`. Keep the intact census
before dismantling. Sharing DFS alone cannot enforce those obligations.

## 5 · Auxiliary evidence earned more than the repair policies

- **Xattrs — keep observation, change policy ownership.** Linux `user.marker`
  differed on the root and equal file `x`. Focus only `x`. `Require(UserOnly)`
  on `MirrorEffectPolicy` alone conformed one entry; on `ScopeOptions` alone
  it conformed **two**, including the root. Both changed an unlisted hardlink
  to `x`; both reported zero `visible_completed`. [Root work uses lane options
  before admission](../../transfer/sync/src/stream/mod.rs#L387-L438);
  [entry selection can override them](../../transfer/sync/src/stream/policy.rs#L1672-L1682);
  [preview starts disabled](../../transfer/sync/src/stream/policy.rs#L612-L635).
  The [test sets both](../../transfer/sync/tests/streaming_sync.rs#L6934-L6944).
  Resolve one policy for preview and execution, require explicit root scope,
  and refuse or privatize multiply linked leaves before in-place mutation.
  Distinguish namespace counts from metadata work. No-follow doesn't isolate
  hardlinks; caller-owned confinement still matters.
- **Sharing — keep the pair probe, defer an “ensure” guarantee.** On a 4 B
  equal pair, `EnsureShared` with unknown→renew and default `ScopeOptions`
  returned satisfied **twice**, each time one ordinary copy, zero reflinks.
  [Selection asks for renewal](../../transfer/sync/src/stream/policy.rs#L1821-L1855);
  [installation obeys copy policy](../../transfer/sync/src/stream/scope.rs#L2663-L2703).
  No post-probe establishes sharing. Name this a renewal trigger or require
  a compatible transfer and report verified/unknown separately. Keep
  [inode and extent verdicts separate](../../tree/inspect/src/sharing.rs#L26-L70);
  non-Unix fallback currently asserts private without evidence (lines 98–102,
  source only).

## Cost and the smallest next simplification

Early admission earns its place: [per-target cell tests](../../tree/inspect/src/observation_tests.rs#L686-L842)
and [fixed-work controls](../performance/cutover-log0.gem4nh.md#delta-analysis-vs-entry-8)
support avoiding rejected cells, not flat total cost (1,049 → 17,189 requests
at 64 → 4,096 rejects). [766/380 sparse probes](../performance/cutover-log0.gem4nh.md#delta-analysis-vs-entry-10-and-wave-2-baseline)
price a **second**, integer merge. [Acquisition still scans active name heads](../../tree/inspect/src/observation.rs#L3626-L3659);
[cursor setup searches participants](../../tree/inspect/src/observation.rs#L1262-L1274).
Measure end-to-end interleaved trees before optimizing the heap further.
And disabled xattrs still charge Unix readers [a mandatory `libc` dependency](../../tree/observe/Cargo.toml#L8-L16)
(`cargo tree` confirmed; previously optional) and [1.06% more requested
bytes on clean-wide `stream_a`](../performance/cutover-log0.gem4nh.md#delta-analysis-vs-entry-11).
The [std-only promise](../../README.md#embedding) needs a feature gate or revision.

The strongest case for leaving things as built is that specialist callers
already know their manifest, comparison and copy policy. Extra state in every
pending child would penalize simple users. I agree on keeping rich state out.
But the **same inputs** changed meaning across a pause, and separately harmless
requests combined destructively. Start with duplicate rejection and one
coverage projection, not another scheduler. For a small net deletion, remove
the inherited [second mirror selector](../../transfer/sync/src/facade.rs#L255-L405):
current scoped facade use is clear; checked mirror delegates with `NoScope`.
Let `names` own exclusions once and keep the explicit collapse veto. Test
scoped clear and checked mirror side by side. Prefer one fallible group commit
over [two timings for the same error](../../tree/compare/src/walker.rs#L587-L635)
at the next interface break; the cost is updating caller loops.

**Evidence limits.** Linux, stable disposable trees, public API consumer
(`.test-agent/overnight-review-architecture0.gpt63a/`), `file-comparison`,
in-memory V6 round trip. Six default-feature nextest controls passed: the
two-receiver focus case, three Wave 4 receipts, facade parity and checked
collapse. Reviewed the [recovered EOF and change tests](../../tree/inspect/src/recipe_observation_tests.rs#L770-L931)
and published measurements; no new timing, full matrix, live JW, cross-platform
or crash tests. The [root tutorial](../../README.md#coordinated-multiple-destinations) still teaches
retired `Coordinated`/`SyncCursor`, and [the sync example](../../transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy)
passes a separate `WalkerConfig` to a five-argument `bind`. Compile the
maintained examples against the reviewed revision before using them as onboarding.
