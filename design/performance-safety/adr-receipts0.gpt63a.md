---
type: ArchitectureDecisionRecord
title: "OPEN — Who tells the caller what happened to the old file?"
description: "Decide where to turn stream outcomes into user-visible results without losing failure facts, hiding metadata writes or taxing successful entries."
resource: /design/performance-safety/adr-receipts0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Traced the two projections and exercised the provider, JW adapter and built CLI against matching failures."
  - resource: /design/performance-safety/recheck0.gpt63a.md
    revision: 47bd1a35
    title: "Real late clone failure, wrong donor path and invisible attribute-only change."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Why the original receipt work avoided a public fold and a second action vector."
  - resource: /transfer/sync/src/facade.rs
    revision: 9344c7a3
    title: "Existing facade conversion and cleanup handling."
  - resource: /transfer/sync/src/model.rs
    revision: 9344c7a3
    title: "The cause-wrapper disposition and its default."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 9344c7a3
    title: "Sealed selection accounting and failure side and disposition."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: b328ba138636b949135039be5c19278576c7656c
    title: "Consumer-specific accounting and ordinary failure reconstruction."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs"
    revision: b328ba13
    title: "User-visible projection of ordinary results, preview and errors."
---

# OPEN — Who tells the caller what happened to the old file?

**Unresolved. My recommendation is a small provider-owned failure record
and explicit counts by kind of work.** Keep JW in charge of workspace
policy, user wording and command status. Settle the error path first;
it fixes the most consequential ambiguity without adding work per file.

## What a user needs

After `reflink_file: Invalid argument`, do I still have a usable copy?
The [same physical failure](recheck0.gpt63a.md#2-the-receiver-disappeared-the-adapter-said-it-had-not-been-retired)
gave the right answer through `mirror`, the wrong answer through the
JW adapter, and no answer in the CLI. All three correctly said the job
failed. A generic warning about partial work cannot distinguish these cases:

| Fact about this name | Meaning for a person recovering the job |
|---|---|
| Donor couldn't be opened before retirement | The old receiver survived. Fix the donor access problem. |
| Old name retired, install incomplete | The receiver needs reconstruction. Zero new copies is not reassuring. |
| Installed but verification unmet | The new file is visible. Inspect the failed requirement before retrying. |
| Published but cleanup failed | Retain publication credit. Investigate the cleanup separately. |
| Evidence unavailable | Inspect the name. Never infer survival from missing fields. |

These are local facts. None promises rollback of earlier siblings or native
workspace establishment. Report **which side failed** separately from **what
happened to the receiver**. A source read could fail after retirement.

## Why this drifts

The [provider facade](../../transfer/sync/src/facade.rs#L423-L528) and
[JW adapter](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1384-L1476)
both reconstruct a `Failure`. Only the first knows to wrap the cause
for post-retirement cases. [A missing wrapper means `PreRetirement`](../../transfer/sync/src/model.rs#L158-L167).
Even the facade matches secondary records by list length and position.
Adding another public error variant cannot make all these conversions
faithful by itself.

Success has a similar problem. The [internal receipt](../../transfer/sync/src/stream/policy.rs#L1191-L1231)
counts namespace work. [JW counts choices while selecting](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L662-L891)
and separately counts directory attributes in preview. [Rendering](file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs#L629-L649)
drops that field. A directory can be retained **and** have a tag removed.
Changing the meaning of `files_copied` or `retained` won't describe it.

## Choices

| Choice | Benefit | Cost or reason to reject |
|---|---|---|
| A · Repair JW locally | Smallest immediate patch; the consumer can carry the original `EffectError` beside its current error. | Another conversion has to track every new disposition. Saved reports and other callers still solve the same problem. |
| **B · Provider converts once; consumers add context** | The code that retires, installs or publishes owns the outcome. One tested conversion serves `mirror`, JW and the saved failure representation. | A small versioned interface, a decision about missing evidence and some migration in JW. |
| C · Expose an event stream or public reporting fold | A specialist can derive its own history, forecasts and aggregates. | Must define ordering, visibility, abandoned batches and replay. A second per-entry log would break the [existing budget](README.md#performance-rules). No current example requires this to fix the fault. |

## Smallest useful B

1. Provide a cold-path conversion on a failed lane, supplied with its bound
   roots. Carry the exact native path, side when known, stage, category,
   available OS error, target disposition and ordered secondary causes.
   Keep the live cause chain where possible. Save stable data fields across
   transport; never parse display text to recover them. Explicitly distinguish
   unavailable evidence. Do not let generic `Issue` construction manufacture
   an assurance about the target.
2. Have both adapters consume it. Preserve the original per-lane planned,
   visible and failed totals. JW adds receiver, phase and native progress.
   Render actionable survival information in text and machine-readable fields
   in JSON, including the path on the right side. Update its
   [wire schema](file:///home/rektide/src/jj-waltz/docs/schema/refill-v2.schema.json)
   and fixtures with an explicit compatibility decision.
3. In a separate change expose **would conform** in preview and **actually
   conformed** on execution. Carry the option in the command envelope. Count
   changed entries in consistent units, including directory-only changes.
   Preserve the distinction between a scheduled check and a successful
   mutation. Derive generic totals from sealed actions and actual scope
   accounting; retain application-only counters where they answer a different
   question. No second traversal, per-file event queue or new filesystem probe.

**What would change my vote:** choose A if the existing provider types can
be passed through all projections intact with no parallel reconstruction,
including after a pause. Revisit C if two real consumers need ordered
per-action history that aggregate receipts cannot answer.

**Test the choice end to end.** Compare raw stream, facade, adapter,
resumed failed lane and CLI against actual disk state for each row above.
Include failure after one successful sibling, a secondary cleanup error,
a directory-only tag edit followed by a quiet repeat and a selector that
refuses after considering earlier entries. Compare planned work only at
the same scope and stage. Require unchanged clean-path allocation and
syscall counts. The owner question is how much recovery information to
promise across processes, not whether an absent name may be called intact.
