---
type: ReleaseAssessment
title: "What should diff-dirs 1.0 promise?"
description: "A proposed release boundary, ordered fixes and high-return improvements after the 23 December recheck."
resource: /design/performance-safety/one-oh0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-23" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Assessed the current pair and proposed a sequence; recorded the owner's correction on multi-tree scope and experimental continuation."
  - resource: /design/roadmap/multi-tree-v1-0.gpt63a.md
    revision: 9a0cb360
    title: "Revised release boundary and proposed work, including the real JW cohort test."
  - resource: /design/performance-safety/recheck1.gpt63a.md
    revision: 3ea48655
    title: "Current verification results and new mixed-lane counterexample."
  - resource: /design/performance-safety/assessment0.gpt63a.md
    title: "Prior baseline decision and unresolved scope."
  - resource: /design/performance-safety/README.md
    title: "Performance budgets and implementation discipline."
  - resource: /tree/api/src/lib.rs
    revision: e5412e3f
    title: "Comparison facade exports."
  - resource: /transfer/sync/src/lib.rs
    revision: e5412e3f
    title: "Public synchronization API and exposed execution machinery."
  - resource: /tree/compare/src/model.rs
    title: "Summary and coverage predicates."
  - resource: /app/cli/src/render.rs
    title: "JSONL fields, native path representations and terminal summary."
  - resource: /design/performance-safety/adr-manifest0.gpt63a.md
    title: "Compatible range repair and alternatives for detached observations."
  - resource: /design/performance-safety/adr-continuation0.gpt63a.md
    title: "Durable binding and assessment obligations."
  - resource: /design/performance-safety/adr-receipts0.gpt63a.md
    title: "Shared failure facts and metadata accounting."
  - resource: /design/performance-safety/adr-sharing0.gpt63a.md
    title: "Repair verification, privacy and final guarantees."
---

# What should diff-dirs 1.0 promise?

**Owner direction · 23 December:** [Multi-tree execution is essential for
1.0](../roadmap/multi-tree-v1-0.gpt63a.md). The acceptance case is `jw`
copying a prepared donor into multiple workspaces. Continuation remains
experimental. This supersedes the paired-first scope below; the evidence,
API concerns and enhancement ideas still inform the ticket proposal.

## Earlier assessment

**I would start stabilizing the paired reader now, and keep the full
workspace pre-1.0.** The latest work did finish the old test cleanups and
several useful optimizations. [The recheck](recheck1.gpt63a.md) found
367/367 workspace tests green, 235 stable-Rust product tests passing and
81/81 black-box CLI cases matching the comparison contract. It also
reproduced a successful deletion in the wrong tree after resume. A green
suite and a safe release boundary are different decisions.

## Choose the compatibility boundary first

If I were embedding this for the first time, I'd want three answers:
**What differs? How far did you look? What does “equal” mean?** The
ordinary paired walk already gives a useful, fast answer. Make that
answer easy to obtain and hard to misread.

| Surface | Proposed standing | Promise worth testing for years |
|---|---|---|
| Paired walk, checked/scoped variants, audit, pruning, ordered differences and summary | First 1.0 candidate | Stable order and native names, explicit comparison rule, one-sided directories as units, partial/failed scans never passing for clean. Serial and parallel answers agree. |
| Read-only CLI | Stable behavior alongside the reader | Freeze JSONL records, terminal summary, path encoding and exits 0/1/2. Keep human text evolvable. Document which changes are additive. |
| Ordinary `mirror`/`update`, checked execution and owned-manifest reconciliation | Next candidate after receipt and failure tests | Authorized changes only; typed partial outcomes; no invisible fallback. Direct overwrite remains the cheap default, staging an explicit choice. |
| Programmable multi-tree execution, checkpoints, physical sharing and diagnostics | Keep available on a separately evolving surface | Preserve access for JW and experiments without freezing the current frame layout, callback protocol, cache lifetime or cursor format. |

**This requires a real Rust API boundary.** The [facade](../../tree/api/src/lib.rs#L29-L58)
re-exports walker snapshots, route validation, observations and storage
facts. The [sync crate](../../transfer/sync/src/lib.rs#L13-L47) exports
staging state, fault injection and donor caches. Even the public
[group visit](../../tree/compare/src/walker.rs#L402-L424) now exposes
`take_donor_sharing` and `restore_donor_sharing`. Those are expensive
compatibility promises for an implementation convenience.

Before the next minor boundary, inventory real imports from JW and the
examples. Keep a deliberate facade, direct advanced users to the owning
crates, and keep implementation-only plumbing private where possible.
Check types reachable through signatures and trait bounds, not just names
in `pub use`. A pre-1.0 type re-exported from a stable crate can still
break its users. If narrowing the existing facade would hurt consumers,
prototype a small stable wrapper over the same engine. Reject it if it
needs to copy every record or build a second tree. A feature flag alone
doesn't solve compatibility.

## What to do next, in order

1. **Close wrong-tree and wrong-answer cases.** Bind absolute roots at
   initial admission, reject ambiguous saved roots, and fix literal Unix
   path handling in JW. Until then, start resumable jobs with absolute
   roots. Count stopped paired descents. Gate late donor enrichment on the
   lane's own request. Use the [new mixed-lane case](recheck1.gpt63a.md#new-finding-a-neighbor-changes-which-donor-facts-are-available)
   as a regression. These are correctness fixes irrespective of packaging.
2. **Restore predictable cost.** Land the [ordered-range repair](adr-manifest0.gpt63a.md#the-query-and-its-limit)
   with the old predicates as differential controls. Test admitted width
   and unrelated manifest width independently. Then compare one immutable
   input handle per group with a uniform-group shortcut. The target is
   zero implicit subtree queries for an equal-file reader. Keep the same
   refusal in preview and execution.
3. **Stop losing facts at boundaries.** Share the [failure conversion](adr-receipts0.gpt63a.md#smallest-useful-b)
   between facade and JW, carry tag changes through inspection and actual
   reports, and tie sharing verification to the chosen operation instead
   of the most recent probe. Include a multi-receiver partial failure.
   Fix these independently of deciding what a future cursor contains.
4. **Decide the two optional promises.** Favor a [bound resumable job](adr-continuation0.gpt63a.md#proposed-decision-and-alternatives)
   with forward-only transport and tests at every legal cut. For storage,
   offer [private receiver and verify repairs](adr-sharing0.gpt63a.md#three-promises-worth-separating)
   as independent choices. Say when the target was checked against a cached
   donor map. Reserve “ensure the payload” for complete output coverage.
   Neither optional promise should delay an independently bounded reader.
5. **Rehearse an external release.** Compile the advertised snippets and
   command lines from maintained docs. Remove retired examples and stale
   std-only claims. Run a small external consumer against unpacked artifacts,
   not workspace path dependencies. Decide license, registry intent, minimum
   Rust version and supported OS/feature combinations; separate stable builds
   from nightly `native-dirent`. Add an API-diff check, fix the [artifact
   and documentation issues](recheck1.gpt63a.md#distribution-rehearsal),
   and have JW adopt a pinned candidate before choosing a version.

## Additions that would earn their place

**1. An opt-in exact comparison on the simple walk and CLI.** This is my
first feature choice. Show a pair with the same length and timestamp but
different bytes. The default should remain fast and report clean under
the stat rule. `--check bytes` should find the change. Route it through
the [existing recipe](../../tree/inspect/src/recipe.rs#L50-L90), expose the
selected rule in the summary, and treat unavailable or unresolved evidence
as an incomplete answer. The current [walk adapter](../../tree/compare/src/walk.rs#L193-L221)
hardcodes stat comparison and [only handles equal and different](../../tree/compare/src/walk.rs#L386-L418).
Switching the recipe alone could hide an inconclusive comparison.

**2. A cheap “why isn't this clean?” answer.** Today callers must interpret
[several counters and flags](../../tree/compare/src/model.rs#L22-L86).
Offer a borrowed explanation over the existing summary: exhausted, scoped,
explicitly pruned, stopped, unsupported, unresolved, failed or different.
Let multiple reasons coexist. Make it available in JSONL so scripts can
tell a known difference from missing evidence. No new path history or
per-entry allocation.

**3. A counts-only summary for streaming consumers.** Keep the current
path-rich default. A caller already consuming each record may only need
coverage and totals; retaining every changed ancestor can dominate the
memory of a highly divergent walk. Prototype a counts-only result that
retains the same coverage reasons, and measure peak live bytes against
the full result on widely scattered changes. Don't add a mode if the
retained history isn't material.

**4. A permanent contract corpus.** Start with the 81 paired cases and
the small review counterexamples. Run the same inputs through sequential,
pooled, combined-lane and standalone views where their contracts overlap.
Vary lane order, optional evidence, pause points and native names. Assert
that adding a neighbor never changes another lane's answer; pausing never
strengthens an answer; and preview and execution never exceed original
authority. Check disk state independently. This catches problems that
adding more tests beside individual features has repeatedly missed.

I'd fund the corpus and the exact comparison first. I'd defer new traversal
engines, persistent filesystem caches, generic reporting frameworks and
deeper Btrfs work until a named consumer demonstrates the payoff. The
release criterion is a small set of reliable behaviors, not a longer list
of options.
