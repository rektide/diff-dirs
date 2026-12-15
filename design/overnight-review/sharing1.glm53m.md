---
type: ArchitectureReview
title: "Round 1 addendum: what 'ensure' can honestly mean, and what deleting unconditional renewal would really cost"
description: "B-lens GLM answers to the joined questions: testing the keep/simplify recommendation against Astra A's no-CoW counterexample and C's type-size correction, the minimum honest observation/attempt/guarantee contract for sharing repair, the real cost of deleting renew_equal_files, and a correction of my round-0 suite counts."
resource: /design/overnight-review/sharing1.glm53m.md
status: draft
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-12-15 }
sources:
  - resource: "opencode://ses_d84c28a1cffePj0ierInfplagG"
    title: "Round-0 B-lens session whose keep/simplify recommendation and suite counts are re-examined here."
  - resource: /design/overnight-review/README.md
    revision: e237dec9
    title: "Round 1 shared follow-up and B-GLM question assignment."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    revision: 7352a3ae
    title: "Astra A section 1: the no-CoW known-negative repair matrix and staged-vs-direct destruction window."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    revision: 303bd85f
    title: "Astra C section 3: type-size and allocation corrections, unconditional libc, and successful-renewal-proves-nothing."
  - resource: /design/overnight-review/correctness0.glm53m.md
    revision: e8ae7078
    title: "GLM A suite counts and decompositions compared against mine."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: ecaee572
    title: "renew_equal_files lowering and shadowing precedence re-checked."
  - resource: /tree/observe/Cargo.toml
    revision: ecaee572
    title: "libc unconditional on cfg(unix) verified in the f0c6a150..ecaee572 diff."
verification:
  method: "Re-read the three cited reviews plus targeted source/history checks (git -S renew_equal_files to Slice 3 214b0a6, jj diff of tree/observe/Cargo.toml, cargo tree for the facade). No new suite run, per the round 1 rules."
  scope: "Same snapshot ecaee572 (product code unchanged since; only review docs landed). Corrections to my round 0 are marked."
---

# Round 1 · sharing — what "ensure" can mean, and what deletion would cost

In plain language: my round-0 instinct — "make the repair demand a reflink policy" — is **necessary but not sufficient**. A hard reflink requirement turns silent non-repair into a loud failure, but it cannot turn "attempted" into "ensured": on no-CoW directories it just fails (and direct replacement destroys the old file first), and where cloning succeeds nothing in the code ever checks the result. And my "smallest simplification" — deleting `renew_equal_files` — costs more than I said, because that knob is inherited public API from Slice 3, not an overnight leftover.

## 1 · Can requiring a reflink policy alone establish "ensure"?

**No.** Astra A §1's `chattr +C` matrix settles the mechanism, and my compressed-`Unknown` results and C §3 agree from three sides:

- **A hard requirement fails loud, not ensure.** With `ReflinkRequired` on a no-CoW target the run fails (`EINVAL`) — but direct replacement has already unlinked the target, so the failure costs the old file. Only staged mode preserves it: "require reflink" without "require staged" makes the honest mode the destructive one.
- **`ReflinkOrCopy` is no requirement at all.** Astra's row 2 (and my run 7 vs run 1) shows the fallback silently degrading to a copy that shares nothing — reported as success.
- **Success proves nothing.** Where FICLONE (or even `copy_file_range`, as on my kernel) does share extents, nothing re-probes after renewal. My run-2 convergence is external verification, not a property of the run that did the work; a `Completed` run certifies an attempt, not a relation.
- **The knobs live on different axes.** Copy policy is per-lane (`ScopeOptions`), sharing policy per-effect (`MirrorEffectPolicy`); nothing validates their combination — the cross-seam gap I flagged in round 0.

My recommendation #1 survives only upgraded. The **minimum honest contract** has three separable promises:

1. **Observation — keep as-is.** `probe_pair_sharing` reports `FullyShared / NotFullyShared{bytes} / Unknown(reason) / vacuous` plus `InodeRelation`, never claiming what it cannot see. Astra's known-negative was correctly *detected* (`NotFullyShared`, 0 shared bytes); only the repair then failed to fix it.
2. **Attempt — needs four changes.** A renewal under `EnsureShared` must: (i) stage rather than unlink-first (Astra §1's destruction window), (ii) use a clone-only primitive — refuse `ReflinkOrCopy` or reclassify it as best-effort, never silently use it, (iii) re-probe the installed pair before crediting, and (iv) split `renewed_owned` into attempted versus established counters.
3. **Guarantee — what the name may claim.** Only: *"every pair this run reports as established was re-probed `FullyShared` with the required inode relation; every pair that could not be established is reported or fails the lane."* Where the filesystem refuses clones, the guarantee is refuse-or-report, never silent skip — which also fixes the default `Keep` direction's invisible waste on my zstd mount.

**Smallest decisive regression:** Astra's four-row matrix on a `chattr +C` target asserting old-leaf survival, loudness, and attempted-vs-established reporting, plus two run-two assertions — `renewed_owned == 0` on a CoW directory, and churn (`renewed_owned > 0` forever) on no-CoW with `Copy`. Both halves are already reproduced across the three reviews; I reused evidence, adding none.

**Also confirmed, correcting my round-0 finding 4:** C's type sizes are right; my "+16 B/cell" was the handoff's whole-arm *division* (262,540 B / 16,386 cells), not a measurement. Direct costs: `AcquisitionCell` 200→208 B, `Demand` 2→3 B, `EntryView` 376→424 B — cheaper than I implied. The heavier default-path change is one I missed: the delta makes `libc` **unconditional** on `cfg(unix)` in `tree/observe` (verified: `optional = true` gated behind `file-comparison` at `f0c6a150`; plain `libc = "0.2"` at the tip), so the std-only facade drags libc into every Unix embedding. Gating it restores the embedding promise and outranks the bytes.

## 2 · Is deleting unconditional renewal really equivalent for non-sharing users?

**No — I retract deletion as the "smallest useful simplification."** What I under-weighted:

- `renew_equal_files` is **inherited public API** (Slice 3, `214b0a6`, 2026-12-12 — shipped in polished 0.13). Deleting it breaks external consumers; permitted by the pre-alpha versioning policy, but a real cost, not a free simplification.
- Actual use is one receipt-accounting test; jj-waltz does not use it.
- It is **not equivalent** to the replacements: `EnsureShared{Renew}` skips `FullyShared` pairs and churns `Unknown` files; a custom `EffectPolicy` calling `replace_leaf` on equal slots is behaviorally equivalent but is a *migration*, asking non-sharing users to write policy code to keep what a flag did.

**Smallest safe choice:** keep the knob, **refuse the combination** — construct/bind error when `renew_equal_files` and `SharingPolicy != Disabled` are both set (today the flag silently shadows the probe; re-verified at `policy.rs:1822-1852`). Zero breaking change, removes the trap. Deprecate with a migration note, delete only after a release cycle confirms no external users. My round-0 idea of expressing the flag "through the sharing path" dies here: the two policies mean different things, and pretending one subsumes the other is how the shadowing got in.

## Suite counts: what I personally established, and my round-0 correction

At the shared tip I ran: six product packages `--all-features` under umask 022 — **233/233**; the same under ambient 077 — the lone product-crate failure `annealing1_p2b…` (4 vs 2 chmods), passing under 022, isolated both ways; full workspace, umask 022, `--no-fail-fast` — **304/312**, all eight failures in perf crates: **six** parallel-only host-lock failures (all pass with `-j 1`) **plus two deterministic** (`perf-runner::retirement`, `perf-operation::phase_rows`); serial perf-fixture+comparison `-j 1` — 33/33, the comparison file `--test-threads=1` — 7/7; `examples/correspondence` — 13/13.

**Correction to my round 0:** I wrote "all 8 … 7 host-lock + 1 umask-sensitive" — impossible, since the umask-sensitive test *passes* in the umask-022 run that produced the eight. The split is above; the umask fragility is a separate, product-crate finding visible only under 077. GLM A's 302/312 under 077 and 118/118 transfer-sync-only are different selections and masks, not disagreements: product crates green under 022; `annealing1_p2b` umask-conditional; two deterministic dev-tool failures; the rest lock contention — which we reviewers demonstrably inflicted on each other, my first run aborting with 259 unrun while sibling sessions held the host lock.
