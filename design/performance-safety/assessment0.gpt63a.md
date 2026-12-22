---
type: ReviewSynthesis
title: "After the four waves: keep the fast writer, hold the baseline"
description: "Owner's assessment of the corrected diff-dirs and jj-waltz pair, with new counterexamples, four open decisions and recommended landing order."
resource: /design/performance-safety/assessment0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Reviewed implementation and measurement claims, ran consumer and manifest experiments, and joined three independent Astra high studies."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    revision: 19e26b6a847ffac56c143878459a82efd98a9fa2
    title: "Proposed defaults and final-pair recheck."
  - resource: /design/performance-safety/wave4-correctness-review0.gem4nh.md
    revision: 60bda99f
    title: "Independent candidate controls, failures and test selections."
  - resource: /design/performance-safety/wave4-perf-review0.gem4nh.md
    revision: 1b11a220
    title: "Release samples, allocation counters and trace denominators."
  - resource: /design/performance-safety/recheck0.gpt63a.md
    revision: 47bd1a35
    title: "New final-pair CLI, adapter and manifest experiments."
  - resource: /design/performance-safety/adr-receipts0.gpt63a.md
    revision: e23632ae
    title: "Alternatives for preserving user-visible outcomes."
  - resource: /design/performance-safety/adr-continuation0.gpt63a.md
    revision: 242ffe32
    title: "Independent public-API and fresh-process continuation study."
  - resource: /design/performance-safety/adr-sharing0.gpt63a.md
    revision: c5aea31c
    title: "Independent release CLI and custom sharing-policy study."
  - resource: /design/performance-safety/adr-manifest0.gpt63a.md
    revision: 3d8b59c8
    title: "Independent authority-cost analysis and differential predicate experiment."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Prior selections on focused traversal, ownership and internal receipts."
  - resource: /README.md
    revision: 9344c7a3
    title: "Library specification and onboarding examples."
verification:
  scope: "Provider 8a5ca92c through 9344c7a3, documentation 19e26b6a; consumer d7de022a through b328ba13. Targeted Linux/Btrfs checks and source review."
  method: "Compared the proposed baseline with new experiments and the cited controls. No complete rerun of the earlier matrix, crash tests or cross-platform campaign."
---

# After the four waves: keep the fast writer, hold the baseline

**I'd keep the implementation and decline to sign off on the pair yet.**
The build found a good tradeoff for ordinary file replacement. The reasons
to hold are more basic: a resumed job can act on a different tree, the
default JW reader can widen a selection, and JW loses the distinction
between an old file surviving and disappearing. These failures occurred
on disposable fixtures. The first two involve successful operations.

Read the [build team's decision](wave4-decision0.gem4nh.md) for what landed.
Its G and H reviews studied `2b44690e` + `f60e978d`. Their five findings
received real corrections. This assessment concerns the **later** pair,
`9344c7a3` + `b328ba13`, including cases their checks didn't cover.
Some defects are inherited. What matters for acceptance is whether the
proposed guarantee is true today.

## Three default decisions

| Proposed default | My vote | Why |
|---|---|---|
| Direct overwrite, staged on request | **Keep.** | Reusing the donor handle protects against open failure. Staging the incoming file before taking apart a directory buys more protection exactly where there's more at stake. |
| Compile file comparison into JW; sharing off at runtime | **Keep, provisionally.** | The large unused comparison memo is now allocated on demand. Disabled sharing didn't show the earlier consistent penalty in the follow-up. Don't enable routine extent scans. |
| Forward-only V7 checkpoint baseline | **Hold.** | Keep quiescent pauses and the forward-only policy. Saving the right version number and request fingerprint still doesn't bind the next process to the right directory. |

## Where I'd steer differently

### 1. Make the original request survive every representation

Imagine `s` and `t` in two different projects. Start reconciling the first
using relative paths. Resume from the second with the **same absolute cursor**.
The [fresh-process test](adr-continuation0.gpt63a.md#2-same-cursor-different-receiver)
removed `second/t/docs/local` and left the intended first tree alone.
**Until fixed, use absolute roots from the start; don't resume a relative
cursor from another working directory.** This isn't on the ordinary
in-process `mirror` or `jw reseed` path.

Separately, selecting ignored `**/outdir` through `jw reseed` copied
an extra directory. On Unix, `a\b` is one name; `a/b` is two. The
[embedded reader looked up the second directory's ignore rules for both](recheck0.gpt63a.md#1-a-faster-reader-selected-an-extra-directory).
The CLI-backed control respected the distinction. Preserve literal native
names; use the CLI backend as a differential control. Keep embedded
reads, with the same path-selection tests required of both backends.

These are boundaries where a path becomes a different path. Fix them
before debating how much failure protection to buy.

### 2. Pay for destructive authority when proposing destruction

The costliest surprise was in a **read-only** operation. With 2,048
unchanged file pairs, adding 2,048 unrelated manifest exceptions took
one group from **7.31 ms before the final fix to 329.69 ms after it**.
No file was a candidate for directory replacement. The [recheck](recheck0.gpt63a.md#4-a-preview-fix-made-an-unrelated-read-45-times-slower)
isolates the last commit. A flag that fits in existing padding can still
cost four million map visits.

Keep the common preview and execution refusal. My immediate choice is
the compatible ordered-range correction for **both** ancestor questions,
with a differential test against the old predicates. Then aim for **zero
implicit subtree queries** on ordinary reads. The [manifest ADR](adr-manifest0.gpt63a.md)
explains why that second move may require sharing the original immutable
input with detached groups. Measure retention before taking the API break.
This result does not describe JW's exact-only tracked manifest or plain
physical walks.

### 3. Make the answer survive the trip to the user

The best failure-safety work is stranded one layer below the command.
With an unreadable donor, `mirror` names the donor, but JW names the
receiver. On a real late clone failure, `mirror` says the old name is
gone. The JW adapter says *pre-retirement*, and CLI JSON omits the
distinction. In a successful [directory-tag-only run](recheck0.gpt63a.md#3-the-dry-run-hid-the-only-intended-change),
the inspected preview and the execution report both hid the only change.

I'd choose the [small shared receipt](adr-receipts0.gpt63a.md). Let
`diff-dirs` own physical facts, and JW own workspace meaning. Start by
moving the accurate failure conversion to a common entry point and carrying
it through JSON, text and checkpoints. Keep metadata effects in their own
units. Don't build a second per-file history or freeze a general callback
API to solve this.

### 4. Separate privacy, verified repair and a final guarantee

The [sharing study](adr-sharing0.gpt63a.md) shows why “ensure” is too
broad. With `--refresh-check mtime`, unequal sizes skipped even a requested
privacy check. With ordinary checks, a changed file installed successfully
but the next identical run failed trying to verify inline sharing. A custom
caller that collected two repair decisions before enqueuing them silently
lost both verification obligations. The built-in caller happens to consume
each immediately.

Make the obligation part of the selected action. Offer **private receiver**
independently of disk-layout inspection, using already acquired metadata
where sound. Call the stronger current operation **verify repairs**. Require
a real consumer and evidence about *all selected regular outputs* before
offering a final shared-payload guarantee. For optional renewal of an
already acceptable copy, I'd test staging first: a failed improvement is
a particularly poor reason to lose a usable file.

## What I believe about performance

- **Replacement:** the [raw dirty samples](wave4-perf-review0.gem4nh.md#31-dirty-replacement-donor-open-protection-staging-and-collapse-diff-dirs)
  support an incremental staging cost. Recomputing the 256-file medians
  gives 35.44 ms direct vs 39.54 ms staged, about 16 µs per changed file
  by difference of medians. The allocation gap is one request **per batch**.
  Good reason to keep the choice. The 479 µs collapse figure is total cost,
  not the incremental price of staging.
- **Compiled-in features:** the [later 12k recheck](wave4-decision0.gem4nh.md#h-r1-performance-recheck-on-the-fixed-pair-9344c7a3--b328ba13)
  has four pairs. The `add` deltas range from −78.8 to +92.8 ms; their
  median is +6.25 ms. That's encouraging, not proof that overhead vanished.
  The cell remains 216 vs 208 bytes. Measure heavy comparisons separately;
  [the memo now allocates and locks on demand](../../tree/inspect/src/acquire.rs#L577-L585).
- **Ordinary work:** requested bytes improved broadly in the [candidate
  results](wave4-perf-review0.gem4nh.md#21-matched-abba-timing-and-allocator-census-8a5ca92c--2b44690e).
  “Strictly fewer allocations everywhere” overstates that table: clean-wide
  `mirror_a` gained one request. Several wall medians rose within noisy
  ranges. No matched old-to-new whole-command trial isolated the embedded
  JJ migration. Neither feature-toggle arm prices its contribution.
- **Next optimization:** skip pointless work before caching it. H saw
  4,096 inline unknowns and no repairs for about 204 ms extra ordinary
  time. Measure actionable bytes on real mixed payloads before investing
  in layout caches. One *fresh* donor map shared across N repaired receivers
  still costs N+1 maps, not N. Reusing old evidence changes the guarantee.

## Landing order

1. **Contain wrong-tree and wrong-selection writes.** Bind resumable roots
   at initial admission; refuse ambiguous saved roots. Fix JW path identity.
   Test changed working directories and the two `.gitignore` spellings.
   In parallel, repair the manifest regression with unchanged authorization.
2. **Close the small correctness holes before redesign.** Never allocate a
   private stage at its own final name. Preserve reserved sibling names
   or refuse that cut. Count stopped paired descents so a custom policy
   cannot [certify unseen contents](adr-continuation0.gpt63a.md#which-question-does-the-report-answer).
   Fix lost error and tag receipts and bind sharing checks to the right slot.
3. **Choose the durable contract.** I favor the [bound job](adr-continuation0.gpt63a.md#proposed-decision-and-alternatives)
   only at the opt-in continuation boundary. If no external V7 jobs need
   support, make one forward-only successor after agreeing its minimum
   evidence. If there are live cursors, establish their owners and a pinned
   completion path first. Independently choose the narrower sharing promise.
4. **Requalify the exact pair.** Rerun the affected cases through public
   APIs and the actual CLI, including two consecutive cuts and a failed
   peer. Compare final builds with both physical and manifest workloads.
   Resolve the [known suite exceptions](wave4-decision0.gem4nh.md#open-owner-choices-and-deferred-follow-ups)
   explicitly. The JW preview fixture failure postdates the original
   `d7de022a` control even if it predates the sharing changes.

One inexpensive completion gate is still missing: run the advertised
examples. The [root walkthrough](../../README.md#coordinated-multiple-destinations)
still teaches a retired interface, the [process guide](../../examples/reconcile/README.md#run)
uses retired flags and the [sync snippet](../../transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy)
passes six arguments to [a five-argument function](../../transfer/sync/src/stream/mod.rs#L333-L339).
Replace those examples from executable fixtures as the contracts settle.

The four ADRs are open. None of the recommendations above records owner
acceptance or a product fix.
