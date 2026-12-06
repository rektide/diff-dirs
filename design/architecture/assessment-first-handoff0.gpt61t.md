---
type: Handoff
title: Getting the observation-driven replacement under way
description: Reading guide and starting prompt for the diff-dirs and jj-waltz traversal and execution work.
resource: /design/architecture/assessment-first-handoff0.gpt61t.md
status: draft
generated: {by: "model:openai/gpt-6.1-terra", at: "2026-12-07"}
sources:
  - resource: "opencode://ses_db0a20219ffeEadf9rwS9BpTKk"
    title: Prepared and softened the reading guide and implementation handoff.
  - resource: /design/architecture/assessment-first-rfc0-response0.gpt62a.md
    title: Review response and operator direction to evaluate a whole replacement.
  - resource: /design/architecture/assessment-first-rfc0-review0.gem4nh.md
    title: Review of the original assessment-first RFC.
  - resource: /design/architecture/assessment-first-rfc0.gpt62a.md
    title: Original assessment-first RFC and experimental context.
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    title: Assessment of the transfer experiments and their limits.
---

# Getting the observation-driven replacement under way

This handoff is for work across **diff-dirs** and its consumer
**[jj-waltz](file:///home/rektide/src/jj-waltz/)** (JW). It is a starting
brief, not a new ruling: the response records the operator's choice to evaluate
the provider and consumer replacement together, while its technical positions
are recommendations for RFC1 and remain open to comment.

## Reading guide

1. [The response](assessment-first-rfc0-response0.gpt62a.md) is the best entry
   point: it accepts the single-engine direction, responds to D1–D4, and
   describes the integrated witnesses.
2. [The review](assessment-first-rfc0-review0.gem4nh.md) explains the concerns
   that prompted that response. Read its proposals alongside the response's
   acceptances, adaptations and rejections, not as independent decisions.
3. [The original RFC](assessment-first-rfc0.gpt62a.md) provides the worked
   example and earlier contracts. Its additive rollout and advice to retain the
   old engine are superseded where the response says so.
4. [Transfer boundaries](transfer-boundaries0.gpt62a.md) connects the experiments
   and their adoption limits. Follow its and the response's links to the
   lowering, route-lifetime, parent-memo and private-publication evidence.
5. Read the [JW consumer account](/doc/consumer/jj-waltz.md), the
   [current architecture](/doc/architecture/README.md) and
   [continuation account](/doc/continuation/README.md), then the corresponding
   code and real JW entry points. These describe the existing system, not a
   claim that the proposed replacement already ships.

## Handoff prompt

> Work on the observation-driven traversal and execution replacement across
> `~/src/diff-dirs` and `~/src/jj-waltz`. Use the reading guide above to recover
> the chain of work and inspect the current code and consumers.
>
> The operator's chosen direction is to evaluate a whole replacement of the
> traversal engines and coordinated JW callers, rather than ship an optional
> new engine alongside the predecessor as the end state. Help get that work
> under way: reconcile the response and review into an actionable RFC1 or
> equivalent design, map the implementation and evidence across both projects,
> and begin a coherent implementation slice. Internal checkpoints are welcome;
> the integrated replacement is the unit to judge.
>
> The response contains a thoughtful set of recommendations and witnesses, not
> a demand to contort the implementation to satisfy every proposed mechanism.
> Take them seriously, test them against actual callers and code, and explain
> where a different design would better serve the intent. Keep the operator's
> whole-replacement direction distinct from the technical choices still open to
> discussion. Surface consequential forks and your recommendation rather than
> silently narrowing the undertaking.
>
> **Areas to develop together:**
>
> - One traversal owner for scheduling and directory completion, with
>   read-only assessment and optional writing sharing observations. Consider
>   early pruning, per-lane fact demands and errors, consumer-owned postorder
>   results, and a lending pull interface with explicit commit and abort
>   semantics. Keep the core useful without a sync dependency.
> - Streaming writer scopes rather than a second recursive execution scheduler.
>   The central example has A missing a donor subtree while B assesses an
>   existing one: can they share donor enumeration, let B finish independently,
>   and clean up A correctly on a late failure without retaining future
>   prepared subtrees? Account for wide directories and lagging lanes too.
> - The distinction between a successful consumer finish and mandatory writer
>   cleanup; conditional creation, expansion and collapse; quiescent
>   continuation and what a requested drain may do; and how deterministic
>   committed results interact with parallel observation and effects.
> - Active ancestry, route-kind versus changing attributes, invalidation and
>   final destination checks. The response favors named-path semantics under
>   caller-owned stable ancestry. Treat replayed route savings as a reason to
>   investigate, not measured performance of the new implementation.
> - Private publication for eligible absent roots, including the proposed
>   same-parent and wrapper placements, multiple roots, honest progress,
>   no-replace publication, and cleanup. The response rejects publishing before
>   the final root mode is established. It also distinguishes a provider's
>   boundary from JW's later workspace rollback. JW requires real reflinks;
>   publication policy need not determine the generic byte-copy policy.
> - Listed tracked renewal and read-only audit as consumers of the traversal
>   contract, while preserving their different evidence and completion needs.
>   In particular, an unrequested donor lookup is not evidence of absence, and
>   comparison equality does not prohibit explicitly authorized renewal.
> - Migration of the actual CLI, assessor, mirror, coordinated JW commands and
>   checkpoint restore. The intended delivery retires the predecessor schedulers
>   and compatibility-only paths rather than leaving a selectable old engine.
>   Useful physical primitives and validators can still be retained. Address
>   explicit interface and stored-format versioning and unsupported checkpoints.
>
> **Suggested approach:** First inspect repository state, instructions, existing
> work and relevant tracking in both projects; preserve other people's changes.
> Map current recursion ownership and real entry points. Then write the
> reviewable design and a dependency-aware implementation path, including
> unresolved decisions, failure and lifetime boundaries, and how each consumer
> reaches the new engine. Begin with a useful slice exercising the mixed walk
> and observation contract, but keep the broader migration in view. Continue
> across provider and JW as far as evidence and decisions permit.
>
> The response's four witnesses are a useful framework for judging the result:
> the mixed reader/writer walk; a resource model measured through real fresh,
> clean, mixed and tracked workflows; the publication and rollback contract;
> and actual retirement of the old recursion owners. Use checked-in controls,
> observer-off timings and disposable Btrfs fixtures where appropriate. Report
> listings, route reads, retained resources, CPU and wall time, and actual
> effects separately. Do not add gains from separate experiments or infer
> implementation speedups from a replay. If a prerequisite is unavailable,
> say what remains unverified.
>
> Keep documentation honest about what is proposed, implemented and verified;
> preserve prior research. Commit coherent owned changes according to each
> repository's instructions, without pushing. Report the decisions, changes,
> checks and remaining gates in both repositories, including any places where
> the evidence suggests revisiting the proposed design.
