---
type: ArchitectureReview
title: "What a request permits and what a pause can prove"
description: "Round 1 B: focused mirror authority under composition, and the smallest honest completion contract with and without a checkpoint change."
resource: /design/overnight-review/contracts1.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a48ffdBKujFPO7OW4uMm"
    title: "Round 0 public-API probes and round 1 contract analysis after the five-review join."
  - resource: /design/overnight-review/README.md
    title: "Round 1 shared follow-up and B Astra questions."
  - resource: /design/overnight-review/architecture0.gpt63a.md
    title: "Target-only endpoint, missing route and identical-input checkpoint probes."
  - resource: /design/overnight-review/architecture0.glm53m.md
    title: "Successful route guards and physical reopening controls."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    title: "Narrowed collapse, opposite-side duplicate, pause and publication counterexamples."
  - resource: /design/overnight-review/correctness0.glm53m.md
    title: "A5: effect policy supplied again on resume."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    title: "Additional pause boundary after entering a later sibling."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Binding scope and routing distinctions."
  - resource: /tree/compare/src/walker.rs
    revision: eb54db01a842aa5ae7477a842782b61c195ddce1
    title: "Coverage reduction, frame snapshots and deferred failure."
  - resource: /transfer/sync/src/stream/checkpoint.rs
    revision: eb54db01a842aa5ae7477a842782b61c195ddce1
    title: "V6 frame and lane state and caller-supplied policies."
verification:
  method: "Compared round 0 reproductions with the cited implementation and acceptance text; no new runtime claims."
  scope: "ecaee572f63da58dd7e8737cbeec86903081d6fb, code eb54db01; proposed rules and regressions are unimplemented."
---

# What a request permits and what a pause can prove

## 1. Where should a focused mirror stop?

**Looking up more names can make a decision better informed. It must not
give the writer more permission.** To replace a directory by a file, the
writer needs permission for every name it will destroy, not just permission
to inspect them.

[GLM B's controls](architecture0.glm53m.md#writing-consumer) stand:
an intact route refuses a blocking leaf; a reopened subtree inherits physical
enumeration; a shallow listing stops. My [two-receiver control](../../transfer/sync/tests/streaming_sync.rs#L4925-L5005)
also passed. The failures occur **before** the guard sees the slot or
**after** normal descent has been bypassed.

[RFC2 explicitly requires](../architecture/rfc2-acceptance0.gem4ch.md#1-five-binding-refinements-to-rfc2)
that routing alone not replace blockers or delete unlisted siblings, and
that explicit descendants narrow inherited enumeration. It doesn't define
duplicate precedence, recursive ownership on a type change, or an obligation
to navigate a donor-missing prefix. I qualify my earlier recommendation:
the following are proposed defaults for those gaps.

- **Same name:** accept identical requests; reject conflicting declarations
  before selection. A caller wanting both roles can submit one explicit
  both-sided endpoint plus its child map. Today's [merge](../../tree/inspect/src/observation.rs#L2974-L2984)
  lets a route supply the missing side of a one-sided endpoint. My
  [target-only example](architecture0.gpt63a.md#1--a-union-can-invent-write-authority)
  lost a file; [Astra A's source-only example](correctness0.gpt63a.md#3-focus-can-widen-into-recursive-deletion)
  lost a subtree. Test both orders and both masks; neither should mutate.
- **Collapse:** keep the full physical preflight. Filtering that census would
  hide the very names that could veto removal. Require unrestricted subtree
  authority or refuse before the first chmod/unlink. A small conservative
  implementation permits ordinary physical mirrors and inherited or explicit
  `PhysicalSubtree` with no narrower override below the replacement, subject
  to all existing checks. Refuse even harmless narrowings until the
  [nested walk](../../transfer/sync/src/stream/scope.rs#L2973-L3014) can
  check each destruction against the original focus. First regression:
  `S/a` file, `T/a/hidden`, root physical subtree; narrowing `a` to route-only
  `hidden` must preserve both target names. Remove the narrowing and collapse
  should succeed.
- **Target-only route:** keeping `T/lost/` is right. If `lost/old` was
  requested but [never reached](../../transfer/sync/src/stream/policy.rs#L1717-L1728),
  report it unanswered or refuse the required operation. I'd start with
  refusal. Later, proven donor absence could authorize exact child removal;
  an unrequested donor cannot. Test that `lost/local` and the container
  survive. Paired routes and lazy creation on a missing target still work.

## 2. What must survive a pause?

**A pause may cost detail; it must never improve the answer.** Keep three
independent facts per lane, folding child results into the open parent:

1. **Assessment:** did anything narrow coverage, go unassessed or differ?
   Readers and writers need the same rule. Claim clean only under an
   established predicate. Full path lists aren't needed for this decision.
2. **Obligations:** was required work abandoned or left unanswered? An
   intentional exclusion can satisfy a scoped request; a caller-pruned
   required child cannot. One combined prune count cannot distinguish them.
3. **Disposition:** still active, failed, or successfully finalized, apart
   from visible credit. [Astra A §5](correctness0.gpt63a.md#5-a-snapshot-can-report-success-after-a-known-publication-error)
   changes my priority: settle pending finish errors before returning a step.
   Snapshot twice after injected wrapper cleanup failure: both must show
   failure **and** publication, matching drain. Hard pause already refuses
   this pinned boundary.

**Yes, V6 can stay unchanged for a conservative answer.** On resume, withhold
the optional comparison summary. For a visited open ancestor where the
supplied manifest could have narrowed a finished descendant, report at most
partial coverage, preserving the actual prune count (possibly zero). Don't
invent a prune or use reporting uncertainty to authorize effects. Withhold
satisfaction where prior abandonment can't be ruled out. This may deny credit
to valid runs. Exact parity needs the [discarded accumulated reasons](../../tree/compare/src/walker.rs#L1143-L1161)
or equivalent caller-held evidence; I retract the implication that **honesty**
alone requires a format change.

First continuation test: pause immediately after the only narrowed child
finishes, then [again with a later sibling active](outcomes0.gpt63a.md#same-files-three-different-answers-about-coverage).
Neither lane may become clean or complete; retain a full physical control.
This loss occurs with **identical** inputs. [GLM A5](correctness0.glm53m.md#a5--partsv6-persists-xattr_policy-but-not-sharing_policy-asymmetry-demonstrated-by-reading)
instead changes the supplied effect policy. V6 saves lane xattr settings
and pending payloads, not arbitrary selector choices. Bind a caller-owned
policy/input identifier and reject mismatches before resuming. That catches
the second problem; it cannot reconstruct the first.
