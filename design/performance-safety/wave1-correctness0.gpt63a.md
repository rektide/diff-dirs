---
type: ImplementationBrief
title: "Wave 1 — Keep writes inside the request and reports faithful to the work"
description: "Three Sol high assignments for retained executable permissions, routing directory metadata, and reporting across snapshots and resume."
resource: /design/performance-safety/wave1-correctness0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Replayed the Tier 1 fixes, reproduced listed alias and nested routing effects, and scoped the correctness assignments."
  - resource: /design/comparison/refresh-native0.sol61h.md
    title: "Original retained-mode optimization and lack of an isolation guarantee."
  - resource: /transfer/sync/src/listed/walker.rs
    revision: 7298dd65
    title: "KeepLeaf execution and retained coverage."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 7298dd65
    title: "Directory selection, metadata enrichment and preview."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: d7de022a156d164bf5ebf226646a3afa56ac3ba3
    title: "Search ancestors and selected mirrors."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs"
    revision: d7de022a156d164bf5ebf226646a3afa56ac3ba3
    title: "Real native guard and lane acceptance."
  - resource: /design/overnight-review/contracts1.gpt63a.md
    title: "Obligations, coverage and conservative V6 answers."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    title: "Snapshot, partial scan, peer-only and unrequested-side cases."
---

# Wave 1 — Keep writes inside the request and reports faithful to the work

[Shared rules and baseline](README.md) · Three Sol high agents, A–C,
working independently. The cases below describe the reference pair unless
marked as a proposed check. Recreate them on disposable trees. Record the
allowed effects before running either preview or execution.

## A · Retained executable permissions

**Witness.** Only `tool` is owned. The donor's `tool` is `0755`; the
receiver's stat-equal `tool` is `0644`. Hardlink the receiver's file to
an unselected donor name. `RefreshOwned` with `ManifestExecutable` changed
that other name to `0755`. Both the provider and JW's real
[NativeGuard and lane acceptance](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs)
accepted complete coverage. The independent-file control left it `0644`.
This was a test of the adapter, not a full reseed.

The new stream guard misses [listed `KeepLeaf`](../../transfer/sync/src/listed/walker.rs#L794-L814).
Put the shared rule in [the executable correction helper](../../transfer/sync/src/kernel.rs#L91-L114):
first decide whether the executable state differs, then refuse an unsafe
in-place change before `chmod`. Use the prepared target metadata. Check
the stream's extra metadata lookups for redundancy under the stable-tree
contract; preserve its donor-alias protection. An owned name alone does
not authorize replacing its inode.

**Acceptance:**

- No-op retained hardlinks succeed without permission writes or new stats.
  An independent mismatched file changes only the intended bits, once.
- For linked donor, sibling and outside names, assert modes on every name,
  failure before mutation, incomplete listed coverage and no JW adoption.
  Keep earlier successful corrections credited if a later one fails.
- Exercise both the listed and streaming callers, with the [original
  retention semantics](../comparison/refresh-native0.sol61h.md#selected-provider-addition)
  as a control. Split the protection from any redundant-stat optimization.

## B · Traverse a directory without managing its tags

**Witness.** Tag the existing receiver workspace and `pkg/` with
`user.review=keep`; leave both donor directories untagged. Select
`**/cache` with `BestEffort(UserOnly)`. The root now survives, but `pkg/`
loses the tag both with `pkg/cache/` present and **with no match at all**.
JW preview proposed zero writes; execution reported satisfaction.

[JW's search branch](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L687-L705)
uses `keep_dir` to navigate. [The builder](../../transfer/sync/src/stream/policy.rs#L1252-L1316)
returns early for preview and implicitly enriches paired directories on
execution. A custom search has no manifest `RouteOnly` marker.

Give callers an explicit choice between traversing an existing ancestor,
managing a selected directory's metadata and creating a missing ancestor
only when needed. Carry the choice through preview and execution. Check
lazy creation as well as `keep_dir`. Avoid making the generic engine
interpret JW patterns. A route should require no attribute acquisition.

**Acceptance:** compare default and enabled runs, no match, existing and
missing routes, two selected children sharing a parent, and a selected
directory with real tag drift. Preserve unselected ancestors, count a
materialized parent once and retain the existing-root opt-in. The preview
must expose intended metadata work or identify what it couldn't assess.
Test the provider and ordinary JW adapter in separate reviewable changes.

## C · One answer across read, write, snapshot and resume

Work in small commits. Coordinate any changes to the directory preview
representation with B. Use [the coverage experiment](../overnight-review/outcomes0.gpt63a.md#same-files-three-different-answers-about-coverage)
and [the continuation contract](../../doc/continuation/README.md) as starting points.

1. **Assessment.** Give both trees `docs/a`, only the receiver `docs/local`,
   and inspect just `a` under a physical root. The read-only sync summary
   can currently be clean despite partial coverage. Fold focus and changes
   for readers and writers alike. Report the actual comparison recipe or
   withhold a single identity when mixed. A full physical control must find
   `local`.
2. **Obligations.** Preserve the difference between unrequested, absent
   and unassessed on either side. Check peer census versus physical input
   and the [misleading removal preview](../overnight-review/boundaries1.glm53m.md#2--peer-binding-no-reachable-writer--severity-revised).
   A missing donor prefix that leaves requested `lost/old` unanswered, or
   a caller abandoning required work, cannot silently earn satisfaction.
   Intentional exclusions may still satisfy a scoped job.
3. **Snapshots.** Inject cleanup failure after successful publication.
   Two immediate snapshots and the terminal report must agree on failure
   **and** visible credit. Check a newly visible lazy parent before finish
   too; sampling must neither consume nor double its credit.
4. **Resume.** Pause after the narrowed child finishes and again with
   a later sibling active. Replay every legal cut with identical inputs.
   A pause must never improve coverage. Prefer a small accumulated summary
   per active lane. [Conservative V6](../overnight-review/contracts1.gpt63a.md#2-what-must-survive-a-pause)
   may lose detail; propose a forward-only format change if exact parity
   needs it. Treat changed-policy detection separately. Exercise the
   [fresh-process consumer](../../examples/reconcile/tests/process.rs).

## Join A–C

Review common policy and report types before integrating. Run the combined
fixtures with attribute and sharing features in the relevant configurations,
and compare clean, pruned and retained work to the [shared budgets](README.md#performance-rules).
Return an explicit list of remaining weaker answers, any format decision,
and the integrated base for replacement work.
