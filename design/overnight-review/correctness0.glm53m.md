---
type: Review
title: "Lens A — correctness and failure mechanics of the 0.13→review-tip delta"
description: "Independent adversarial review of where the RFC2 Waves 1–5, annealing1 hardening, xattr, and pairwise Btrfs sharing additions can produce wrong answers, lose data, or misreport; includes live-Btrfs falsification probes and full-suite test verification."
resource: /design/overnight-review/correctness0.glm53m.md
status: draft
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a31ffekbEAGyxvRwBe3r"
    title: "Lens-A reviewer: adversarial code trace, live-Btrfs falsification crate, and full-suite test runs at ecaee57."
  - resource: /design/overnight-review/README.md
    revision: e237dec9
    title: "Shared brief and lens assignment for this review."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee57
    title: "Build handoff whose claims are under examination."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    revision: 2ee56d7f
    title: "Accepted refinement set and wave gates used as the review contract."
  - resource: /tree/inspect/src/sharing.rs
    revision: ecaee57
    title: "Pairwise Btrfs sharing comparator, live probe, and donor-run cache under review."
  - resource: /tree/observe/src/xattr.rs
    revision: ecaee57
    title: "No-follow xattr observation under review."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: ecaee57
    title: "Sharing/xattr lowering, renew_owned, conform_xattrs, and RouteOnly guards under review."
  - resource: /transfer/sync/src/stream/checkpoint.rs
    revision: ecaee57
    title: "PartsV6 persistence asymmetry examined (xattr_policy saved, sharing_policy not)."
---

# Lens A · Correctness and failure mechanics

**Bottom line.** I could not make the library itself lie, lose a file, or
report a change that didn't happen. Every trap I built for the three
interaction areas the brief stressed — focused walks vs. write authority,
private publication vs. reporting/resume, and opt-in evidence vs. actual
repair — either failed closed with a named path and reason, or did the right
thing. The two things a caller *can* be hurt by are both opt-in policy
combinations, not engine defects: `SharingPolicy::EnsureShared { on_unknown:
Renew }` on a compress=zstd Btrfs mount renews compressible files on *every*
run forever (I measured renewed counts 0/1/1 across three consecutive
no-change passes — it never converges to zero writes), and the default
`on_unknown: Keep` on the same mount silently cannot see independent copies
of compressible files at all, so the disk-space waste the feature exists to
repair stays unrepaired without any signal. Separately, the "full workspace
tests pass" claim is umask-conditional: the suite is green under umask 022,
but one `annealing1` test fails deterministically under umask 077 (a
hardened default many hosts run), and nine dev-only perf-crate tests fail at
the tip for reasons that predate the delta.

A concrete example of the strongest claim I tried to falsify and could not:
donor has `data.bin` (64 KiB incompressible) with `user.tag=donor-value`;
target holds an *independent copy* of the same bytes and mtime with
`user.tag=target-stale`, plus a `user.target_only` xattr the donor lacks. With
`SharingPolicy::EnsureShared` **and** `XattrSyncPolicy::BestEffort(UserOnly)`
both enabled, the sync renews exactly this one file (FICLONE), the renewed
file ends with the donor's xattrs and *no* stale ones, `Comparison::Equal`
stays truthful (`counts.files.changed == 0`), a reflinked `FullyShared`
neighbor with drifted xattrs is conformed *in place* without any renewal, and
a second identical pass performs zero writes. My falsification crate lives in
[`.test-agent/overnight-review-correctness0-glm53m/`](../../.test-agent/overnight-review-correctness0-glm53m/README.md)
and all five probes pass.

## Findings, ranked by consequence

### A1 · `on_unknown: Renew` churns forever on `compress=zstd` — never converges (opt-in, demonstrated)

- **Trigger.** `SharingPolicy::EnsureShared { on_unknown:
  UnknownSharingAction::Renew }` on a Btrfs mount with compression (this
  host's root filesystem) over files whose extents are `FIEMAP_EXTENT_ENCODED`
  — i.e. anything that compresses well: source files, JSON, small JS, the
  tiny inline extents Btrfs packs into metadata leaves.
- **Input → decision → effect → report.** Donor and target are
  `Comparison::Equal` → probe runs
  (`tree/inspect/src/sharing.rs::probe_pair_sharing_live`) → donor runs
  collect via `LayoutCursor` → first extent carries flag `0x8`, rejected by
  `tree/observe/src/layout.rs` line 163 (`e.flags & !(1 | 0x2000) != 0` →
  `Unsupported`) → verdict `Unknown(UnsupportedMapping)` → lowering in
  `transfer/sync/src/stream/policy.rs` lines 1841–1844 picks
  `repair_unknown_sharing` → `renew_owned` unlinks and re-FICLONEs the
  *already-shared* file → next pass repeats, because a reflink of a
  compressed extent is still `encoded`.
- **Observable outcome.** I reflinked a 106 KB compressible text file and ran
  three consecutive syncs with no changes in between: `renewed_owned` =
  0 (pass 1, see caveat), **1, 1**. `filefrag -v` on both files shows one
  extent `last,encoded,shared` at the same physical offset — they are
  physically fully shared, yet the sync rewrites the target inode every run.
  This also breaks the standing "clean repeat synchronization performs zero
  writes" contract for this policy combination. (Pass 1's 0 is my fixture's
  mtime step, not convergence; passes 2–3 are the finding.)
- **Evidence.** Probe result path above; my probe D in the scratch crate;
  `filefrag` output on the fixture. The keep-or-drop guide
  ([`overnight-session-assessment0.gem4cm.md`
  §3](../architecture/overnight-session-assessment0.gem4cm.md)) documents
  this honestly — my contribution is the empirical receipt on the real host
  and the point that the *default* (`Keep`) direction silently leaves
  independent copies of compressible files unrepaired with no counter, log,
  or summary field distinguishing "unshared, kept" from "unknown, kept".
- **Scope.** Opt-in `EnsureShared` only; `SharingPolicy::Disabled` (default)
  performs zero `FIEMAP` and is unaffected. Non-Btrfs and non-Linux probes
  return `Unknown(BackendUnavailable)`, so `Renew` on macOS renews *every*
  equal file every run — same churn, broader.
- **Confidence.** Demonstrated.
- **Check/remedy.** Discriminating check: run two identical `EnsureShared`
  passes and assert `renewed_owned == 0` on the second; it fails today.
  Remedy options: count `Unknown`-kept pairs in the report (visible
  non-repair), or gate `Renew`-churn with a per-path renewal memory; the
  honest fix for compressed extents is the deeper kernel primitive the guide
  already names (encoded-address matching / `LOGICAL_INO`).

### A2 · One `annealing1` test is umask-fragile — the "green suite" claim is umask-conditional (test defect, demonstrated)

- **Trigger.** Run the workspace suite with umask `0o077` (this harness;
  also a common hardened host default) instead of `0o022`.
- **Outcome.** `transfer/sync/tests/streaming_sync.rs:6182`
  (`annealing1_p2b_lazy_ancestor_under_readonly_parent_relaxes_lazily_and_restores_with_zero_cost_when_unmatched`)
  asserts `directory_permissions_set == 2` and gets **4**. It passes under
  umask 022. Full transfer-sync under umask 077: 109/110; under 022: 118/118.
- **Mechanism.** The *product* behavior is correct:
  `transfer/sync/src/stream/scope.rs::create_dir_direct` (lines 2390–2426)
  knows umask can strip bits and issues a compensating `chmod` so created
  dirs still get the donor's `0755` — one extra chmod each for
  `packages/app` and `packages/app/cache`. The test's count, not the code,
  assumed an unmasked umask. `read_process_umask()` only reads
  `/proc/self/status` (Linux); the non-Linux fallback `lstat`s and chmods on
  mismatch, so macOS is fine.
- **Evidence.** Deterministic reproduction both directions (`(umask 022
  && cargo nextest …)` → pass; `(umask 077 && …)` → fail 4 vs 2); the
  accounting increments at scope.rs lines 1098/1144/1180/1522.
- **Scope.** Test only — no wrong filesystem state, no wrong report. But it
  makes the build's "pass full workspace tests" claim true only under a
  permissive umask, and the same assumption pattern ("zero chmod churn")
  underlies several Entry-12-style syscall-count claims that were measured
  under whatever umask the build shell had.
- **Confidence.** Demonstrated.
- **Remedy.** Pin the test's umask (`libc::umask` before the fixture) or
  assert `2 | 4` conditionally; regression: run the suite under umask 077 in
  CI.

### A3 · Nine perf-crate tests fail at the tip — inherited, plus a contention trap (inherited, mixed demonstrated/inferred)

- **Outcome.** `cargo nextest run --workspace --all-features --no-fail-fast`
  at the review tip: 302/312 passed, 10 failed (9 perf + A2). Library crates
  (`tree/*`, `transfer/sync`, `app/cli`) are green.
- **Two are deterministic and predate the delta** — `perf/` is untouched
  between `f0c6a150` and `ecaee57` except `perf/operation/src/bin/stream-guard.rs`:
  - `perf-runner::retirement` — asserts no active `.py` under `perf/`, but
    `perf/experiments/routes/run-jw.py` + `replay-jw.py` are tracked at both
    revisions (verified with `jj file list` at both).
  - `perf-operation::phase_rows::diagnosed_instrument_emits_valid_schema_two_rows`
    — `events_recorded == 0`.
- **The rest are host-lock contention**: `perf/fixture::materialize` takes a
  non-blocking `flock` (`perf/runner/src/lib.rs::host_lock`, cfg(test) path
  `.test-agent/runner-tests/unit.lock`) with no retry, so parallel test
  binaries — or, notably, *parallel review sessions sharing this checkout
  while each runs the suite* — fail with `WouldBlock`. My first workspace run
  aborted at 45/312 for exactly this reason while sibling reviewers ran the
  same suite.
- **Consequence for the claims.** The handoff's "full workspace tests" is
  accurate for the shipped library crates but overstates the dev-only perf
  stack; the wave gates in [`rfc2-acceptance0.gem4ch.md`
  §2](../architecture/rfc2-acceptance0.gem4ch.md) promise "full offline
  `--workspace` … green", which did not hold at the tip regardless of the
  delta.
- **Confidence.** Demonstrated for the two deterministic failures and my
  lock-contention reproduction; inferred for the exact sibling interference
  (timing-correlated, not instrumented).
- **Remedy.** Fix or retire the two deterministic tests; give `materialize`
  the same bounded wait `perf/runner/src/execution.rs::wait_host_lock`
  already uses for its own tests.

### A4 · Scoped facade path duplicates mirror lowering and drops the xattr/sharing steps (latent, demonstrated-by-reading)

- **Trigger.** Any scoped mirror/clear selection reaching
  `transfer/sync/src/facade.rs::select_mirror_slot` (lines 356–406) for a
  paired leaf with `Comparison::Equal` inside `Visit::Reconcile`.
- **Outcome.** `select_mirror_slot` does a plain `builder.keep(slot)` for
  Equal pairs — it never runs `probe_pair_sharing`, `renew_owned`, or
  `conform_xattrs`, unlike `MirrorEffectPolicy::select`
  (`policy.rs` lines 1821–1880). It also bypasses
  `allow_replace_not_assessed` handling and the omitted-slot paired-leaf
  classification.
- **Why it isn't live.** Every public facade entry constructs
  `MirrorEffectPolicy::default()` (xattr/sharing Disabled), and
  `clear_with_policy` takes the caller's `EffectPolicy` directly, so no
  reachable path today turns these knobs on under a scope. It becomes a
  silent-wrong-answer machine the moment anyone wires an xattr/sharing knob
  into the facade's scoped mode: an Equal leaf with drifted target xattrs
  would be reported clean and left drifting, where the unscoped path
  conforms it.
- **Evidence.** Side-by-side of the two lowerings above; also
  `keep_dir(slot, (), None)` drops `desired_mode`/xattrs where the unscoped
  path preserves them.
- **Scope/confidence.** Latent; demonstrated by reading, not execution.
- **Remedy.** Make the scoped path delegate per-slot to the real
  `MirrorEffectPolicy` selection (or assert the inner policy has xattr/sharing
  Disabled while scoped). Regression test once exposed: scoped
  `XattrSyncPolicy::Require` with drifted target xattrs must conform.

### A5 · PartsV6 persists `xattr_policy` but not `sharing_policy` (asymmetry, demonstrated-by-reading)

- **Outcome.** `transfer/sync/src/stream/checkpoint.rs` — `QuiescentLaneState`
  carries `xattr_policy` (line 253, restored into `ScopeOptions` at line 684),
  and pending child edges carry `SavedDesiredXattrs`. There is no
  `sharing_policy` anywhere in PartsV6. Xattr enforcement therefore survives
  a pause/resume even if the caller re-binds a default effect policy; sharing
  enforcement survives only if the caller re-supplies the same
  `MirrorEffectPolicy`. `resume` performs no signature check that the
  re-supplied policy matches the pre-pause one, so a mismatch is silent.
- **Consequence.** A long-running `EnsureShared` sync that pauses and resumes
  with a rebuilt default policy silently stops repairing anything while
  still reporting success. Contractually covered by the continuation README's
  "caller must keep trees and frozen policy stable", but the asymmetry with
  xattr invites exactly the mistake.
- **Confidence.** Demonstrated by reading; my resume probe verified only the
  xattr half of the round-trip (which works — `SavedDesiredXattrs` carried a
  pending child's xattrs across a real pause/resume and conformed them).
- **Remedy.** Serialize `sharing_policy` beside `xattr_policy`, or at minimum
  document the asymmetry on `QuiescentSync::resume`.

### A6 · Source-less lanes see `Observed(Absent)` for donor-present names — inherited sharp edge (inherited, demonstrated-by-reading)

- In a donor-bound walker, a lane admitted with `sides.source == false` gets
  `SourceObservation::Observed(Absent)` whenever the shared slot holds a
  donor cell or absent marker (`tree/inspect/src/observation.rs` lines
  3300–3304) — even when the donor demonstrably has the name in that same
  slot. Under mirror lowering `Observed(Absent)` *grants deletion
  authority* (`remove_target_only`), where `NotRequested` never does. The
  same logic exists verbatim at `f0c6a150` (line 1996) — **inherited from
  0.13, not introduced here**. Built-in consumers keep target-only lanes
  read-only, so it is not live through any shipped path. Adjacent new edge:
  `Walker::bind_peers_with_config` validates `sides.source == false` but
  accepts `DirectoryInput::Physical`, which degrades to target-only
  enumeration with these `Observed(Absent)` semantics — paired with a
  mirror+remove-target-only effect policy that combination means "delete
  everything on the peer", with no input validation rejecting it. The
  default `bind_peers` uses `TargetCensus` (`NotRequested`, keep) and is
  safe. Recommend either documenting the peer-only input contract or
  rejecting non-census inputs on peer-only walkers.

## What I verified as sound (the strong-claim audit)

- **Sharing verdicts.** The streaming two-cursor comparator
  (`sharing.rs::compare_extent_streams`) handles split-vs-coalesced
  contiguous extents, hole alignment, partial CoW splits with exact
  shared/unshared bytes, `SameInode` short-circuit, and cross-domain guard
  before physical comparison; every degenerate input I traced (gaps,
  truncation, `MAX_PAGES` overflow, inline `0x100`, encoded `0x8`) lands in
  `Unknown(UnresolvedMapping|UnsupportedMapping)`, never a false
  `FullyShared`. `FIEMAP_EXTENT_SHARED` is correctly *ignored* as evidence
  (the two-different-third-files case is pinned by a unit test).
- **Evidence vs. repair plumbing.** `renew_owned` refuses anything that isn't
  `Comparison::Equal` (no falsified diffs); renewal payload carries donor
  xattrs and applies them on the fresh inode with no stale carryover
  (falsification probes 1–2); `FullyShared`/vacuous verdicts never renew;
  `require_private_inode` repairs hardlinked `SameInode` and
  `DistinctMultiplyLinkedInode` via FICLONE without touching the donor (repo
  test + my probe).
- **Xattr mechanics.** Strict no-follow (`l*` variants, `XATTR_NOFOLLOW`),
  `ERANGE` retry with re-query, namespace-scoped stale removal
  (never deletes outside the requested namespace), `EPERM`-on-symlink →
  `Unsupported` (BestEffort keep, Require refuse), root-level xattr
  comparison at bind, per-lane demand masks with the `All`→`UserOnly`
  projection on the shared cell cache, and honest `Require` failures. My
  probes 3–4 exercised leaf + paired-dir conformance and resume.
- **Focused walk vs. write authority.** `DeclaredRole::RouteOnly` is refused
  by every mutating builder method (`reject_if_route_only` covers
  create/replace/renew/conform/remove/expand/collapse) and the mirror
  lowering refuses RouteOnly slots blocked by non-directory target entries
  and keeps donor-absent RouteOnly prefixes; `CreateIfNeeded` on a RouteOnly
  ancestor materializes only on a descendant write. `Sides` for focused
  entries derive from the live slot. I found no path where a routing prefix
  authorizes deleting unlisted siblings.
- **Publication vs. reporting.** Unpublished `PrivateStage`/`ExpandStage`
  work is counted `provisional`/`unpublished_aborted`, never
  `visible_completed`; a Tier-2 root whose `renameat2` succeeded keeps its
  published credit even when the wrapper `rmdir` fails; a failed
  publication attempt leaves the old leaf untouched; caller pruning is
  refused inside unpublished private stages. `report_snapshot` folds open
  frames without consuming the stream, and `prune_pending_children` records
  `Coverage::Partial` upward (now also for focused scopes).
- **Continuation hardening.** PartsV6 validates pending-child names as
  single normal components with exact parent-join consistency; `next_step_would_enter_pinned`
  reads the true LIFO next child; `Walker::commit` validates peer-only
  descents *before* mutating state; the `listed` runner now folds walker-lane
  failures into lane results and requires walker completion for
  `coverage.complete` — closing a real pre-existing hole where a failed
  observation could still report a complete manifest.

## What I did not cover

- `examples/correspondence/` (Pick Two / Directory Linker, separate
  workspace) — read the design and walker seams but did not run or audit
  its 7-subset oracle.
- Wave 1's recovered `recipe_observation_tests` (1,636 lines, test-only) —
  trusted as recovered invariants, spot-checked only.
- `walker_prefetch` internals beyond the seal/resume wiring; `seed_leaves`;
  `QuiescentSync` draining-pause edge cases beyond one resume scenario;
  Windows/macOS behavior beyond compile-level reasoning; the Entry-12
  allocator/syscall numbers (design gating is consistent with the claims,
  but I did not re-run `stream-guard`); performance in general.
- Full audit of the ~2,300-line `scope.rs` publication state machine — read
  the receipt paths and failure unwinds, not every transition.

## Checks performed

- `cargo nextest run` (umask 022 and 077): tree crates 123/123;
  transfer-sync + app-cli 118/118 under 022, 109/110 under 077 (A2).
- `cargo nextest run --workspace --all-features --no-fail-fast`: 302/312
  (10 failures decomposed in A2/A3).
- Scratch falsification crate (5 probes, live Btrfs): all pass; churn
  diagnostic recorded in A1. `.test-agent` scratch is isolated per the brief.
- Working-copy diff verified empty; code at review tip `ecaee57` confirmed
  identical to the working tree (only design docs differ).
