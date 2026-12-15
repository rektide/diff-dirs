---
type: ReviewAddendum
title: "Which refresh to try, which investment to keep"
description: "C follow-up: narrow the focused-write recommendation, choose one library investment and one verification exercise."
resource: /design/overnight-review/owner1.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a3bffeATssPMl80g2mw5"
    title: "Reconcile the other reviewers’ counterexamples with my outcomes evidence and answer the owner's two questions."
  - resource: /design/overnight-review/README.md
    revision: 6086516d
    title: "Round 1 questions after the join."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    revision: 303bd85f
    title: "Initial recommendation, fixture and consumer checks."
  - resource: /design/overnight-review/architecture0.gpt63a.md
    revision: 82501cc3
    title: "Combined requests, unanswered endpoints and peer controls."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    revision: 7352a3ae
    title: "Destructive collapse, default replacement and evidence loss."
  - resource: /design/overnight-review/architecture0.glm53m.md
    revision: c45a764c
    title: "Successful traversal controls, declared lookup trap and API case."
  - resource: /design/overnight-review/correctness0.glm53m.md
    revision: e8ae7078
    title: "Scope of the individual route guards."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 773e72d5cec4e095f2bdb8dd6f74f873afb1eddd
    title: "Consumer search policy that rejects names before metadata."
verification:
  method: "Compared round 0 results and their cited mechanisms; checked the pinned JW search policy. No new runtime trials."
  scope: "Provider ecaee572f63da58dd7e8737cbeec86903081d6fb; JW follow-up identified separately."
---

# 1. Would I still recommend the focused refresh?

**As a demonstration on disposable copies, yes. As a general way to feed a
change list to a live mirror, no.** I withdraw that broader reading of
[my recommendation](outcomes0.gpt63a.md#2-what-i-would-use-today).
The difference is whether you own **everything** under the directory you
reopen, including what should disappear if a directory becomes a file.

* **Works:** `docs/` is a real directory on the donor and both receivers.
  You want its entire contents mirrored. Declare exactly one both-sided
  route to `docs`, reopen `docs` as `PhysicalSubtree`, no exceptions within.
  In [the tested case](../../transfer/sync/tests/streaming_sync.rs#L4934-L5006)
  both receivers get the edits; B keeps `cache/local` outside `docs`.
  One donor listing, two target listings. The roots are only partially
  covered. If this is simply a whole-directory job, binding the existing
  `docs` directories themselves avoids composing a manifest.
* **Nearest trap:** the donor no longer has `docs` and the receiver has a
  *file* `docs`. The route alone refuses, as the [individual guards](correctness0.glm53m.md#what-i-verified-as-sound-the-strong-claim-audit)
  suggest. But combine that route with a second request to inspect the
  target name alone. In [B's minimal case](architecture0.gpt63a.md#1--a-union-can-invent-write-authority)
  neither request alone deletes the file;
  **together they delete it**. [Normalization](../../tree/inspect/src/observation.rs#L2974-L2984)
  takes the route's donor lookup and the other request's endpoint status.
  The guard never sees a route. Even unique requests aren't a general fix:
  [A's inverse type change](correctness0.gpt63a.md#3-focus-can-widen-into-recursive-deletion)
  replaced a directory despite a narrower instruction inside it. Whether
  replacement should override that instruction needs an explicit decision.

**Try just the useful question now:**

```sh
cargo test --offline --manifest-path examples/correspondence/Cargo.toml --test linker
```

These tests create their own layers. Ask who claims each name, then compare
only contested regular files. For your own stable trees use `census_layers`
with required layers and `TargetCensus`, then `resolve_contested_round2`
on the same bindings. Report equality **among the named claimants** and show
failures and declined coverage separately. Don't copy the first pass's
“skip if not present” filter: [a declared lookup hasn't run yet](architecture0.glm53m.md#multi-round-read-only-question).
No writer or mirror preview is needed. My [traced case](outcomes0.gpt63a.md#2-what-i-would-use-today)
opened none of 50 single-owner files for reading.

# 2. One investment and one verification exercise

**Keep per-target early admission.** It's the improvement a current user gets
without adopting a new policy language. [JW's search](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L315-L354)
already rejects administrative names and irrelevant branches; when A wants a
name and B declines it, B needn't pay for a metadata cell. [Tests and
measurements](outcomes0.gpt63a.md#3-what-the-numbers-buy) support that narrow
claim. Listing still costs work. I would not sell this as a faster `jw reseed`:
[earlier paired command results](outcomes0.gpt63a.md#4-who-benefits-yet)
changed sign with payload size, and measured a different provider and JW
together. The later adapter check proves buildability, not command latency.

The strongest alternative is **borrowed correspondence rows**. Two genuinely
different programs need the grouping, and reusable scratch removes awkward
consumer code. But [both questions worked before promotion](../execution/correspondence-013-findings0.gem4cm.md);
the cursor reduces one merge's work, not the earlier listing merge. Neither
the Linker's completeness rule nor Pick Two's winner logic comes with a row.
I'd switch my vote if an independent consumer needed this grouping repeatedly
and showed material implementation or whole-query cost avoided on realistic,
interleaved names. A large matched regression on all-admitted trees would
also overturn my early-admission choice.

**Fund one test of authorized versus actual changes first.** On fresh copies run the
two `docs` requests separately, together in both orders, and an explicitly
both-sided endpoint as a positive deletion control. Record the *original*
allowed changes independently of the normalized plan. Assert final names, bytes,
and removal receipts: no combined deletion without explicit authority;
reject ambiguity before mutation. Include the inverse type change with a
protected child and an unrestricted control. A preview and execution agreeing
is insufficient: both can inherit the same widened request. I'd reopen the
write recommendation for these compositions once this passes under a stated
ownership rule; [coverage across resume](outcomes0.gpt63a.md#1-two-reasons-to-withhold-a-success-certificate)
would still need separate proof.
