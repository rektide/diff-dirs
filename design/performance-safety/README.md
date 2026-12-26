---
type: WorkPlan
title: "Correctness and failure safety on a fast path"
description: "Four-wave build, final-pair review, open design decisions, original assignments and performance budgets for diff-dirs and jj-waltz."
resource: /design/performance-safety/README.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
updated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-26" }
sources:
  - resource: "agy://66eb7505-c2bd-4d06-ba5f-1c7a4cc04845"
    title: "Linked completed Wave 4 correctness/performance reviews and joint baseline decision."
  - resource: "agy://0206d7f1-fa76-41cf-8d41-a9eab7113b8a"
    title: "Recorded Wave 4 review reports and joint decision links after post-review fixes and recheck."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    title: "Wave 4 joint decision and verified pair receipts (diff-dirs 9344c7a3 + jj-waltz b328ba13)."
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Performance-first brief, multi-tree qualification, port recheck and links from live metrics to the revised explanation design."
  - resource: /design/roadmap/explain1.gpt63ax.md
    revision: a0eea636
    title: "Two-receiver failure, quiet-repeat inspection and the proposed reporting budget."
  - resource: /design/roadmap/explain0.gpt63a.md
    revision: 50ce6b22
    title: "Targeted checks on the landed pair and the remaining reporting opportunities."
  - resource: /design/performance-safety/recheck3.gpt63a.md
    revision: f210a5b6
    title: "Tightened provider, consumer build break, isolated port and remaining preview and inventory issues."
  - resource: /design/performance-safety/recheck2.gpt63a.md
    revision: 3bcc7cd1
    title: "Joined work counts, privacy and error witnesses, and the 1.0 boundary on cea2fca9 and JW 0baebf36."
  - resource: /design/roadmap/multi-tree-v1-0.gpt63a.md
    revision: 9a0cb360
    title: "Proposed tickets and the JW acceptance scenario."
  - resource: /design/performance-safety/one-oh0.gpt63a.md
    title: "Proposed 1.0 boundary, fixes and feature choices."
  - resource: /design/performance-safety/recheck1.gpt63a.md
    revision: 3ea48655
    title: "Rechecks on e5412e3f and JW 3896ddd3."
  - resource: /design/performance-safety/assessment0.gpt63a.md
    title: "Owner's assessment and reading paths through four open decisions."
  - resource: /design/overnight-review/review0-syn0.gpt63a.md
    revision: 89584261
    title: "Original review priorities, including the earlier recommendation to stage by default."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: "Separate direct creation, optional private publication and existing-leaf replacement."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Focused traversal, per-target admission and internal receipts."
  - resource: /transfer/sync/README.md
    revision: 7298dd65d3e6f848fff62149c9e0f8ee818657e2
    title: "Stable-tree assumptions, current defaults and partial failure contract."
  - resource: /perf/operation/src/bin/stream-guard.rs
    title: "Workloads, release timing and independent allocator build."
  - resource: /perf/results/assessment-first-013/README.md
    title: "Matched provider and consumer controls with separate timings and traces."
---

# Correctness and failure safety on a fast path

## After the JW port · 26 December

[The three previous priorities passed](../roadmap/explain0.gpt63a.md#the-three-earlier-priorities)
on `a34c6ee5` + JW `75bc2bec`: real workspace tests, both preview orders
and detection of the removed `TryFrom` implementation. See [two files,
three outcomes](../roadmap/explain0.gpt63a.md#two-files-three-outcomes)
for why a selected action, an application and a visible write need distinct labels.

[Explanation revision 1](../roadmap/explain1.gpt63ax.md#what-id-want-to-see)
shows a failed reseed where both receivers installed a file before one
was abandoned. Its [proposed checks](../roadmap/explain1.gpt63ax.md#proof-before-promotion)
cover how to preserve that credit and account for shared routes once.

## After the API changes · 24 December

**[The provider fixes held; the consumer needs a port](recheck3.gpt63a.md).**
JW `0baebf36` no longer builds against `2a07dc1c`. The trial migration
passed the real release scenarios, including a separate replay of the
unreadable-donor failure. Before the freeze, see [mixed-policy preview](recheck3.gpt63a.md#preview-can-lose-a-copy-requirement)
and [the API inventory control](recheck3.gpt63a.md#how-much-to-trust-the-new-inventory).

## After multi-workspace qualification · 24 December

**[Use the copier as the baseline; hold the API freeze](recheck2.gpt63a.md).**
Real `jw add` and `jw reseed` share donor reads. The previous lane, coverage,
literal-path and manifest failures have good controls. For the remaining
work, start with [two decisions on one file](recheck2.gpt63a.md#privacy-works-a-repeated-decision-can-still-cancel-it)
and [two ways an unreadable donor can fail](recheck2.gpt63a.md#the-unreadable-donor-has-two-error-paths).
The [packaged consumer](recheck2.gpt63a.md#before-freezing-the-public-api)
passed; the active cursor example still fails to build.

## Before 1.0 · 23 December

**[1.0 ticket proposal: one donor, many workspaces](../roadmap/multi-tree-v1-0.gpt63a.md).**
JW's in-process multi-tree execution is required. Continuation stays
experimental. The [23 December checks](recheck1.gpt63a.md) cleared the
old suite failures and exposed a mixed-lane bug. Use [work counts under
contention](../roadmap/multi-tree-v1-0.gpt63a.md#performance-evidence-on-a-busy-workstation)
and defer timing comparisons. See also the [feature shortlist](one-oh0.gpt63a.md#additions-that-would-earn-their-place).

## After the build · 22 December

**[Start with the owner's review](assessment0.gpt63a.md).** The four waves
landed. The [build handoff](wave4-decision0.gem4nh.md) proposes accepting
`9344c7a3` + JW `b328ba13`. The follow-up recommends keeping the fast
writer but holding that baseline. A resumed job reached the wrong tree,
and a separate JW path lookup selected an extra directory. See the
[new CLI and performance experiments](recheck0.gpt63a.md).

**Tracing a finding from the original review?** The [rebuild reading guide](../overnight-review/README.md#reading-guide)
pairs each earlier failure with what changed and what remains open. To
compare the build team's evidence with the follow-up, read the
[post-review corrections](wave4-decision0.gem4nh.md#post-review-correction-receipts)
alongside [the assessment of performance claims](assessment0.gpt63a.md#what-i-believe-about-performance).

| Open ADR | Decision to make |
|---|---|
| [Continuation](adr-continuation0.gpt63a.md) | Which roots, policy and pending work must the next process prove before it can write? |
| [Manifest authority](adr-manifest0.gpt63a.md) | Should a read-only query pay to decide whether each file could replace a directory? |
| [Failure and metadata receipts](adr-receipts0.gpt63a.md) | Who carries physical facts through to the user when a copy fails or only a tag changes? |
| [Sharing](adr-sharing0.gpt63a.md) | Are we verifying particular repairs or promising a property of every selected output? |

## Original brief

**Fix wrong changes and wrong answers first. Buy more protection against
failed operations where we can show what it costs.** Keep `DirectReplace`
as the working default and `AtomicStagedReplace` available to callers who
need it. This revises the [morning review's recommendation](../overnight-review/review0-syn0.gpt63a.md#2-prepare-the-new-copy-before-discarding-the-old-one)
to stage every replacement. A cheaper order of operations may protect
against common failures without charging every changed file for staging.

| Situation | Required response |
|---|---|
| A successful sync changes a name the caller never selected | Correct the authority check. A speedup cannot justify the write. |
| A partial scan says clean, or a known failure says success | Correct the report. If evidence is missing, give a weaker answer. |
| An authorized change fails after removing the old name | Report the loss accurately. Compare ways to prevent it, including their success-path cost. |

The [sync contract](../../transfer/sync/README.md#safety-boundary-and-verification)
assumes stable, nonhostile trees. A pre-existing hardlink needs no race to
change an unselected file. Preserving one old name through preparation
doesn't imply whole-tree rollback or crash durability.

## Dispatch and decisions

Give each **Sol high** agent this cover, its wave brief, its assignment
letter and the exact starting revisions. These are proposed assignments.
The coordinator owns interface decisions, integration order and the final
interpretation of evidence.

| Wave | Parallel work | Decision before proceeding |
|---|---|---|
| [1 · Correctness](wave1-correctness0.gpt63a.md) | A: retained permissions. B: directory authority. C: reports and resume. | Do actual writes stay in scope, and can callers trust the answer? |
| [2 · Replacement](wave2-replacement0.gpt63a.md) | D: cheaper failure protection. E: independent staged-replacement experiments. | Which protections earn default status, and which remain opt-in? |
| [3 · Sharing](wave3-sharing0.gpt63a.md) | F: one cross-repository owner for the library and `jw reseed`. | What can the application actually establish, at what cost? |
| [4 · Validation](wave4-validation0.gpt63a.md) | G: [independent correctness review](wave4-correctness-review0.gem4nh.md). H: [independent performance comparison](wave4-perf-review0.gem4nh.md). | [Joint decision](wave4-decision0.gem4nh.md): proposed pair `diff-dirs` `9344c7a3` + `jj-waltz` `b328ba13` after post-review fixes (`H-R1`, `G-B1`, `G-N1`, `G-N2`, `G-N3`) and 12k-file ABBA recheck. |

**Start A, B and C together.** E may start measuring the unchanged baseline
alongside them. Join A–C before D changes the writer. Compare D and E on
the same integrated base before selecting a replacement policy. F needs
that decision and B's directory semantics. Freeze the integrated candidate
before G and H start; join both reports before corrections. A blocked or
missing result leaves its question open.

## Starting point and change discipline

The reference pair is `diff-dirs` **`7298dd65d3e6`** and `jj-waltz`
**`d7de022a156d`**. Recheck the actual tips and record any intervening
changes. The [original reviews](../overnight-review/README.md) predate the
eight commits over `89584261`. The rechecks used pre-split `d383183b`, whose
tree exactly matches `7298dd65`. Preserve the new controls for duplicate
requests, narrowed collapse, linked-file writes, existing-root opt-in and
invalid sharing settings. The [consumer account](../../doc/consumer/jj-waltz.md#current-contextual-adoption)
distinguishes ordinary payloads from tracked files.

- Use isolated jj workspaces for overlapping edits. For consumer tests,
  pair sibling `jj-waltz/` and `diff-dirs/` trees and check Cargo's resolved
  paths. Record both revisions even when both packages say `0.13.0`.
- **One reviewable behavior per commit.** Include its regression and positive
  control. Separate mechanical extraction, harness changes, experimental
  optimizations and default changes. Each intermediate commit must build.
  Explain the trigger, new behavior and remaining limit in the message.
- Keep integration tests beside the relevant behavior. Avoid unrelated
  formatting or a final bulk test commit. Preserve useful negative results
  with the experiment; keep rejected implementations off the delivery stack.
- Keep traversal shared. Put physical protections where all relevant writers
  pass, and application ownership choices where the caller knows them.
  Review any public API, checkpoint format or default change explicitly.

## Performance rules

| Path | Budget and evidence |
|---|---|
| Clean, all admitted | No extra filesystem calls or per-entry allocations. Compare wide, sharded and tiny directories; inspect requested bytes and peak live memory too. |
| Pruned or focused | Preserve pre-stat rejection and per-receiver admission. Hold useful work fixed while varying rejected width. Charge reopened directories for their full listing. |
| Fresh creation | Preserve direct exclusive creation, optional private publication and bounded parallelism. No new per-leaf staging or parent checks on this path. |
| Retention | Use already acquired facts. No new blanket stat, file open or privacy scan for leaves needing no change. |
| Replacement | Count opens, unlinks, renames, staging attempts, peak descriptors and allocation deltas per replacement. Separate ordinary files from type changes. |
| Optional evidence and resume | No xattr or block-map calls when disabled. No serialized state or path-rich reporting for ordinary in-process users who didn't request it. |

**Measure against a matched control.** Record toolchain, feature graph,
filesystem and mount options, umask, copy policy, concurrency, fixture and
sample order. Alternate release binaries on equivalent fresh fixtures;
time the operation separately from setup and verification. Report paired
differences and spread. Investigate repeatable regressions; noisy timings
cannot establish zero cost. Serialize measurements on a shared host.

Use [stream-guard](../../perf/operation/src/bin/stream-guard.rs) for the
library and [whole-command controls](../../perf/results/assessment-first-013/README.md#whole-commands)
for JW. Run timing, allocator census and syscall tracing separately. For
example, from the provider root with a dedicated scratch directory:

```sh
cargo run --offline --locked --release -p diff-dirs-perf-operation --bin stream-guard -- \
  run --root .test-agent/stream-guard --suite clean --rounds 8 --format md
cargo run --offline --locked --release -p diff-dirs-perf-operation --features alloc-measure --bin stream-guard -- \
  run --root .test-agent/stream-guard --suite clean --rounds 2 --format md
```

## What each agent returns

Lead with one example of what a user will see. Give the ordered commits,
exact tests and configurations, before/after filesystem state and reports,
performance deltas with denominators, and any skipped or failed checks.
Identify the smallest remaining decision and what evidence would change
your recommendation. The coordinator reconciles shared files and reruns
the checks affected by integration before handing off the next base.
