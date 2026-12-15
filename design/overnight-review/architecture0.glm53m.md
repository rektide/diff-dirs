---
type: ArchitectureReview
title: "One engine, deepened: architectural fit and finesse of the overnight rebuild"
description: "Round-0 B-lens review (GLM 5.3 max) of diff-dirs at ecaee57: caller-facing mental model of the unified engine, judgment of RFC2 Waves 1-5 and overnight Stages 1-3 against the accepted design, live boundary tests of a multi-round read-only question and a writing consumer on Btrfs, and keep/change/defer verdicts for the new public seams."
resource: /design/overnight-review/architecture0.glm53m.md
status: draft
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: 2026-12-15 }
sources:
  - resource: "opencode://ses_d84c28a1cffePj0ierInfplagG"
    title: "B-lens round-0 review session: read the accepted design and delta, ran library and workspace suites, and built live read/write boundary specimens on Btrfs."
  - resource: /design/overnight-review/README.md
    revision: e237dec9
    title: "Commissioning guide: shared brief and B-lens assignment."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    revision: 2ee56d7f
    title: "Accepted five-wave build plan and binding refinements reviewed against."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee572
    title: "Build handoff whose claims were traced."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    revision: 1186a0e9
    title: "P1-P3 and continuation findings that drove Overnight Stage 1."
  - resource: /design/execution/correspondence-013-findings0.gem4cm.md
    revision: 9b44c473
    title: "Wave 2 friction inventory and evidence-gated API promotion criteria."
  - resource: /tree/inspect/src/observation.rs
    revision: ecaee572
    title: "Focused traversal, correspondences, early admission, and xattr/sharing integration read in full."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: ecaee572
    title: "SelectionBuilder guards, renew_owned, XattrSyncPolicy, and SharingPolicy lowering."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: ecaee572
    title: "Collapse preflight policy rebasing, receipts-before-writes, and effect execution."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: ecaee572
    title: "Entry 8-12 ledger whose trace and allocation claims were spot-checked."
  - resource: /.test-agent/overnight-review-architecture0.glm53m/README.md
    title: "Live boundary specimens written for this review (read-boundary, write-boundary, probe)."
verification:
  method: "Read the accepted design, handoff, and delta; ran `cargo nextest run` on the six product crates (233/233 green under umask 022) and the full workspace (304/312, all 8 failures in dev-tools, each reproduced and classified); ran examples/correspondence (13/13); wrote and executed two live boundary programs against the checkout on local Btrfs (compress=zstd:5) plus a direct sharing-verdict probe and an strace audit of `stream-guard trace`."
  scope: "Linux x86_64, kernel 7.3.0, rustc 1.102.0-nightly, local Btrfs with compress=zstd:5. Review only: no product changes, no tickets, no rollback. Scratch isolated under .test-agent/overnight-review-architecture0.glm53m/."
---

# One engine, deepened — architectural fit and finesse of the overnight rebuild

## Bottom line

**Yes — one engine now genuinely runs the library, and the overnight delta made that more true rather than less.** The strongest architectural fact of this build is not the two new opt-in features; it is that the fixes for the hardest known defects (collapse bypassing refusals, permission leases lost mid-flight, continuation lying about reusable cursors) were all fixed *inside* the one `Walker` + `SyncStream` engine, by reusing its policy, lanes, and reporting — not by adding another special-case scheduler. The RFC2 waves also showed unusual discipline: the two flashiest RFC2 ideas (a public `ReturnFold` trait and a core `CoordinateFold`) were deliberately *not* promoted, and the evidence for those refusals is recorded. The delta costs a caller almost nothing by default — I measured zero `FIEMAP` and zero xattr syscalls on a default sync with `strace`, and the product crates test green.

The qualifications, ranked by consequence:

1. **The pairwise Btrfs sharing feature does not converge on this machine's default filesystem settings the way its guide implies.** On this `compress=zstd:5` mount, every compressible or tiny file probes `Unknown(UnsupportedMapping)` — verified live. The honest default (`on_unknown: Keep`) then *silently skips real unshared copies* (my 1.7 KB independent copy stayed unshared and unreported), and the strict option (`Renew`) rewrites the same files on **every run, forever** — verified: 3 renewals, then 3 again, unchanged. The repair's convergence also depends on the caller's `ScopeOptions.copy_policy` (default `Copy`), not on `SharingPolicy` itself — the docs say FICLONE, the code does what the copy policy says.
2. **`renew_equal_files: true` silently shadows `SharingPolicy::EnsureShared`.** Verified: with both enabled, every equal file is rewritten unconditionally (4 renewals where the sharing policy would have renewed 1), and the sharing probe never runs. Two overlapping rewrite-equal policies with silent precedence.
3. **The morning claim "pass full workspace tests" is environment-qualified.** On this host with the operator's default umask (077) and nextest's default parallelism, `cargo nextest run --workspace --all-features` fails 8 tests. All 8 are in dev-tools (7 are host-lock contention that pass with `-j 1`; 1 is a umask-sensitive chmod-count assertion in a *Stage-1* test; the product crates are fully green). The ledger also does not record umask, and its `dir_chmod_set` counters are umask-sensitive.
4. **The xattr feature pays a structural tax the sharing feature avoided**: `Demand.xattrs` is a field on every acquisition cell (+16 B/cell on the default path) so read-side observation can see xattr facts eagerly, while sharing stayed a lazy side-channel at literally 0 B. Both are legitimate patterns; carrying *both* patterns for the same class of "auxiliary evidence" is a small standing inconsistency the next feature will inherit.

Concrete example for the reader who woke up to this code: you mirror a donor to a target on Btrfs with default options and it reports `Completed`, 0 differences. Add `SharingPolicy::EnsureShared { require_private_inode: true, on_unknown: Keep }` and re-run: an independently-copied 64 KiB incompressible file is detected (`NotFullyShared { shared_bytes: 0, unshared_bytes: 65536 }`), renewed once through `renew_owned`, counted in `renewed_owned`/`policy.deviated` — while `observed.files.changed` stays 0 — and the third run performs zero writes. That is the feature working exactly as designed. Do the same with a 1 KB `package.json` on this zstd mount and nothing is ever detected or repaired: the probe answers `Unknown`, `Keep` keeps, and the disk keeps paying for the duplicate forever. Both halves are real; only the first is in the demos.

## How to think about the library now (a caller's mental model)

Four places hold everything, and the overnight work kept this shape stable:

| Concern | Where it lives | What the delta changed |
| --- | --- | --- |
| **Decisions** (authority) | `ObservationPolicy::{bind_root, names, shape, validate_lane}` admits names and demands facts; `EffectPolicy::select` + `SelectionBuilder` owns write authority; `Scope` stays the pair-wide early name policy. | `names()` now runs *before* cell construction (early admission); `Focused`/`RouteOnly` declared inputs carry authority roles; `bind_peers` removes the fake donor. |
| **Evidence** | Demand-masked facts on per-slot `AcquisitionCell`s (`tree/inspect/src/acquire.rs`), sorted slot union in `ObservedGroup`. | xattr facts can be demanded eagerly (`Demand.xattrs`, visible on `EntryView`); sharing evidence is probed lazily through `EnrichableLane::probe_pair_sharing` with per-group donor caching (`ObservedGroup::donor_sharing`). |
| **Effects** | `SyncStream` seals a whole immediate batch *before* the first write, then `StreamScope` executes immediately (no queued future batches); private publication via two-tier rename. | `renew_owned` added as a distinct bound action — same physical install path as `replace_leaf`, different authority (requires `Comparison::Equal`, both sides present) and different receipt. |
| **Reporting** | `SelectionReceipt` is folded **before** any filesystem write, so mid-batch failures keep truthful `planned`/`deviated`; per-lane `StreamLaneReport` + `ScopeAccounting`; facade `Report` parity restored; `PartsV6` for continuation. | Receipts are internal (`pub(crate)`) — the public `ReturnFold` trait was deliberately *not* frozen, per the acceptance. |

The load-bearing invariants survived everything I threw at them:

- `SourceObservation::NotRequested` never grants creation or deletion authority — the focused-traversal writer guards enforce this at *admission* with typed `Refused` errors and zero mutation: a route-only declared name blocked by a target file fails with `routing-only prefix blocked by non-directory target entry`; a route-only name where the donor has a leaf fails with `routing-only prefix requires a donor directory, not a leaf` (both reproduced live, target untouched). The `SelectionBuilder::reject_if_route_only` backstop remains for direct builder users.
- Peer-only walkers (`bind_peers`) refuse `sides.source` at both bind and commit.
- The missing-member contract on `correspondences` is honest: a lane absent from a row means "no view exposed here", and the completeness distinction (pruned names per lane, `is_focused`) is what lets the Directory Linker distinguish `UniqueInTrees` from `UniqueAmongExposedClaimsOnly` — my round-1 survey reproduced the mechanism independently.

## Judgment against the accepted design

The build tracked [`rfc2-acceptance0.gem4ch.md`](../architecture/rfc2-acceptance0.gem4ch.md) unusually faithfully — including its refusals:

| Acceptance requirement | Delivered | Evidence I checked |
| --- | --- | --- |
| Front C specimens first, new APIs last | Yes. Wave 2 built Pick Two + Directory Linker on unmodified 0.13 *before* any promotion; the promotion decisions cite the specimens' measurements. | `examples/correspondence` 13/13 tests pass offline; the 9.64→2.02 probes/member claim is covered by the 20-tree test, which I ran. |
| Split B1: early admission **and** focused traversal, never promising `O(dirty)` | Yes, and better than the RFC sketch: instead of one `DeclaredDirectory::Physical`, three variants (`Focused`, `PhysicalShallow`, `PhysicalSubtree`) plus `DeclaredRole::{Endpoint, RouteOnly}` — routing authority is now explicit, with honest pricing docs on the enum. | Live round-2: `PhysicalSubtree` inherits enumeration to descendants; `PhysicalShallow` stops at one level (`shallow/sub` empty); unlisted `keep.bin` invisible. Project tests (`walker_tests.rs` "Wave 3b Witness") assert the same — independent agreement. |
| Internal truthful receipts before any public `ReturnFold` | Yes, and the public trait was *not* frozen — exactly the discipline the acceptance demanded. | `SelectionReceipt` is `pub(crate)`, folded before writes ([`stream/mod.rs:881-894`](../../transfer/sync/src/stream/mod.rs)); facade `Report` regained `observed` + `planned` vs `applied`. All three mandatory receipt sequences have named tests (`wave4_receipt_*`). |
| `Comparison::Equal` stays "satisfies the recipe"; xattr/sharing model on demand only | Yes. `PairSharing` is a separate verdict; renewals count in `renewed_owned`/`deviated` while `observed.files.changed` stays 0 — verified live. | Runs 1/7 above; `SharingVerdict` never enters `Comparison`. |
| Recover `recipe_tests` before trusting `exact_bytes()` | Done first (Wave 1): 1,636 lines of invariants on `observe_group`. | `recipe_observation_tests.rs` runs green in the product-crate suite. |
| `bind_peers`, `correspondences` promotion; `CoordinateFold` only if core-proven | Promoted with scratch reuse and probe diagnostics; `CoordinateFold` stayed 22 lines of example code. | My read-boundary reused one `CorrespondenceScratch` across two full walks. |
| D2b: tighten `listed` `AbsentOnly` onto `atomic_noreplace_rename`, defer the TempDir refactor | Held: `platform.rs` factors the atomic rename; `listed/walker.rs` still stages through `tempfile::TempDir`. | Source read; the deferral is visible, not silently abandoned. |

Where I depart from the handoff's self-assessment (the three product-relevant items in the bottom line): the sharing feature's *live* effectiveness claim is weaker than its guide suggests on zstd mounts (the guide does disclose this — but the flowchart still says "repair via FICLONE" without the copy-policy dependency, and the keep-or-drop framing "keep, zero drag" under-weights the silent-skip default); the `renew_equal_files` interaction is undocumented anywhere I could find; and "full workspace tests" needs its environment qualification.

**The broader cross-tree ambition** (correspondence as first-class) earned its keep as *mechanism*, not yet as *consumer*: everything a cross-tree question needs is now a public seam (peer binding, merged rows, focused round-2 queries, residual materialization via `seed_leaves`), and the specimens prove a second round costs 0 `readdir` calls. But both real consumers of the ambition still live in `examples/`. That is the right place for them per the acceptance; it does mean the library's headline value for the *next* six months is still mirror-shaped.

## Boundary tests I ran (and what they showed)

Full programs with output assertions live in [`.test-agent/overnight-review-architecture0.glm53m/`](../../.test-agent/overnight-review-architecture0.glm53m/README.md); commands and raw numbers are reproducible from there.

### Multi-round read-only question

Round 1 — physical peer census (`bind_peers`, `TargetCensus`) with a policy pruning `vendor` on one lane only: the `vendor` row carried lane 0 only, the pruned lane recorded exactly 1 pruned name, both lanes `Completed`. The completeness distinction the linker depends on is real. Round 2 — a focused `Manifest` as a *second question on the first answer*: `PhysicalSubtree` reopened `vendor` including descendants; `PhysicalShallow` showed `sub` but no interior; `Focused` exposed only declared names with `RouteOnly`/`Endpoint` roles visible on the read path via `EntryView::declared_role`.

One ergonomic sharp edge found while writing it: my first census policy (`if !presence.target { Prune }` — copied from the linker's own round-1 policy) **silently pruned every declared entry** in round 2, because declared names have `target == false, target_requested == true` before lookup. `SidePresence` documents this, but `names()`'s trait doc does not, and the linker avoids the trap by using a *different* policy in round 2 without saying why. A policy that composes across physical and focused inputs must consult `target_requested`. Demonstrated, not guessed: my round-2 rows were empty until I fixed exactly this.

### Writing consumer

Six mirror runs on live Btrfs (`compress=zstd:5`) plus direct verdict probes:

| Run | Policy | Result |
| --- | --- | --- |
| 1 | `EnsureShared{Keep}` + `BestEffort(UserOnly)` | 1 renewal (the 64 KiB independent copy), 1 xattr conformance, `observed.files.changed == 0`; the 1.7 KB compressible independent copy **not repaired, not reported**. |
| 2 | same | **zero effects** — converged. |
| 3/3b | `on_unknown: Renew` | 3 renewals, then 3 renewals again — never converges (the 3 Unknown files churn forever). |
| 4 | `renew_equal_files=true` + `EnsureShared{Keep}` | 4 renewals — the sharing policy was never consulted; unconditional shadowing. |
| 7 | `EnsureShared{Keep}` with `CopyPolicy::ReflinkOrCopy` | renewal classified `files_reflinked=1` (FICLONE); run 7b: zero work. With the *default* `CopyPolicy::Copy`, the same renewal is classified `files_copied=1` (it converged on this kernel anyway, because `io::copy`'s `copy_file_range` happens to share extents here — a kernel dependency, not a library guarantee). |
| 5/6 | RouteOnly writer attempts | Typed `Refused` at admission, zero mutation, stale content intact. |

### Ledger spot-check

`strace -qq -e trace=%file,ioctl` over `stream-guard trace` (64-file fresh-absent, default policies): **0 FIEMAP, 0 xattr syscalls**; the only 64 ioctls were the expected `FICLONE` writes. The handoff's headline zero-overhead claim is true at exactly the boundary it claims.

### Test-suite state at the tip

- Product crates (`tree/observe`, `tree/inspect`, `tree/compare`, `tree/api`, `transfer/sync`, `app/cli`), `--all-features`: **233/233 pass**.
- Full workspace, umask 022, nextest default parallelism: 304/312. All 8 failures in dev-tools:
  - 6 × `perf/comparison` + `perf/fixture`: host-lock (`/tmp/opencode/matched-performance.lock`) contention under parallel execution — tests acquire without the retry wrapper their own `perf/runner` uses. All pass with `-j 1`. Inherited tooling fragility, untouched by the delta.
  - 1 × `annealing1_p2b…` (transfer/sync, **new in Stage 1**): asserts `directory_permissions_set == 2` under an ambient umask of 022; under the operator's default umask 077, creating 0755 directories legitimately chmods, and the count is 4. The *product* reads the process umask correctly; the *test* doesn't pin it.
  - 1 × `perf-runner::retirement`: a tracked `perf/experiments/routes/run-jw.py` violates the "no active Python" invariant — inherited (file predates the arc by ten days).
  - 1 × `perf-operation::phase_rows`: `events_recorded == 0` with phase-diagnostics — dev-tools only, provenance undetermined (phase sources untouched by the delta; `walker.rs` heavily changed). I did not isolate it further; it gates nothing shipped.

The commission asked for inherited-vs-new separation: only the umask-fragile test is *new*; everything else failing is inherited dev-tooling. But the practical morning fact stands: the repo's own documented command fails on this host out of the box.

## Where policy is duplicated, a distinction is at risk, or complexity is charged elsewhere

1. **Two rewrite-equal policies, silent precedence.** `MirrorEffectPolicy::renew_equal_files` (unconditional churn — for mtime-restore-style consumers) and `SharingPolicy::EnsureShared` (targeted, evidence-qualified) overlap in purpose and interact by `if/else` shadowing ([`policy.rs:1822-1852`](../../transfer/sync/src/stream/policy.rs)): `renew_equal_files` short-circuits the sharing branch entirely. Nothing refuses, warns, or documents the combination. *Remedy:* refuse the combination at policy construction, or make `renew_equal_files` a degenerate `SharingPolicy` mode; until then, document the precedence at both fields.
2. **`SharingPolicy` promises a repair primitive it does not own.** The assessment's flowchart says `renew_owned → FICLONE`, but the executed primitive is `ScopeOptions.copy_policy`'s. With default `Copy` the "repair" is an ordinary copy that happens to share extents on this kernel/Btrfs and would churn forever anywhere `copy_file_range` doesn't clone. *Remedy (small):* when `SharingPolicy != Disabled`, either require/force a reflink-capable copy policy for renewal slots or state the dependency in `SharingPolicy`'s docs and `renew_owned`'s.
3. **Two integration patterns for auxiliary evidence.** xattr: structural (`Demand.xattrs`, eager observation, +16 B/cell default, 25 files, its own `XattrSyncPolicy`/`DesiredXattrs` mirror types on the write side). Sharing: lazy side-channel (probe on demand, cfg-gated cache, 0 B default, one module + small hooks). The next evidence kind will have to pick a pattern, and nothing records why there are two. The asymmetric cost is real but small (`+262 KB` requested on a 25 MB clean-wide census — 1%); the *inconsistency* is the debt.
4. **`names()` presence semantics across physical and declared inputs** — the composition hazard demonstrated above. One doc paragraph on `ObservationPolicy::names` (and a sentence in the linker specimen) closes it.

## Which new public seams earned their place

| Seam | Verdict | Why |
| --- | --- | --- |
| `Walker::bind_peers(_with_config)` | **Earned** | Removes a real API lie (dummy donor probe); enforces target-only at bind *and* commit; zero donor syscalls verified by the project's tests and reused by the linker. |
| `ObservedGroup::correspondences_with` + `CorrespondenceScratch` | **Earned** | Replaces ~95 lines of per-consumer merge code; lifetime-free scratch reused across walks (verified); probe counters made the 9.64→2.02 improvement *measurable* rather than asserted. |
| `DeclaredDirectory::{Focused, PhysicalShallow, PhysicalSubtree}` + `DeclaredRole`/`FocusedEntry` | **Earned** | This is the wave-3 seam done better than proposed: routing-vs-endpoint authority is explicit, priced honestly, guarded on the write path (verified twice), and the missing-member contract is preserved. The honest-pricing doc block on the enum is the kind of contract writing that keeps future callers out of traps. |
| `PlannedAction::RenewOwned` + `renewed_owned` accounting | **Earned** | Same physical path as replace, distinct authority and receipts — a distinction *preserved* rather than a new mechanism. |
| xattr surface (`XattrNamespace`/`XattrSet`/`read_xattrs_nofollow`, `Demand.xattrs`, `XattrSyncPolicy`) | **Earned with reservations** | Clean no-follow implementation, honest `BestEffort`/`Require`, zero default syscalls (verified). Reservations: the `Demand` structural tax, and its live value is limited until xattr comparison is actually selectable as an observation recipe by a real consumer. |
| sharing surface (`SharingVerdict`/`PairSharing`/`InodeRelation`, `SharingPolicy`) | **Earned as foundation, not as feature** | The verdicts themselves are excellent (I verified real positive detection, hardlink classification logic, and the zstd honesty). As a *usable repair* on this host it only pays off for incompressible payloads and hardlink privatization; see keep/change/defer. |
| `SelectionReceipt` (internal) | **Earned, correctly not public** | The acceptance's "internal receipts first" discipline, held. |
| `CoordinateFold` (not promoted) | **Correctly refused** | 22 lines in example code; the refusal is evidence-gated in the findings doc. |

## Keep / change / defer

**Keep — the whole engine spine and Stage 1 unconditionally.** The annealing1 fixes (P1 collapse-check forwarding with correct lane rebasing and `base_rel` shifting, P2 permission leases, P3 donor-read overlap, continuation hardening) are exactly "make authorization and results travel as far as the work does," and they were implemented by deepening the one engine. Nothing I tested suggests another scheduler is needed. Keep Wave 1–5. Keep both Stage 2 and Stage 3 *as code* (their default-path cost is genuinely zero, verified), with the changes below.

**Change (small, ordered by value):**

1. Make the sharing repair's primitive owned or documented: `SharingPolicy != Disabled` should either demand a reflink-capable `copy_policy` for renewals or the docs must state the dependency. Cost: a constructor check or a paragraph; removes the strongest "converges to zero writes" caveat.
2. Refuse or define `renew_equal_files` + `SharingPolicy::EnsureShared` together. Cost: one validation; closes a silent-shadowing trap for exactly the consumers most likely to set both (xattr/sharing adopters migrating from the old flag).
3. Pin the umask (or umask-parametrize the expectations) in the Stage-1 chmod-count tests, and record umask in the ledger's environment line. Cost: a few lines; makes the repo's own README command green on the operator's default shell. Also add the retry-on-busy wrapper (or `-j 1` documentation) for the perf-comparison tests that race the host lock.
4. Add the `names()` presence-semantics paragraph. Cost: documentation only.

**Defer:**

- Compressed-extent pairwise verification (zstd/inline `Unknown` handling) — the assessment already names the kernel-primitive gap; nothing in the current seams blocks a future design, and the honest `Unknown` is the right interim behavior. Do not spend on it until a real consumer needs compressible-file repair.
- The public `ReturnFold` trait — the internal receipts are one successful consumer away from a well-shaped trait; freeze it then.
- `Demand.xattrs` restructuring — the 16 B/cell is not worth a churn pass now, but the *next* auxiliary evidence kind should follow the sharing pattern, and a one-paragraph note in the inspect README saying so would make that a decision instead of an accident.

**Strongest counterargument (against my own keep verdict):** the two overnight features are ~1,600 lines of code plus ~700 lines of cross-crate plumbing whose *only* demonstrated live-payoff population on this machine is incompressible files and hardlink privatization — and jj-waltz, the primary consumer, needs none of it. A library that wants to be lean could drop both (the handoff's rollback recipes are accurate — I verified the commit footprints: 9 files/+1,681 for Stage 3; 25+3 files/+2,893 combined for Stage 2; both docs-only above them, so `jj backout`/`jj abandon` is clean) and lose nothing it currently uses. My answer to that counterargument is the asymmetry of cost: the default path is measurably untouched, the designs are honest where they cannot know, and the sharing verdicts are load-bearing for *any* future dedup/privatization work — but this is a judgment call the owner should make with the zstd caveat in front of them, not a technical necessity. If the owner's honest answer to "who repairs unshared compressible files this year?" is "nobody," drop Stage 3 without regret.

**Smallest useful simplification:** delete `MirrorEffectPolicy::renew_equal_files` (the older unconditional flag) and express its one legitimate use — mtime/discipline restoration — as `SharingPolicy::EnsureShared`'s already-existing degenerate case or a two-line consumer loop. It removes a duplicated policy, the shadowing interaction, one receipt ambiguity, and ~30 lines, at the cost of a breaking change for any caller using the flag today (I found none in-repo outside its own tests; jj-waltz would need re-checking before removal).

## What I did not cover

- `QuiescentSync`/`PartsV6` continuation beyond what the Stage-1 tests assert — I read the fixes and ran the suite, but did not build a fresh-process pause/resume specimen of my own (the A lens's territory overlaps here; my run-5/6 writer checks were same-process).
- macOS/Windows xattr paths, non-Btrfs sharing backends, and the `native-dirent` nightly feature matrix.
- Timing tables in Entry 12 beyond the trace/allocator spot-checks — I did not re-run the 8-round timing suites, so medians are cited, not reproduced.
- The `phase_rows` dev-tool failure's root cause (recorded above as undetermined).
- jj-waltz itself (out of scope for this review's diff-dirs tip).
