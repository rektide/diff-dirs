---
type: ReviewGuide
title: "Rebuild reading guide: from the morning review to the four-wave follow-up"
description: "Compare the original findings, the fixes that landed, the corrected-pair experiments and four open design decisions."
resource: /design/overnight-review/README.md
status: maintained
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
updated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-26" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Connected the original findings to the four-wave build and rechecked the landed provider and consumer fixes."
  - resource: /design/roadmap/explain0.gpt63a.md
    revision: 50ce6b22
    title: "26 December pair verification and a readout of a real reconciliation."
  - resource: /design/performance-safety/recheck3.gpt63a.md
    revision: f210a5b6
    title: "Provider corrections and external JW trial migration."
  - resource: /design/performance-safety/recheck2.gpt63a.md
    revision: 3bcc7cd1
    title: "Which original failures now pass and what still prevents a 1.0 freeze."
  - resource: /design/performance-safety/assessment0.gpt63a.md
    revision: 5de767dd
    title: "Post-build assessment of the proposed defaults and recommended landing order."
  - resource: /design/performance-safety/recheck0.gpt63a.md
    revision: 47bd1a35
    title: "CLI selection and reporting experiments and measured manifest regression."
  - resource: /design/overnight-review/review0-syn0.gpt63a.md
    title: "Owner's synthesis of the review evidence and proposed priorities."
  - resource: /design/overnight-review/consumer0.gpt63a.md
    revision: 965a2d8a
    title: "Newer consumer evidence from pinned JW and provider sources."
  - resource: "opencode://ses_d84c39a47ffer3gnPw5WN0EONo"
    title: "Commission and organize five independent reviews and a joined question round."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Build team's handoff and claims to examine."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    revision: 2ee56d7ff04ff6674e9c139143b404f02ae92a28
    title: "Accepted direction, required examples, and evidence gates."
  - resource: /README.md
    title: "Project specification."
---

<a id="morning-review--15-december-2026"></a>

# Rebuild reviews · 15–24 December 2026

**Considering 1.0?** Start with the [26 December checks on the landed pair](../roadmap/explain0.gpt63a.md#the-three-earlier-priorities).
The [API and JW follow-up](../performance-safety/recheck3.gpt63a.md)
records the preceding break and trial port after [multi-workspace qualification](../performance-safety/recheck2.gpt63a.md).
Compare the
[acceptance scenario](../roadmap/multi-tree-v1-0.gpt63a.md) with the
[23 December failures](../performance-safety/recheck1.gpt63a.md).

**Returning after the four waves? [Start with the 22 December assessment](../performance-safety/assessment0.gpt63a.md).**
It recommends keeping the fast writer and holding off on accepting the
proposed baseline. For the shortest route, read the [three default choices](../performance-safety/assessment0.gpt63a.md#three-default-decisions)
and [recommended fix order](../performance-safety/assessment0.gpt63a.md#landing-order).

## Reading guide

The table below records the questions at the 22 December handoff.
The [replay results](../performance-safety/recheck2.gpt63a.md#earlier-cases-replayed)
and [experimental continuation checks](../performance-safety/recheck2.gpt63a.md#experimental-continuation)
update them for `cea2fca9` + JW `0baebf36`.

The [15 December synthesis](review0-syn0.gpt63a.md) explains what prompted
the work. The [Wave 4 handoff](../performance-safety/wave4-decision0.gem4nh.md#joint-per-promise-decision-table)
lists what landed. The [follow-up experiments](../performance-safety/recheck0.gpt63a.md)
tested the corrected pair (`diff-dirs` `9344c7a3`, `jj-waltz` `b328ba13`).
Pick a question to follow across both reviews:

| Question | What changed | What still needs a decision |
|---|---|---|
| Can a request widen into a deletion? | [Conflicting requests](boundaries1.glm53m.md) now fail, and preview also refuses narrowed directory replacement. | [Manifest ADR](../performance-safety/adr-manifest0.gpt63a.md): how to keep that protection without charging unrelated reads. For JW's separate selection issue, see [two different `.gitignore` paths](../performance-safety/recheck0.gpt63a.md#1-a-faster-reader-selected-an-extra-directory). |
| Can I trust a resumed run? | The [old focus loss](contracts1.gpt63a.md#2-what-must-survive-a-pause) was addressed in V7. A [new process test](../performance-safety/adr-continuation0.gpt63a.md#2-same-cursor-different-receiver) reached a different receiver through relative roots. | [Continuation ADR](../performance-safety/adr-continuation0.gpt63a.md#proposed-decision-and-alternatives): what must be bound before another process can write? |
| Did the old copy survive? | [Direct replacement used to unlink first](replacement1.gpt63a.md). The [new path](../performance-safety/recheck0.gpt63a.md#2-the-receiver-disappeared-the-adapter-said-it-had-not-been-retired) survives donor-open failure but can still lose the name if cloning fails. | [Receipts ADR](../performance-safety/adr-receipts0.gpt63a.md): how should the CLI report that loss and metadata-only changes? |
| Are files private and sharing storage? | The [earlier JW build](consumer0.gpt63a.md) lacked the block probe. The newer default build includes it, with repair still opt-in. | [Sharing ADR](../performance-safety/adr-sharing0.gpt63a.md#three-promises-worth-separating): distinguish private files, verified repairs and a guarantee about every output. |

For the original assignments, performance budgets and all four open ADRs,
see the [performance and safety cover](../performance-safety/README.md).

### Original review · 15 December

The five independent reviews and five replies below cover polished 0.13
`f0c6a150` through the [overnight handoff](../architecture/overnight-session-assessment0.gem4cm.md)
`ecaee572` (code `eb54db01`). Read these examples and test counts against
that snapshot.

- **Show me the win:** [run the generated-tree example](review0-syn0.gpt63a.md#what-you-can-use-today).
  Find conflicts across three trees, then read just the contested files.
- **What reached `jw reseed`?** [First adapter check](consumer0.gpt63a.md)
  · `965a2d8a`. JW `d7de022a` exposes both repairs, off by default. A
  workspace tag changed outside the selection; the sharing test passed
  without checking block locations. This updates the earlier adoption picture.
- **Was it green?** [Serial run and controlled rerun](workspace0.gpt63a.md)
  · `9d70ac54`. 309/312 passed at `077`; only one of the three failures
  cleared at `022`. For speed and memory claims use the [measurement audit](outcomes0.gpt63a.md#3-what-the-numbers-buy).

### Compare the reviewers

Read across for what changed after challenge. Read down within A or B
to compare independent answers to the same prompt. Round 1 corrects
several first impressions; the original reports are preserved.

| Lens · reviewer | Round 0 · independent | Round 1 · answer after comparison |
|---|---|---|
| C · Astra high | [Value, examples and costs](outcomes0.gpt63a.md) · `303bd85f` | [Narrows the refresh advice](owner1.gpt63a.md) to an owned subtree; proposes testing actual changes against original permission. |
| B · Astra high | [Caller model and composition failures](architecture0.gpt63a.md) · `82501cc3` | [Which permissions survive a merge?](contracts1.gpt63a.md) A resumed run can stay honest without a format change if it gives up some certainty. |
| B · GLM 5.3 max | [Engine fit and successful controls](architecture0.glm53m.md) · `c45a764c` | [Revises the sharing recommendation](sharing1.glm53m.md): requiring a clone alone is insufficient. Corrects allocation and suite figures. |
| A · Astra high | [Before and after on disk](correctness0.gpt63a.md) · `7352a3ae` | [Separates staged and direct failure](replacement1.gpt63a.md), including what staging cannot protect. |
| A · GLM 5.3 max | [Individual guards and compression trials](correctness0.glm53m.md) · `e8ae7078` | [Retracts the broad safety conclusion](boundaries1.glm53m.md) after reproducing deletion and donor changes. The peer-only removal warning is a preview problem, with no built-in writer. |

The [original brief](#round-0--prompts) and [follow-up questions](#round-1--questions-after-the-join)
below record how the reviews were commissioned.

## Round 0 · prompts

Each dispatch assigns one letter and the corresponding output filename above.
The shared brief plus that letter are the prompt. The parent owns this guide
and the [design index](../index.md).

### Shared brief

Review `diff-dirs` as of **`ecaee572f63da58dd7e8737cbeec86903081d6fb`**
(code tip `eb54db01`). Focus on the delta from polished 0.13 (`f0c6a150`):
RFC2 Waves 1–5, the three hardening changes after `409a8360`, xattrs and
pairwise Btrfs sharing. Reach back into the RFC1 replacement where it explains
or changes your judgment. Separate inherited issues from new ones when known.
The [build handoff](../architecture/overnight-session-assessment0.gem4cm.md)
is an assertion to check. Read the [specification](../../README.md),
[accepted refinements](../architecture/rfc2-acceptance0.gem4ch.md) and relevant
prior arguments, implementation, tests and measurements; trace consequential
claims yourself. Do not read other reviews in this directory during round 0.

Write for the human who helped plan this but woke to a lot of unfamiliar
code. Start with the bottom line in ordinary language and a concrete example.
Rank what matters by consequence. For each material finding show the trigger,
observable outcome, evidence (specific paths and symbols or lines), scope,
confidence and a discriminating check or remedy. Distinguish demonstrated,
inferred, and untested; name what works and what you did not cover. Avoid
padding, a commit recap, or assuming that a green test proves the contract.

Review only. No product changes, tickets, rollback or external actions.
Use focused, non-destructive checks if informative; isolate any scratch
in `.test-agent/overnight-review-<your-output-stem>/` with a README.
Share the checkout, own only your assigned Markdown, no further delegation.
Use OKF including your actual session ID, check with `rkt check --okf FILE`,
and `jj commit -m "..." FILE` explicitly. Return the path, commit, leading
findings, checks and limits. Expect a later question round.

### A · Correctness and failure mechanics

Where might a caller get the wrong answer, lose data, or be told that a change
happened when it didn't? Trace concrete input → decision → actual file effect
→ reported result, including failure. Stress the interactions most likely to
slip through feature-local tests: focused/filtered walk vs. write authority,
collapse or private publication vs. reporting and resume, and opt-in xattr
and sharing evidence vs. actual repairs. Try to falsify the strongest claims
with small examples; prioritize actionable defects over inventories. Explain
the default exposure, any explicit opt-in or platform conditions, and a
regression test for each high-impact finding.

### B · Architectural fit and finesse

Did one engine actually simplify the library? Reconstruct its mental model
from a caller's perspective and trace where decisions, evidence, effects and
reporting live. Judge the build against the accepted design and the broader
cross-tree ambition. Test the boundaries with both a multi-round read-only
question and a writing consumer. Where is policy duplicated, a distinction
lost, or complexity charged to an unrelated caller? Which new public seams
earned their place? Give a reasoned keep/change/defer judgment, the strongest
counterargument, and the smallest useful simplification with its cost.

### C · Delivered value and evidence

What can someone actually do now, and which promises are earned? Teach it
through a concrete tree example, including a second question based on the
first answer, and a practical sync use case. Audit the most consequential
acceptance gates and morning claims against specimens, tests, raw measurement
methods/denominators and actual consumer adoption. Distinguish delivered value
from a plausible future payoff, including costs on the default path. What
should the owner try, trust, defer, or demand evidence for next? Explain where
the numbers or examples could mislead a reasonable reader.

## Round 1 · questions after the join

All five first reviews arrived. The largest apparent disagreement is about
which cases the guards cover: individual requests vs. combined requests,
ordinary files vs. multiple names for one file, and a completed copy vs.
verified sharing. These are the follow-up prompts to the **same** reviewers.

### Shared follow-up

Read the relevant portions of the other round 0 reviews now. Answer only
your questions below in a short new Markdown addendum (aim for 500–900
words, less if enough). Preserve round 0. Give the strongest contrary
evidence, what you now confirm, retract or qualify, and the smallest
decisive regression or decision. Explain it in ordinary language first.
Reuse evidence, with at most a tightly targeted check if necessary; no
workspace suite (the parent owns test reconciliation), no other reviewers'
round 1 files. Same snapshot, review-only, scratch, OKF, check, explicit
commit and return rules as above. Keep additional context modest.

### A · GLM · `boundaries1.glm53m.md`

[Answer · Both reproductions and the peer-only correction](boundaries1.glm53m.md) · `e7d2d8a4`

1. Stress your “could not make the engine lie” conclusion against Astra B §1
   (route + target-only endpoint) and Astra A §2 (cross-linked donor).
   Can you reproduce both independently on disposable trees? Which precise
   guard is present, and how can each case get past it?
2. Reconcile your A6 “delete everything” warning with Astra A §6. Is there
   a reachable built-in **writer** from peer binding, or only a misleading
   preview? Name the actual exposed interface and revise severity.

### A · Astra · `replacement1.gpt63a.md`

[Answer · Which operation preserves the old name?](replacement1.gpt63a.md) · `3589ea53`

1. GLM A reports failed publication keeps the old leaf. Which preparations
   and failures actually preserve the old name (ordinary mirror, staged leaf,
   private root, expansion, collapse)? Which losses break an explicit contract
   and which are permitted but unnecessarily risky?
2. What is the smallest useful change to the default, and what still fails
   after that? Distinguish the value of opening early, staging, and reporting
   partial retirement. Give one acceptance test that rules out a tempting
   incomplete fix. Keep untested cases clearly labeled.

### B · GLM · `sharing1.glm53m.md`

[Answer · Sharing guarantees, renewal and corrected test counts](sharing1.glm53m.md) · `82024f63`

1. Test your keep/simplify recommendation against Astra A §1's known-negative
   no-CoW case, C §3's allocation/type-size correction and your own compressed
   unknowns. Can requiring a reflink policy alone establish “ensure”?
   Give the minimum honest contract for observation, attempt and guarantee.
2. Is deleting unconditional renewal really equivalent for non-sharing users?
   Reassess in light of actual use/semantics and name the smallest safe choice.
   Also clarify which test totals and serial passes you personally established:
   your round 0 suite counts and summary differ. No new suite run.

### B · Astra · `contracts1.gpt63a.md`

[Answer · Permission to write and evidence after a pause](contracts1.gpt63a.md) · `d1dd7f58`

1. GLM B's blocked-route and subtree cases pass. Where exactly should the
   combined endpoint, narrower child under collapse (Astra A §3), and the
   target-only prefix draw the line? Distinguish an explicit requirement
   from a design choice. Give a small rule that permits the working cases.
2. Across reader, writer, snapshot and resume, what is the minimal information
   to retain for honest completion? Could a conservative answer avoid a
   checkpoint format change? Contrast same-policy focus loss with GLM A5's
   changed-policy case. What should be tested first?

### C · Astra · `owner1.gpt63a.md`

[Answer · What to try and which test to fund first](owner1.gpt63a.md) · `992c1148`

1. Given the other reviews, would you still recommend the focused refresh
   from §2? Show a human the useful supported version and the nearest
   counterexample, with a safe way to try the read-side value now.
2. If we keep only one new library-level investment and fund one next
   verification exercise, which and why? Weigh the strongest contrary case,
   the actual JW evidence, and the distinction between a good specimen
   and a general capability. State what would change your advice.
