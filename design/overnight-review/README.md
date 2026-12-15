---
type: ReviewGuide
title: "Morning review: what can we rely on after the diff-dirs rebuild?"
description: "Reading guide, independent reviewer prompts, and comparison process for the 0.13 cutover, RFC2 and overnight build."
resource: /design/overnight-review/README.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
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

# Morning review · 15 December 2026

The build replaced the engines that walk trees and change files. It then added
ways to ask questions across many trees, hardened the new engine and gave it
two optional jobs: comparing extra file attributes and checking whether two
files share disk storage. **Which parts should we rely on, and why?**

## Reading guide

Start with C for the user's view. Read B for the shape of the library, A for
specific failure cases. The two readers of A and B have identical questions;
read them side by side. Their agreement is useful only to the extent that
the evidence holds up.

| Lens | Astra high | GLM 5.3 max |
| --- | --- | --- |
| C · What did we gain? | [Astra · examples](outcomes0.gpt63a.md#2-what-i-would-use-today) · [measurements](outcomes0.gpt63a.md#3-what-the-numbers-buy) · [adoption](outcomes0.gpt63a.md#4-who-benefits-yet) · `303bd85f` | — |
| B · Does it fit together? | [Astra · caller model and public-API experiments](architecture0.gpt63a.md#what-a-caller-now-has-to-understand) · `82501cc3` | [GLM · engine map and boundary experiments](architecture0.glm53m.md#boundary-tests-i-ran-and-what-they-showed) · `c45a764c` |
| A · Can it go wrong? | [Astra · before/after filesystem experiments](correctness0.gpt63a.md) · `7352a3ae` | [GLM · compression, policy and test conditions](correctness0.glm53m.md) · [checks](correctness0.glm53m.md#checks-performed) · `e8ae7078` |

For the conflicting test counts, see the [parent's serial run and controlled rerun](workspace0.gpt63a.md).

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
