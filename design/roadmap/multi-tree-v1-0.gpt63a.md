---
type: TicketProposal
title: "1.0 — One donor, many workspaces"
description: "Proposed release epic and provider, consumer and evidence tickets for reliable multi-tree execution, with experimental continuation kept separate."
resource: /design/roadmap/multi-tree-v1-0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-23" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Owner set multi-tree JW execution as essential, continuation as experimental and the host as I/O-contended. Checked both Beads inventories and proposed this cut."
  - resource: /design/performance-safety/one-oh0.gpt63a.md
    title: "Earlier paired-first recommendation, superseded on scope; enhancement candidates."
  - resource: /design/performance-safety/recheck1.gpt63a.md
    revision: 3ea48655
    title: "Current provider/consumer evidence, mixed-lane discrepancy and distribution checks."
  - resource: /design/performance-safety/recheck0.gpt63a.md
    title: "Reproduction details for JW selection, failure projection and manifest work."
  - resource: /doc/consumer/jj-waltz.md
    title: "Native ownership, ordinary transfer and consumer responsibilities."
  - resource: /transfer/sync/tests/streaming_sync.rs
    revision: e5412e3ff1705ee3d9f62dd7762f7bf62c779b71
    title: "Existing lane permutation, failure, focused traversal and shared-source controls."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 3896ddd314ee53b9da1f0e54854fddaf11bc64d5
    title: "JW's ordinary cohort, source reuse, soft fail-fast and preview paths."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/tests/command.rs"
    revision: 3896ddd3
    title: "Existing mixed two-receiver and distinct native ownership fixtures."
---

# 1.0 — One donor, many workspaces

**The release test is a real workspace copy.** Give `jw` one prepared
donor and several receivers with different starting contents. Each must get
the result its own policy calls for. Inspect the donor once where work can
be shared. If one receiver fails, tell the operator which workspaces are
usable, which changed partially and which never started.

The owner's direction supersedes the [paired-first release proposal](../performance-safety/one-oh0.gpt63a.md).
Paired comparison remains the simplest entry point and an essential control.
The **programmable in-process multi-tree writer**, including the interfaces
JW needs to use it, is a 1.0 requirement. Durable continuation is experimental.
Ordinary CoW copying via required reflinks is core; proving physical block
sharing for every retained file is a separate, optional capability.

## Tracking proposal

**One new epic: `diffdir-tree-v1` — Qualify multi-tree workspace copying for 1.0.**
Parent: existing `diffdir-tree`. Close on a pinned provider/JW pair passing
the release scenario below, a bounded public API, and a reproducible
consumer build. Keep the two implementation efforts in their native trackers:

| Existing work anchor | Responsibility |
|---|---|
| `diffdir-tree-coordinated` | Generic traversal, selection, execution, per-receiver accounting and work sharing. Its wider historical continuation scope need not close for 1.0. |
| `jjwaltz-reseed-coordinated` | Workspace selection, native adoption, command output and the real receiving proof. |
| `diffdir-tree-evidence` | Shared fixtures and checks that survive implementation changes. |

All IDs below are **proposed**, unless marked existing. Use parent-child
links for ownership and blocking edges for actual prerequisites within a
tracker. Cross-repo handoffs name the other ticket and exact commit pair.
Keep the closed predecessor tickets as history. P0 means start first;
P1 means required for this release scope; P2 means a candidate enhancement.

## The release scenario

Start with two receivers and a shared ignored payload. A has a changed
file and an unselected local sibling. B lacks an entire selected subtree
and has an obsolete tracked leaf. Reverse their order. Add C with a
different exclusion and, in a separate run, an obstructed path.

- Compare each successful result with a fresh single-receiver run **and**
  an independently written expected tree. Check names, bytes, literal
  symlink text, modes, timestamps, tracked ownership, target isolation
  and donor preservation. A clean repeat performs no payload writes.
- Exercise multi-workspace `jw add` and in-place `jw reseed`, including
  `--dry-run --inspect` where supported. Check each workspace's native
  identity and adoption separately from ordinary payload completion.
- For independent lanes, failure in C must not poison A or B. Under JW's
  soft fail-fast policy, assert the allowed committed prefix and explicit
  abandonment instead of insisting that execution order cannot matter.
  Include a shared donor failure and an error *after* a successful publish.
- Compare **one joined walk** with N independent walks. Count source
  listings and demanded facts per directory and observation epoch. Shared
  reads must not multiply with identical receivers. Charge receiver work,
  per-target installs, retries and fresh verification separately.

Build on the [existing permutation test](../../transfer/sync/tests/streaming_sync.rs#L1703),
[listed refusal control](../../transfer/sync/tests/listed.rs#L1051),
[JW mixed N2 test](file:///home/rektide/src/jj-waltz/refill/engine/tests/command.rs#L722)
and [native reversal test](file:///home/rektide/src/jj-waltz/refill/engine/tests/command.rs#L1252).
The missing piece is the same acceptance story across these boundaries.

## Start first

| Proposed ticket | Done when |
|---|---|
| **P0 `diffdir-tree-coordinated-lane-masks`** · Keep late enrichment lane-local | A target-only lane cannot obtain a donor link, metadata or tags merely because another lane joined. Check both orders, warm and cold cells, physical and declared requests, and a positive paired control. [Witness](../performance-safety/recheck1.gpt63a.md#new-finding-a-neighbor-changes-which-donor-facts-are-available) |
| **P0 `jjwaltz-reseed-coordinated-literal-paths`** · Preserve Unix ignore-file identity | Embedded and CLI reads agree with independently expected roots for `a\b` versus `a/b`, including when only one exists. Verify preview, actual add/reseed selection and untouched excluded names. [Witness](../performance-safety/recheck0.gpt63a.md#1-a-faster-reader-selected-an-extra-directory) |
| **P0 `diffdir-tree-coordinated-coverage`** · Never certify an unvisited paired subtree | Reader and writer record stopped paired descent, distinguish deliberate exclusion from abandoning required work, and agree on coverage in live and terminal reports. The unanswered `docs/local` case cannot be clean. [Witness](../performance-safety/adr-continuation0.gpt63a.md#which-question-does-the-report-answer) |
| **P1 `diffdir-tree-evidence-cohort`** · Make the release scenario executable | Commit the small independent expectations, paired controls and reusable receiver permutations first. Run sequential and pooled execution, count work and preserve minimal failing fixtures. Include the [81 paired cases](../performance-safety/recheck1.gpt63a.md#what-passed) as a separate control. |

Run these in parallel. Each fix owns its own regression. The corpus owns
cross-path equivalence; it needn't wait for every defect to be repaired.

## Complete the provider and consumer contract

| Proposed ticket | Done when |
|---|---|
| **P1 `diffdir-tree-coordinated-manifest-cost`** · Bound focus and collapse queries | Differential checks match the old authority predicates. Count queries, seeks and rows while varying admitted names, unrelated overrides and nested routes separately. No whole-map scan per unrelated name; preview and write still reject every prohibited collapse. Start with ordered ranges. [Design alternatives](../performance-safety/adr-manifest0.gpt63a.md) |
| **P1 `diffdir-tree-coordinated-receipts`** · Preserve physical outcomes once | One provider conversion covers donor/target path, typed cause, disposition, secondary errors and planned vs visible work. Preserve per-lane metadata counts. On real late clone failure report an unfilled name; on failed cleanup keep publication credit. [Receipt ADR](../performance-safety/adr-receipts0.gpt63a.md) |
| **P1 `jjwaltz-reseed-coordinated-receipts`** · Tell users which receiver changed | Consume the provider conversion. JSON and text name the right side and receiver, preserve failure disposition and distinguish a tag-only change from no work. Test `--inspect`, execution and a quiet repeat. Depends on provider receipts. |
| **P1 `diffdir-tree-coordinated-repair-binding`** · Make repair obligations independent of selection order | A custom selector collecting two decisions verifies both or refuses before publication. Reversing or interleaving unrelated renewals never loses an obligation. An unequal-length pair cannot silently bypass requested privacy. Distinguish cached donor evidence from a fresh pair probe. [Sharing ADR](../performance-safety/adr-sharing0.gpt63a.md) |
| **P1 `diffdir-tree-v1-surface`** · Stabilize the minimum *complete* multi-tree API | A standalone consumer can bind multiple receivers, supply independent policies, preview, execute in a borrowed pool and inspect per-lane outcomes. JW can implement tracked and ordinary paths without managing donor caches or staging internals. Inventory transitive public types and add an API-diff check. |
| **P1 `jjwaltz-reseed-coordinated-v1`** · Qualify real multi-workspace add and reseed | Run the release scenario through the built command on disposable workspaces. Pin revisions, feature graph, JJ binary and actual CoW capability. Record per-receiver results and work counts. Depends on the provider fixes, corpus, public surface and both JW fixes. |
| **P1 `diffdir-tree-v1-distribution`** · Rehearse the supported release | Agree supported platforms, Rust floor, license and distribution intent. Compile maintained examples and CLI contracts; resolve stale V6 links, external test fixtures and inaccurate dependency claims. Build and test an external consumer from the actual package set. [Rehearsal](../performance-safety/recheck1.gpt63a.md#distribution-rehearsal) |

If optional repair stays outside the stable API, explicitly isolate it and
reject unsupported guarantees at the boundary rather than holding all
copying for a generalized storage guarantee. Do not weaken JW's required
clone rule. Reuse **existing** `diffdir-tree-xattr` for namespace policy
and comparison work; the receipt tickets cover what users are told.

## Performance evidence on a busy workstation

Extend **existing** `diffdir-tree-coordinated-measure` and
`jjwaltz-reseed-coordinated-evidence`. Use `jjwaltz-reseed-matrix` for
supported JJ combinations. Keep their wider acceptance criteria intact.

**Now:** use small fixtures; compare expected outcomes, donor work, receiver
work, rejected-name allocations, peak handles, manifest rows visited and
optional probes disabled. Record where extra work buys an explicit
guarantee. The [width experiment](../performance-safety/recheck1.gpt63a.md#earlier-counterexamples-on-the-new-pair)
motivates an algorithmic check. Its elapsed times are observations under
contention, not a fair comparison with another day or a release threshold.

**When I/O settles:** run matched, interleaved controls on the same host
and filesystem with the same compiler and verified outcomes. Include
one, two and several receivers; clean, sparse, missing and divergent
payloads. Separate whole-command latency, ordinary transfer, CPU and
first-result latency. Report slowdown cases too. Defer speed claims until
then; counts alone establish avoided work, not elapsed time.

## Enhancements and experimental track

In order of my preference, proposed children of `diffdir-tree-v1` unless
otherwise noted. None is required merely to qualify the existing copier.

1. **P2 `diffdir-tree-v1-explain`** — Let a caller ask why each receiver
   is incomplete, changed or unsatisfied. Return all applicable reasons
   from existing evidence without collecting paths or doing more I/O.
2. **P2 `diffdir-tree-v1-bytes`** — Expose the existing exact-byte recipe
   on the simple walk and CLI. Catch the same-size, same-time wrong copy;
   preserve the stat default. Unsupported or unresolved cannot exit clean.
3. **P2 `diffdir-tree-v1-counts`** — Offer totals without path history
   only if a many-receiver, widely divergent fixture shows meaningful peak
   memory savings. Preserve coverage and failure explanations.
4. **P2 `diffdir-tree-coordinated-private`** — Offer independent receiver
   inodes without requiring a block-map survey. Prove alias separation
   including outside links, zero FIEMAP and no repeat renewal. Keep this
   distinct from physical sharing assurance.

**Experimental `diffdir-tree-coordinated-resume-guard`** — Give the current
wrong-directory case an immediate small containment fix: bind absolute
roots at admission or refuse ambiguous export/resume. Protect reserved
stage names and prevent reuse of a stale cursor after failed publication.
Test changed cwd and native-byte paths. Keep continuation explicitly
experimental and out of JW's normal path. The [larger V7 successor
decision](../performance-safety/adr-continuation0.gpt63a.md#proposed-decision-and-alternatives)
can wait. Containment or disabling unsafe entry points is necessary if
they ship; a new checkpoint format is not a 1.0 prerequisite.
