---
type: Proposal
title: Build storage resolution as one capability, delivered in useful checkpoints
description: A decision-oriented pitch joining exact backing comparison, compact layout fingerprints and authorized verify-and-merge, with benefits, complexity, delivery outcomes and a smaller human decision burden.
resource: /design/observation/storage-resolution-pitch0.gpt6ax.md
status: superseded-after-human-correction
generated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human reiterates that FIDEDUPERANGE and deduplication were a misunderstanding, not a future option
  - resource: "opencode://ses_e61a523a6ffef0z5ECCK5z73dC"
    title: Initial pitch and subsequent human rejection of its mutation-oriented goal; replaced by composable equality checks with transient layout hashes
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Corrected successor following the human's explicit equality-only direction
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Session assessment, alternatives and delivered enumeration-exposure correction
  - resource: /design/observation/interface-map0.glm53max.md
    title: Five-case integration map for exact backing observation and its implementation questions
  - resource: /design/observation/early-views0.gpt61th.md
    title: Delivered API0.11 hint exposure, optional-value decision and verification receipts
  - resource: /design/observation/fact-execution1.glm53max.md
    title: Broader first-class correspondence, hashing and fan-out effect recommendation
  - resource: /design/observation/fact-execution1.gpt61th.md
    title: Independent broader-capability proposal and distinction between checks and effects
  - resource: /design/observation/extent-hashes0.gpt6am.md
    title: Canonical layout fingerprints, exact versus probabilistic contracts and proposed hash choices
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Original owner map, relation-aware fixtures, cost distinctions and operation questions
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Conservative backing-proof semantics, compressed/inline limits and snapshot-scope restriction
  - resource: /design/performance/phase-counters-implementation0.glm53max.md
    title: Delivered diagnostic boundaries and their declared coverage limits
  - resource: /support/filesystem/README.md
    title: Existing loop correctness rig and distinction between real execution and capability skips
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/refresh0.sol61h.md"
    title: Accepted seeded stat refresh, native executable correction and application result contracts
verification:
  method: Reviewed the named designs and implementation accounts against the session's current-code review; checked checkout history and production extent-symbol absence; explicit Markdown, link and provenance checks
  scope: Recommendation and delivery pitch only; no backend implementation, new kernel verification, filesystem experiment or performance measurement
---

# The pitch

> **Scope correction, 2026-11-06:** There is no intent to perform deduplication;
> `FIDEDUPERANGE` was a misunderstanding, not a deferred authorization decision.
> All verify-and-merge recommendations below are historical and rejected.

**Superseded after human correction.** The scope below was wrong for this request:
the human wanted composable equality checks, integrated FIEMAP facts and short-lived
layout hashes, not deduplication effects or long-lived fingerprint retention.
Read the [corrected equality-checks pitch](equality-checks-pitch0.gpt6ax.md).
The original recommendation below is preserved as rejected reasoning, not current
scope or an implementation commission (pre-correction commit `7c1821b2`).

**Build one storage-resolution capability with three useful tools: inspect exact
backing correspondence, retain compact layout fingerprints, and verify-and-merge
authorized receivers. Deliver it through working checkpoints in the existing
diff-dirs engine.**

The payoff is choice with an honest cost: applications can ask what is already
true, hold only the evidence they need, or establish sharing when authorized.
One prepared source can serve several receivers. Each result says what was
actually checked or changed.

**Recommended next commission:** start implementation with bounded observation
and exact comparison, shaping their normalized-layout representation for
fingerprints from the start. Keep verify-and-merge in the intended product and
give it its own effect checkpoint. Engineers choose reasonable internal defaults;
the human decides material changes to the outcome or permitted effects.

This is a proposed direction. Writing this pitch does not commission the build.

## What we are buying

Imagine a prepared donor and several receiving workspaces or Btrfs snapshots.
One already shares the donor's backing, another has independently allocated equal
bytes, a third differs, and another uses a representation the checker cannot
interpret. A useful system distinguishes those situations and applies the chosen
policy without rediscovering the source independently for every receiver.

| Tool | Question or job | Useful return |
| --- | --- | --- |
| **Exact backing comparison** | Do corresponding file ranges refer to the same backing storage? | Supported matching/nonmatching result, or an explicit reason the relation could not be established. |
| **Held layout fingerprint** | Can we compare and retain a compact representation of that layout? | A small digest with its profile and observation binding; usable as a filter or an explicitly probabilistic answer. |
| **Verify-and-merge** | Will the kernel compare these authorized ranges and make equal data shared? | Per-receiver operational results, including completed ranges and partial failures. |

These are selectable tools, not a mandatory ladder. A caller can choose exact
comparison without hashing, or authorized dedupe without first acquiring maps
that will not help its decision. An exact report and a probabilistic report must
remain distinguishable.

**Layout is not content.** Independently written equal bytes can have different
layouts and fingerprints. Layout mismatch must not exclude such files from an
explicitly requested dedupe operation. Corresponding paths can supply the pairs
to attempt; discovery of arbitrary content duplicates is a different problem.

## Where the session has already paid down the work

**#background — available foundation.** Demand-driven metadata acquisition,
parent-to-child policy context, source reuse, ordinary and listed inspection,
selected execution, continuation, stat refresh and phase diagnostics exist.
They supply the framework this build extends.

**#iterative — finished in this session.** Original enumeration type/inode hints
now reach shape, comparison, selection, declared and prepared views. Terra's
[implementation account](early-views0.gpt61th.md) records the tests and JW adoption
(`9441a89e`, receiving pins `7ef915b0`). No additional observation I/O or global
capture switch was needed. The additional per-side value has a real footprint;
no measured memory or speed improvement is claimed.

**#net-new — the remaining implementation.** Production extent acquisition,
map comparison, held layout fingerprints and dedupe effects remain to be built.
The interface map and broader proposals are design evidence, not backend receipts.
The loop rig provides setup and cleanup, not completed sharing-relation tests.

The session's Rekon writing and presentation practices are also delivered. They
help explain the work; they are not prerequisites or additional build obligations.

## Benefit, cost and complexity

These are relative engineering judgments, not time estimates or performance
predictions. The implementation should measure acquisition work, retained memory,
supported coverage, inode churn and latency separately.

| Investment | Build complexity and main source of difficulty | Expected benefit | Cost or uncertainty to expose |
| --- | --- | --- | --- |
| Bounded reader + exact comparison | **Medium–high:** identity, pagination, representations, two inspection schedules | A real check against a specific counterpart; potential proof-qualified retention | FIEMAP/backreference work, possible writeback, map memory; compressed/inline coverage gap |
| Layout fingerprints | **Medium after the reader:** canonical encoding, interpretation, lifetime | Smaller retained evidence and inexpensive repeated comparisons | Initial mapping still required; exact verification may retain or reacquire maps; collision contract for hash-only answers |
| Authorized verify-and-merge | **High:** in-place effects, range completion and partial failures | Establish sharing while preserving eligible receiver inodes | Kernel data comparison and remapping; no assumed already-shared fast path |
| Multi-receiver batching | **Additional medium–high:** one physical call must yield independent lane outcomes | Amortize call/setup overhead across receivers | Per-receiver comparison work remains; grouping is not atomicity |
| Application integration | **Medium:** intent, result reporting and native acceptance | Turn evidence/effects into useful refresh choices | Changed defaults or weaker guarantees require explicit selection |

The strongest near-term return is **a useful new question the application can
answer**, followed by reduced evidence retention and better selected actions.
A speedup is a hypothesis, not the justification for every piece. Preserving
inodes can be valuable even if a stronger check takes longer.

## One destination, four delivery checkpoints

### 1. A working backing check

Deliver the bounded Linux reader and pure normalized interval comparator, both
directly usable and exercised through ordinary enumeration and exact listed
lookup. A single post-metadata acquisition stage avoids map work when cheap facts
already settle eligibility. Stat-only selections perform no extent acquisition.

**What comes back:** demonstrated matches, mismatches, unsupported representations
and original acquisition failures on small owned fixtures; real Btrfs snapshot
scope tested; bounded-resource and restored-unstarted evidence tests. The
[five-case interface map](interface-map0.glm53max.md#cases) is the implementation
starting point.

The intended snapshot scope includes different subvolumes in the same live Btrfs
filesystem. Identity verification is engineering work, not an assertion that
matching UUIDs or inode numbers suffice. If that scope cannot be met, return the
specific limitation and the narrower working capability for a product decision.

Define one normalized-layout stream usable by both comparison and hashing. Keep
map, digest and combined needs explicit so another consumer does not require a
second independently designed reader.

### 2. Compact evidence that earns its place

Deliver digest-only and map-plus-digest acquisition over the same canonical
stream. Retain evidence within a stated live scope, with measured accounting for
the digest, its binding and any shared storage—not just the hash's byte width.

**What comes back:** exact-versus-fingerprint results and retained-capacity/work
comparisons on small wide and source-to-many fixtures. Explain the cost when
nearly every fingerprint matches: filtering can add work in that population.

Use the [hash study](extent-hashes0.gpt6am.md) as the initial algorithm recommendation,
not a measured ranking. For exact answers, a matching fingerprint requires actual
interval verification: retain/replay the needed intervals or explicitly reacquire
them under renewed validity. Hash-only acceptance is a separately named
probabilistic contract, not something smuggled into exact equality.

### 3. Authorized verify-and-merge

Deliver a sync-owned effect with explicit receiver/range authority and per-target
results. Start with a single-destination invocation if it gives a coherent tested
checkpoint, using the same receipt vocabulary intended for fan-out. Then group
compatible receiver work through the existing application barrier.

**What comes back:** actual successful sharing operations, byte differences,
capability rejection, partial failures, truthful coverage and independent receiver
outcomes. Capability rules belong to the effect itself: FIEMAP's unsupported
representations must not automatically forbid an independently supported dedupe.

Kernel comparison rechecks data, but does not eliminate object-binding, authority
or result-accounting obligations. Any clone fallback is a separately selected
branch. Fresh mapping evidence must be invalidated where effects can change it.

### 4. Opt-in application benefit

Compose the capabilities into explicit JW/library operation profiles: inspect,
retain when the selected evidence suffices, or perform authorized sharing work.
Preserve the distinction between stat-retained, backing-qualified, deduped-in-place
and newly installed outcomes. Existing native executable conformance and complete
manifest satisfaction remain actual application obligations.

**What comes back:** an end-to-end account showing supported coverage, evidence
cost, actual effects and inode churn alongside latency, at a declared common
postcondition. A fixture must reproduce sharing relations as well as bytes;
reflinking every reset from one seed is not an independent-copy control.

These checkpoints expose value and limitations early. They are not four new
research commissions, nor an excuse to make the later tools permanent footnotes.

## Decisions the builder should carry

The earlier menu overburdened the human with implementation details. The following
are proposed starting positions, with escalation only for consequential changes.

| Topic | Recommended starting position |
| --- | --- |
| Snapshot support | Target same-live-filesystem cross-subvolume counterparts; demonstrate identity handling and report concrete limitations. |
| Provider API | Public direct-use observation/check functions plus a narrow replaceable reader boundary. Public arbitrary provider registration follows a real external consumer need. |
| Writeback | An explicitly selected synchronized backing check can flush. Ordinary preview does not silently perform that check; its requested behavior must be visible. |
| `SHARED` flag | Resolve against the intended predicate and kernel evidence. Pairwise addresses identify the counterpart. If an exact profile requires the flag while layout fingerprints omit it, make that semantic difference explicit. |
| Resource numbers | Pick bounded configurable defaults; charge active and retained storage, report exhaustion and avoid blocking pool workers on resource permits. Numeric tuning is engineering work. |
| Effect authorization | Keep mutation and fallback choices explicit at the operation boundary. Adding an observer does not itself authorize them. |

The builder also owns reconciling draft inconsistencies: cache/arena ownership,
race handling, diagnostic outcome domains, and whether exact fingerprint
verification retains or reacquires maps. The current map is plausible design,
not proof that those details are finished. Pre-1.0 interfaces can change toward
the coherent destination; actual receiving code should be updated together.

## What could change this recommendation?

- **Too little useful coverage.** Compressed/inline files may dominate. Check
  representation and answer coverage early. Hashing cannot repair an unsound
  mapping interpretation. Reconsider the observation profile or emphasize the
  independently useful effect if exact checks rarely answer the real workload.
- **Retention savings do not materialize.** Binding overhead, tiny maps, or
  near-universal hash matches may erase the expected win. Keep direct comparison
  as a selectable path and revise the fingerprint default from actual evidence.
- **Freshness is too expensive or unavailable.** Caller quiescence is a premise;
  pre/post stamps are not an atomic fence. Longer-lived caching needs a real
  validity mechanism. A smaller live-scope capability is preferable to stale
  evidence presented as current truth.
- **Effects cost more than their benefit.** Compare dedupe, retention and required
  clone at a stated outcome. Keep storage sharing, inode preservation and latency
  as separate acceptance axes. A negative timing result need not reject the other
  benefits, but it must change any speed claim.

Confidence is high in the existing component fit and delivered hints. Useful
coverage, end-to-end cost and cross-subvolume implementation still need runtime
evidence. Real fixture execution must be distinguished from the loop rig's
explicit capability skips.

## Why this path

A stand-alone exact checker is the smallest product, but risks under-serving the
recorded goal of compact retained evidence and useful source-to-many operations.
A whole provider/orchestration framework asks for a large investment before the
actual observation and effect have earned it.

**My lean is the integrated destination with bounded working deliveries.** It
spends architecture effort where the three tools genuinely share acquisition,
normalization, identity and result handling. A general provider registry, Kubeless
adapter, further dirent tuning and occupancy diagnostics can progress separately;
they do not determine whether this capability can work.

The requested decision can therefore be short:

> Build toward integrated backing comparison, layout fingerprints and
> verify-and-merge. Start with working observation and exact comparison, choose
> reasonable engineering defaults, and return demonstrated limitations or
> consequential product choices rather than a list of tunables.

## Reading map

- **[Backing integration assessment](backing-integration0.sol61h.md):** origin of
  this session's recommendations and the correction crediting existing hint work.
- **[L1 interface map](interface-map0.glm53max.md):** five concrete implementation
  traces. This pitch broadens the delivery destination beyond its check-only scope.
- **Forward-build proposals: [G](fact-execution1.glm53max.md) and
  [Terra](fact-execution1.gpt61th.md):** first-class fingerprints and fan-out effects;
  the broader intent this pitch preserves through staged implementation.
- **[Fingerprint recommendation](extent-hashes0.gpt6am.md):** canonical encoding,
  algorithm choices and exact/probabilistic tradeoffs; not a benchmark result.
- **[Delivered early views](early-views0.gpt61th.md):** completed work and receipts.
  **[Loop rig](/support/filesystem/README.md)** and
  **[phase diagnostics](/design/performance/phase-counters-implementation0.glm53max.md)**
  are existing verification/measurement tools with explicit coverage limits.
