---
type: Proposal
title: Composable equality checks over shared, demand-driven facts
description: Application-selected preliminary checks, integrated FIEMAP observations and short-lived normalized-layout hashes comparing eligible counterparts against a canonical source.
resource: /design/observation/equality-checks-pitch0.gpt6ax.md
status: proposed-under-corrected-scope
generated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human reiterates that FIDEDUPERANGE was a misunderstanding and there is no intent to deduplicate
  - resource: "opencode://ses_e61a523a6ffef0z5ECCK5z73dC"
    title: Human rejects the mutation-oriented pitch and clarifies composable equality checks, preliminary filtering, integrated FIEMAP facts and transient source-to-counterpart hashes
  - resource: /design/observation/storage-resolution-pitch0.gpt6ax.md
    title: Rejected predecessor preserved for the scope correction; its broader mutation goal is not this commission
  - resource: /tree/inspect/src/comparison.rs
    title: Existing application-implemented Comparator, semantic identity, stat checks and comparison results
  - resource: /tree/inspect/src/acquire.rs
    title: Shared concrete fact vocabulary, masked demand and original early facts
  - resource: /tree/inspect/src/policy.rs
    title: Existing application policy stages and inherited context
  - resource: /design/observation/early-views0.gpt61th.md
    title: Delivered enumeration-hint exposure across inspection views
  - resource: /design/observation/interface-map0.glm53max.md
    title: Reusable acquisition-stage and ordinary/listed integration analysis, not authority for its deferred operation work
  - resource: /design/observation/extent-hashes0.gpt6am.md
    title: Canonical extent-range hashing and named probabilistic versus direct-verification checks
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Prior component assessment and distinction between hints, acquired data and policy
  - resource: /design/performance/phase-counters-implementation0.glm53max.md
    title: Existing instrumentation for actual acquisition and comparison work
verification:
  method: Current comparator and acquisition interfaces re-read; checked against the named designs and explicit human scope correction; Markdown, link and provenance checks
  scope: Corrected pitch only; no new backend implementation, measurement or kernel verification
---

# The pitch: let applications choose how to test equality

> **Clarification, 2026-11-06:** This is comparison-only work. There is no
> intent to perform deduplication; `FIDEDUPERANGE` entered earlier designs by
> misunderstanding, not as a deferred effect or future option.

**Give applications composable checks over one integrated fact model. Start with
cheap available information, acquire expensive information only for candidates
that need it, and compare short-lived layout hashes against the canonical source.**

The application chooses the policy engine, checks and what constitutes a
sufficient match. The library supplies common observations, efficient acquisition
and reusable comparison mechanisms. FIEMAP and its derived hashes belong beside
the existing enumeration, metadata and link facts.

This replaces the [previous pitch](storage-resolution-pitch0.gpt6ax.md), whose
verify-and-merge direction was rejected. `FIDEDUPERANGE` enacts deduplication;
the requested product here is new ways to **test equality**.

## The useful operation

One canonical source file is the reference for corresponding files in other
trees. An illustrative application-selected recipe is:

```text
For each counterpart:
    inspect available directory-entry hints
        -> reject an incompatible candidate, or resolve unknown kind if needed
    obtain metadata if this recipe needs it
        -> check size; optionally check mtime or other selected fields
    if the preliminary checks pass and stronger checking is wanted:
        prepare the canonical source's layout digest once for this active group
        acquire the counterpart's FIEMAP ranges
        normalize and hash them incrementally
        compare its digest with the canonical source's digest
        return the result; release counterpart scratch
Release source scratch/digest when the active comparison group finishes.
```

If no counterpart survives the preliminary checks, neither source nor counterpart
needs FIEMAP. If the application selected a stat-only check, it stops at that
answer. A source can be both a canonical reference and an ordinary file; the
library need not invent a persistent canonical-file catalog.

The source and counterpart use the same normalization and hash profile. The
"shortcode" is the compact digest of those normalized ranges. The caller may
keep the canonical map if another selected check actually needs it; the normal
digest path can discard ranges as they are folded into the hash.

## Application control is the feature

These are examples of recipes, not a global mandatory sequence:

| Application choice | Preliminary checks | Final answer |
| --- | --- | --- |
| Existing quick metadata comparison | Kind and selected size/mtime/mode checks | Equality under the selected metadata heuristic |
| Layout-hash comparison | Compatible kinds, equal size, optional additional metadata checks | Equality under a named normalized-layout hash profile |
| Direct layout comparison | Compatible kinds and selected cheap rejection tests | Corresponding-range equality from the normalized maps |
| Application-defined policy | Checks chosen from its own context and supplied facts | The application's declared predicate and result handling |

The app can select different recipes for different regions or kinds through its
policy/context. A directory's child context already carries such decisions;
physical facts still describe each individual source/target entry.

**A preliminary test is part of a chosen predicate, not a universal law.** Different
mtimes need not mean different backing or bytes; mtime is a gate only when the
application selects that meaning. Inode hints can inform an identity-aware check,
but equal inode numbers are not a general requirement for equal files across
trees. Unknown hints mean more information may be needed, not an automatic mismatch.

This is a real application-facing composition surface. A private injectable
reader for tests is useful underneath it, but does not substitute for letting
applications supply policies and checks. Ordinary Rust implementations of the
existing `Policy` and `Comparator` contracts are the starting point.

## One fact model, with explicit demand

| Information | Availability and acquisition | Use |
| --- | --- | --- |
| Original type/inode hints | Already captured where available; later-stage exposure is delivered | Cheap admission and routing without hidden queries |
| Resolved kind and metadata | Explicitly acquired as needed, with existing reuse | Shape, size, optional mtime/mode and identity checks |
| Literal link text | Requested for applicable symlink checks | Existing literal-link equality |
| FIEMAP ranges | New bounded acquisition, requested after preliminary checks | Normalized backing-layout comparison or hash input |
| Layout digest | Derived from the same normalized range stream | Compact source-to-counterpart comparison |

The expensive stage must accept the requirements of the selected checks and
policy, combine compatible requests, and expose the appropriate facts to each
consumer. Requesting a map and a digest should share a reader/normalizer. Requesting
only a digest should not force retention of the full map. Stat-only recipes should
pay for neither. Size and mtime generally arrive in the same metadata acquisition;
selecting fewer expressions does not automatically save another stat syscall.

Observation stays in `tree/observe`; `tree/inspect` schedules requested acquisition
and evaluates supplied facts. Both ordinary enumeration and exact listed lookup
use this mechanism. Exact lookup does not gain a directory scan merely to obtain
dirent hints. The existing traversal continues to own recursion.

**The substantive extension is staged demand:** the selected recipe can examine
cheap facts before asking for FIEMAP or a digest. Checks and accessors remain pure;
the acquisition layer performs the requested I/O. Use a finite explicit sequence
for these recipes rather than hiding probes inside comparison callbacks.

## Short-lived comparison state, not a cache project

Keep only what the active checks consume:

- Reuse the canonical source's compatible digest across current counterparts.
  Prepare it lazily when the first eligible counterpart needs it.
- Stream each counterpart's supported ranges through normalization and hashing;
  discard the pages and normalized runs when consumed. Retain a full map only
  for a selected direct-comparison consumer.
- Release the counterpart's comparison state on completion and the source's
  reference state when its active group finishes. Bound concurrent page buffers,
  descriptors and any requested full maps.
- If the surrounding inspection API retains results until batch publication,
  keep that result/envelope compact. Returning a comparison does not require
  pinning every map that produced it.

There is still a stability assumption during comparison. Short lifetimes reduce
the reuse problem; they do not make two mutable files atomically observable.
This proposal does not need cross-call fingerprint retention or a global
invalidation service to deliver its intended use.

## Hashes are an actual selectable check

Normalize ranges so differences in FIEMAP page boundaries or extent splitting
do not change the fingerprint of the same supported layout. Include the intended
file length and holes, and compare only within the same address domain and
semantic profile. The existing [hash design](extent-hashes0.gpt6am.md) supplies
the concrete foundation and recommends XXH3-128 as an initial candidate.

An application selecting hash equality can use the digest result directly under
that named probabilistic contract. **Exact map comparison is not a compulsory
second pass.** It is another selectable check for applications that want it.

A layout digest answers a layout question. Different layouts may contain equal
bytes. Likewise, compressed/inline mappings lacking the required address meaning
cannot become valid layout hashes by hashing their raw records. Return unavailable
or unsupported evidence through the common result vocabulary; let the application's
selected recipe decide whether another equality check is appropriate. Real I/O
failures retain their causes rather than masquerading as mismatch.

## Benefit and cost

The principal gain is **cheap rejection before expensive acquisition**, followed
by a compact comparison against a source result shared across eligible peers.
Hashing compresses comparison state; it does not eliminate the first FIEMAP query.

| Work | Complexity | Benefit | What to verify |
| --- | --- | --- | --- |
| Existing hints and stat checks | Delivered foundation | Fast preliminary decisions | Original hints and explicit unknowns remain available |
| Staged, app-selected check composition | Medium interface work | Choose which checks run and what they request | Rejection/omission skips later work; policy choice is reflected in results |
| FIEMAP integrated as another fact family | Medium–high backend work | New layout-based equality checks | Correct scope, ranges, unsupported cases and actual acquisition counts |
| Incremental layout hashing | Medium on the same reader | Small transient state and source-to-many reuse | Normalization independence, matching profiles, prompt release and hash-path outcomes |

These are relative judgments, not time estimates. Actual gain depends on how many
candidates the cheap tests reject, supported representations, fragmentation and
how many counterparts share the canonical reference. Measure those conditions
rather than promising a general speedup.

## A focused implementation path

1. **Make the recipe/data flow concrete in the existing interfaces.** Show an app
   choosing stat-only, preliminary checks followed by layout hash, and direct
   layout comparison. Use the same fact views and scheduling for enumerated and
   exact-lookup inputs. Prove preliminary rejection suppresses expensive requests.
2. **Build the bounded reader, canonicalizer and hash path together.** The primary
   demonstration compares eligible counterparts' short digests with the canonical
   source's digest. Direct-map comparison remains available through the same
   normalization. Demonstrate lazy source acquisition and short scratch lifetimes.
3. **Demonstrate app composition and actual work saved.** Exercise different
   preliminary policies, source-to-many reuse, unsupported results and I/O failures.
   Count avoided/accomplished queries, reached checks and peak live state. Use the
   existing diagnostics and small relation-correct fixtures.

Success is an application choosing its equality policy and receiving its result,
with expensive data requested only when that policy needs it. Engineers own the
reader mechanics, bounded resources and source-scope validation; the application
owns the selected predicate and interpretation of its answer.

## Direction and evidence

The [hint delivery](early-views0.gpt61th.md) is implemented. The
[interface map](interface-map0.glm53max.md) contributes both inspection schedules
and the additional acquisition stage. The [hash study](extent-hashes0.gpt6am.md)
contributes normalization and interchangeable comparison contracts. Read them
under this corrected goal: **composable equality checks, integrated facts and
short-lived source-to-counterpart comparison state**.

The superseded pitch is preserved at commit `7c1821b2`. The human's correction
removes its mutation-oriented destination and long-retention emphasis; neither
is an implied follow-up stage of this proposal. This document revises the pitch,
not production code.
