---
type: ReviewBrief
title: "Wave 4 — Independent correctness and performance review"
description: "Freeze paired revisions, challenge filesystem and reporting claims, compare matched workloads and decide what the next baseline can promise."
resource: /design/performance-safety/wave4-validation0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Defined independent review questions, evidence requirements and the joint decision."
  - resource: /design/overnight-review/README.md
    title: "Precedent for independent findings followed by directed challenges."
  - resource: /design/overnight-review/workspace0.gpt63a.md
    title: "Prior serial workspace failures and mask controls."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    title: "Limits of the allocation, probe-count and consumer comparisons."
  - resource: /perf/results/assessment-first-013/README.md
    title: "Release command controls, standalone traces and machine conditions."
  - resource: /perf/comparison/Cargo.toml
    title: "The performance comparison package enables the optional file-comparison backend."
---

# Wave 4 — Independent correctness and performance review

[Shared rules and baseline](README.md) · Two fresh Sol high reviewers.
**G asks whether the filesystem and reports match the request. H asks
what each guarantee costs.** Pick reviewers who didn't implement the
changes they are judging. Each writes a separate, revision-bound report
before reading the other's findings.

## Freeze the comparison

The coordinator supplies the starting and integrated `diff-dirs` +
`jj-waltz` revision pairs, build flags, policy decisions and known limits
from [correctness](wave1-correctness0.gpt63a.md),
[replacement](wave2-replacement0.gpt63a.md) and
[sharing](wave3-sharing0.gpt63a.md). Include the actual resolved path
dependencies, lockfiles and compiler. Use isolated disposable trees. Keep
the candidate fixed during review; schedule heavy suites and timing runs
at separate times on the same host.

## G · Try to break the promises

Before running a case, record allowed changes and required answers
independently of the engine. Compare the donor, receiver, unselected
names, preview, progress and final disposition. Vary one condition per
control so a passing case explains the failing one.

| Challenge | What would disprove the claim? |
|---|---|
| Ordinary search and tracked refresh with hardlinked names; no-match `**/cache` | Any unselected mode or tag change, or complete adoption after a refused required correction. Include a legitimate correction and a no-op hardlink. |
| Combined requests in both orders; type change above a protected descendant | Deletion without authority, or rejection of the unrestricted control. Check final bytes even if preview agrees. |
| Donor-open, late clone, partial removal, rename and post-publication cleanup failures | A missing old name where protection was promised, unreported retirement where loss is permitted, lost visible work or leaked stages. |
| Paired reader and writer, repeated snapshots, legal pauses and fresh-process resume | A stronger claim after losing evidence, different predicate identity, false success after a known error or double credit. |
| Disabled, unavailable and enabled sharing through JW | Hidden probes while disabled, a silent missing backend, or a claimed repair supported only by clone counts. Separate hardlink and independent-copy fixtures. |

Run affected product suites with and without `file-comparison`, relevant
parallel and default paths, and the standalone [correspondence](../../examples/correspondence/README.md)
and [reconcile process](../../examples/reconcile/tests/process.rs) checks.
Use a targeted package selection for backend-off evidence: the [performance
comparison package](../../perf/comparison/Cargo.toml) enables that backend.
Check the actual feature graph. Exercise the consumer command separately
from its adapters. Run advertised examples against the candidate.

Own the serial workspace run using the [prior reproduction](../overnight-review/workspace0.gpt63a.md#reproduction).
Recheck mask-sensitive assertions under `077` and `022`. Identify any
remaining lock contention, disconnected phase recorder or script-retirement
failure against the control. Report exact selection, passed, failed,
skipped and unrun totals. A baseline failure is still a failure; don't
attribute it to the candidate without a comparison.

## H · Price the guarantees

Apply the [shared measurement rules](README.md#performance-rules). Confirm
equivalent file outcomes before comparing speed. Report raw samples,
paired deltas and dispersion. Separate the two questions:

1. **Does unrelated work pay?** Clean wide, sharded and tiny trees; fixed
   admitted work with growing rejection width; one and two receivers;
   retained no-op files and fresh creation. Compare calls, allocations,
   requested bytes, peak live bytes and handles. Trace equal pairs as well
   as absent files. A fresh-only trace can't show disabled repair overhead.
2. **What does the protected operation pay?** Changed leaves, renewals,
   type changes and repair verification separately. Include small and large
   payloads in matched [whole JW commands](../../perf/results/assessment-first-013/README.md#whole-commands).
   Keep directory traversal, physical writes and external JJ work distinct.
   Use a same-consumer control where compatible to isolate provider impact.
   If both revisions moved, label the result a paired system comparison.

Use the [measurement audit](../overnight-review/outcomes0.gpt63a.md#3-what-the-numbers-buy)
as a list of traps. Do not turn probe counts into elapsed time, allocation
averages into type sizes, or subprocess counts into a latency percentage.

## Joint decision

Join both reports, then send targeted questions on disagreements. Require
one row per material promise:

| Promise and affected caller | Control → candidate evidence | Cost and denominator | Remaining limit | Recommendation |
|---|---|---|---|---|
| Example: old file survives donor-open failure | Old and new inode/bytes, error side, trace | Opens per changed regular file | Late clone still fallible | Default if confirmed |

Recommend **default**, **opt-in**, **revise** or **defer** per behavior.
Wrong successful writes and false success reports block the affected claim.
For a costly safeguard, compare a narrower scope before recommending a
default change. Mark missing evidence explicitly. Preserve the reviewed
revision before corrections; use separate commits and recheck the affected
comparisons on the resulting pair. Update the maintained contracts,
consumer account and measurement record only for conclusions supported
by that pair. The owner decides which defaults and baseline to accept.
