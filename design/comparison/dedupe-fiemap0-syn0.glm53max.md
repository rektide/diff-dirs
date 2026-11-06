---
type: Synthesis
title: Dedupe/FIEMAP wave comparison and integrated landing shape
description: Common boundaries across the two independent backend designs, resolved technical selections, a merged fixture/reset contract, and the decision menu that remains the commissioning human's.
resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
status: proposed-synthesis
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies deduplication and FIDEDUPERANGE were a misunderstanding; the intent is comparisons only
  - resource: "opencode://ses_e61db1e41ffe6iC2LUKA5tNSqr"
    title: Parent compares the two dedupe/FIEMAP waves, selects technical resolutions and isolates the human decision menu
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Terra-medium wave — boundaries, dedupe quarantine, topology-aware resets, two-matrix campaign
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Astra-high wave — storage-demand phase, historical-listed-path correction, ABI receipt trap, relation-receipt fixtures, landing sequence
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Standing normative sharing-proof proposal both waves build on
  - resource: /support/filesystem/README.md
    title: Landed loop-rig builder the correctness layer consumes
  - resource: /design/performance/kernel-accounting0.glm53max.md
    title: Kernel-cost attribution layer both campaigns defer to
verification:
  method: Comparison of the two committed wave documents against the standing corpus; no kernel re-verification, implementation or measurements
  scope: Synthesis and parent selection only; no backend implementation is commissioned here
---

> **Scope correction, 2026-11-06:** There is no intent to perform deduplication;
> `FIDEDUPERANGE` was a misunderstanding. Dedupe options, effect authorization,
> implementation checkpoints and decision questions below are historical, not
> current plans. The goal is comparison only; see the [corrected direction](../observation/equality-checks-pitch0.gpt6ax.md).

# Agreement (both waves, independently)

1. **One pipeline, same owner map.** FIEMAP acquisition in `tree/observe`, pure
   assessment in `tree/inspect`, carry-through in the existing traversal, all
   mutation in `transfer/sync`, controls in the perf instruments. No second
   walker, no hidden ioctl inside a `Comparator` callback. Both reaffirm the
   [standing proposal](reflink0.gpt6a.md)'s fit.
2. **Four promises, never interchanged:** stat equality / conditional FIEMAP
   sharing proof / authorized dedupe effect success / fresh-inode clone. Dedupe
   is an executor — never a `Comparator`, never an implicit `CopyPolicy`
   variant, never a fallback on FIEMAP uncertainty. Its success proves a
   completed operation, not preexisting sharing.
3. **One same-build binary, CLI-selected profiles.** Both reject per-comparator
   binaries and both reject silently reinterpreting `Control.mode` / operation
   schema 1: a versioned typed control/observation schema carries comparator
   identity (`SemanticId`), intent, executor, scope, limits and provenance;
   selection happens outside the timer.
4. **Correctness before timing**, with fixture-specific truth tables whose case
   structure agrees (reflink pair, independent equal copy, both-shared-with-thirds,
   same-size changed bytes, metadata-only mismatch, aliasing, compressed/inline,
   holes/empty, symlinks/structural). Independent byte oracle outside timing;
   every timed attempt starts from a freshly prepared, verified equivalent
   sibling; mutating controls never run consecutively on one receiver.
5. **Reset contamination — both waves' sharpest shared catch.** The existing
   `scenario::prepare` reflinks targets from the source, so it *cannot
   instantiate* the independent-copy negative control, and reseeding every trial
   from one clone seed accumulates backreference fanout that directly distorts
   FIEMAP's backref cost. Resets must reconstruct and verify the declared
   **relations** (sharing, holes, flags, fragmentation), not just byte hashes.
6. **Two campaign matrices, never one race:** read-only observation cost
   (stat profiles vs FIEMAP, answer coverage beside time) and authorized
   outcome (always-renew vs retain-or-clone vs dedupe-then-clone at an
   explicitly common postcondition). Astra's principle governs both: *a cheaper
   answer to a weaker question must not be mistaken for a better
   implementation.* Stat is a baseline, not an oracle.
7. **Kernel-cost honesty.** Dedupe is synchronous with forced writeback and a
   full-data memcmp that has no already-shared shortcut; FIEMAP is
   metadata-only but backref-heavy with SYNC writeback. Terra explicitly keeps
   these as version-specific prior findings; Astra rechecked them against v7.1
   and additionally found the ABI receipt trap: `vfs_dedupe_file_range` writes
   `bytes_deduped = len` after clamping rather than the filesystem's return —
   coverage must come from returned progress, never that field alone.
8. **Partial-failure accounting:** earlier successful ranges remain effects; a
   failed request may still have remapped internal chunks; no rollback, no
   atomic whole-file claim; invalidate cached sharing evidence after attempts.
9. **Falsification tables in both**, sharing one crucial nuance: a negative
   latency result does not refute a separately valued churn reduction —
   retention and latency are separate acceptance axes.
10. **Rig boundaries:** loop rig (now landed, `support/filesystem`) for
    correctness only; `/mnt/alchemical` only for a fresh owned marked scratch
    root under an explicit human grant, never an existing tree, never
    correctness tests; loop-rig timing is not production-storage timing.

# Parent selections (technical, non-contractual)

- **Dispatch:** enum-selected built-in profiles first (Terra), with the
  `&dyn Comparator` object path (Astra) as the escape hatch for custom
  comparators; selection outside the timer; features gate *capability*, not
  algorithm choice.
- **Storage acquisition is exactly one named bounded phase** (Astra's
  `storage_demand` evaluated once after eligibility preflight), preventing any
  request-more-facts loop. New typed storage limits (live map bytes, open probe
  descriptors, pages/extents per file) extend — not redefine —
  `ObservationResources`.
- **Dedupe shape:** Terra's explicit `DedupeOwnedRanges`-style operation+grant
  and Astra's `DedupeThenClone` strategy with a `DedupeLeaf` conditional effect
  are the same substance; adopt Astra's conditional branches
  (`on_difference`/`on_unsupported` both authorized and validated before the
  first effect) with Terra's grant vocabulary. First profile: whole-file,
  block-aligned interior ≤1 GiB, equal-EOF tail, one destination per request,
  refuse same-inode / receiver `nlink != 1` before any ioctl.
- **Fixture contract merge:** Astra's relation receipts (recipes record sharing
   / hole / flag / fragmentation *relations*, not physical addresses) plus
   Terra's anti-circularity rule — the sharing oracle is an independent byte
   comparator **and** independently recorded topology, never FIEMAP's own
   boolean as its sole oracle.
- **Campaign skeleton:** serial N1, eight seeded mirrored blocks per cell; N2
   donor-reuse as its own cell requiring one shared `SourceSession` (today's
   `perf/operation` loops per destination and cannot measure reuse);
   compressed class runs as a coverage result first, any compression *timing*
   needs its own mount campaign; verified/prewarmed labeling; first-control
   pairing rule respected with deliberate baselines.
- **Landing sequence:** adopt Astra's five gated checkpoints — (1) runtime stat
   controls + typed identities + semantic matrix without an ioctl backend;
   (2) bounded FIEMAP acquisition + pure normalization via injected and loop-rig
   tests; (3) live proof acceptance in listed/ordinary execution + the strong
   FIEMAP-vs-clone campaign + receiver-isolation checks; (4) the separately
   authorized dedupe effect with partial-failure accounting + its campaign;
   (5) eligible-fraction/churn review **before** any consumer-interface or
   native-adoption integration.

# Recorded correction to the standing corpus

Astra verified that [reflink0](reflink0.gpt6a.md)'s account of the listed path
is now historical: `DeclaredSelection::comparator()`,
`ListedIntent::RefreshOwned(StatChecks)` with retained coverage, and the
separate in-place executable repair **already exist** (the doc described them
as gaps). Future waves build on these seams; existing `retained` is still not
`retained_verified`, and no wave treats it so.

# The decision menu (human authority, not mine)

Both waves' open forks reduce to four decisions that gate implementation
commissioning:

1. **Acceptance goal** — what is "good enough" at handoff: inode preservation
   alone, operational clone/dedupe satisfaction, or supported read-only proof?
   (Terra 1+3, Astra fork 1.) This decides whether compressed/inline successes
   can count and which controls are comparable.
2. **Effect authorization** — is in-place dedupe ever a sync-consumer
   operation, a standalone owned-range tool, or both, and may an ensure
   strategy replace on difference? (Terra 2, Astra fork 2.)
3. **Provider/JW outcome schema** — how stat-retained, proof-retained and
   deduped-in-place outcomes appear in coverage and native adoption.
   (Astra fork 3; presupposes 1.)
4. **Preview writeback** — may preview trigger FIEMAP SYNC writeback, or must
   it report unknown? Plus resource-budget defaults for fragmented maps.
   (Terra 4, Astra fork 4.)

Neither wave, and not this synthesis, selects these. The wave documents remain
the evidence; implementation of checkpoint 1 (runtime stat controls, no ioctl)
is commissionable without prejudging any of them.
