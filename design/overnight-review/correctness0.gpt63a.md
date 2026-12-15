---
type: CorrectnessReview
title: "When a narrower question still changes the wrong file"
description: "Round 0 A: reproducible data-loss, authority, coverage and reporting cases in the overnight diff-dirs build, with controls and regression targets."
resource: /design/overnight-review/correctness0.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a58ffeCEEyEda725tIcs"
    title: "Independent review, source tracing and public-API experiments on owned Linux/Btrfs fixtures."
  - resource: /design/overnight-review/README.md
    title: "Shared brief and correctness assignment."
  - resource: /README.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Comparison, trust and coverage contract."
  - resource: /transfer/sync/README.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Mutation, publication, partial failure and continuation contract."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Build handoff and repair claims under review."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Required authority, evidence and receipt examples."
  - resource: /design/architecture/post-013-fronts-response0.gpt63a.md
    title: "Limits on widening acquisition and on treating equality as proof."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    title: "Prior refusal, pruning and resume counterexamples."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: eb54db01
    title: "Entries 9–12: measured paths and receipt claims."
  - resource: /tree/inspect/src/observation.rs
    revision: eb54db01
    title: "Declared roles, admission and evidence."
  - resource: /tree/compare/src/walker.rs
    revision: eb54db01
    title: "Coverage, snapshots and finalization order."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: eb54db01
    title: "Actual writes, publication and cleanup."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: eb54db01
    title: "Slot selection and auxiliary repair policies."
verification:
  method: "Compared checkout to the review pin, inspected code and tests, and ran standalone offline Rust callers with file-comparison on Linux/Btrfs."
  scope: "Selected serial public-API paths, real permission and clone failures, an injected wrapper cleanup failure, and in-memory PartsV6 round trip."
---

# What I would trust after the rebuild

**Keep the read-only machinery. Hold off on using focused writes or automatic
metadata and sharing repair on valuable trees.** I asked for two already
identical files to share disk space. On one Btrfs target the writer reported
success twice, copying the file each time without sharing a single byte.
Requiring a real clone made it report the error, but **the good target was
gone**. Changing only replacement to staged preserved the file.

There is also a default-path hazard: ordinary `mirror` can remove a whole
directory before finding out that it cannot open the incoming file. It
predates this work. The new repair paths give it new ways to matter.

I reviewed `ecaee572f63da58dd7e8737cbeec86903081d6fb` (code `eb54db01`)
against `f0c6a150`. Below, **reproduced** means I checked the public return
and relevant disk state on stable, unprivileged, disposable Linux/Btrfs trees.
Confidence is high for those observations. I flag where the intended policy
is less clear or where I only traced code. `S` is the donor, `T` the target.

## 1. A replacement can destroy the working copy before preparation succeeds

**Reproduced · inherited · ordinary `mirror(S,T,Copy)`**. Make `S/a` a
regular file of different size, then `chmod 000 S/a` as its ordinary owner.
Stat still works. Run separately with these two starting targets:

| Before | After `copy_file: PermissionDenied` | Returned `Failure` |
| --- | --- | --- |
| `T/a` is a file | `T/a` absent | `planned=1`, all completed counts zero |
| `T/a/old` exists | `T/a` and `old` absent | `planned=2`, one file and one directory removed, zero installed |

Both failures pointed to **`T/a`**, though opening **`S/a`** failed.
[Direct replacement](../../transfer/sync/src/stream/scope.rs#L1923-L1952)
unlinks first. [Collapse](../../transfer/sync/src/stream/scope.rs#L1889-L1918)
checks the target, removes it bottom-up, then calls the installer. Only
[there](../../transfer/sync/src/stream/scope.rs#L2654-L2678) does the source
open. [Facade error projection](../../transfer/sync/src/facade.rs#L419-L445)
prefixes the relative name with the target root. `AtomicStagedReplace`
protects leaf-over-leaf preparation; `Collapse` carries no such mode.

This is an avoidable failure window within the documented nontransactional
model. [Progress](../../transfer/sync/src/model.rs#L15-L32) counts replacement
as installation, so zero installations is correct but tells you nothing about
whether the old name survived. Test both rows plus a failed clone. Open and
hold the donor before retiring anything; prepare the incoming leaf in a
sibling slot before destructive collapse. Preserve the failing side and
report a retired-but-unfilled name separately. A later publication error
still needs its own disposition.

**Further risk, inferred:** [collapse removal](../../transfer/sync/src/stream/scope.rs#L3056-L3168)
accumulates chmods and successful deletions in locals returned only on
success. A second unlink failing after a first success loses that progress
at `remove_res?`; a surviving relaxed directory has no restoration owner.
Wave 4 made the *planned* count survive this case. The newer `RemoveDir`
permission fix is on another path. Inject failure on the second unlink
under `0550`; require the first deletion, surviving name, original mode and
any restoration error to agree with the report.

### New trigger: `EnsureShared` can keep renewing without fixing sharing

**Reproduced · opt-in, Linux `file-comparison`**. On one Btrfs mount create
empty `T`, apply `chattr +C T` (no CoW for new files), then independently
write the same 32,768 incompressible bytes to `S/a` and `T/a`, equal mtime.
`probe_pair_sharing` returned `DistinctPrivateInode`, `NotFullyShared`
with 0 shared bytes. Use `EnsureShared { require_private_inode: true,
on_unknown: Keep }`. Each row starts fresh:

| Copy and replacement | Result | Independent follow-up |
| --- | --- | --- |
| `Copy` (scope default), direct | `Completed`, one renewal, one copy | Still 0 shared; identical result on run two |
| `ReflinkOrCopy`, direct | Same | Same |
| `ReflinkRequired`, direct | `Failed`, `reflink_file` EINVAL, zero visible completions | `T/a` missing |
| `ReflinkRequired`, staged | Same error | Old bytes intact |

On ordinary CoW directories both `ReflinkRequired` **and `Copy`** reached
`FullyShared` here and made zero second-run renewals. Neither a copy count
nor a successful renewal tells you the physical result. This counterexample
uses a **known negative**, independent of compressed/inline `Unknown`.

[Selection](../../transfer/sync/src/stream/policy.rs#L1825-L1855) turns a
negative into ordinary `renew_owned`; [execution](../../transfer/sync/src/stream/scope.rs#L1829-L1842)
uses the lane's [copy/fallback policy](../../transfer/sync/src/stream/scope.rs#L2683-L2713)
without verifying the new relation. The [handoff's repair sequence](../architecture/overnight-session-assessment0.gem4cm.md) (lines 142–162)
is conditional. Keep the [pair probe](../../tree/inspect/src/sharing.rs#L448-L539);
make strict repair stage, re-probe and refuse before replacing on a negative
or inadequate proof. For best effort, expose attempted versus established
sharing. Use the four rows above as the regression matrix.

## 2. Xattr repair can edit the donor and return success

**Reproduced · new · `Require(UserOnly)`; sharing disabled.** Give `S/a`
and `S/b` identical bytes and timestamps, with `user.tag=red` and `blue`
respectively. Hardlink `T/a` to `S/b` and `T/b` to `S/a`. Roots are disjoint;
no external writer or symlink is involved. `Completed`, `xattrs_conformed=2`.
The target now reads red/blue; **the donor now reads blue/red**.

Even forbidding aliases across roots is insufficient: with only `T/a` and
`T/b` linked to each other, both initially untagged, I got `Completed`, two
conformances and **blue/blue**. The first repair was undone by the second.

[Equal-leaf selection](../../transfer/sync/src/stream/policy.rs#L1853-L1878)
captures both desired sets before execution. [In-place application](../../transfer/sync/src/stream/scope.rs#L2798-L2835)
tries the writes **before** checking `nlink`; that check only protects a
chmod retry after permission denial. No-follow does not isolate an inode.
The [single-link tests](../../transfer/sync/tests/streaming_sync.rs#L6862-L6971)
rightly protect the cheap path. Add both alias cases and a link to an
excluded sibling. Require privacy before the first in-place change; otherwise
refuse or explicitly authorize a private replacement. Check every final
name and the donor, not just syscall successes.

**Separate configuration gap, reproduced:** setting `Require(UserOnly)` on
`MirrorEffectPolicy` alone copied the leaf tags but skipped the donor root's
`user.tag=root`. [Root binding](../../transfer/sync/src/stream/mod.rs#L387-L435)
uses only `ScopeOptions`; [entries](../../transfer/sync/src/stream/policy.rs#L1672-L1681)
prefer the enabled effect setting. Test each setting alone and in conflict;
use one effective rule or explicitly distinguish root and entry policies.

## 3. Focus can widen into recursive deletion

**Reproduced · new manifest combinations with default mirror effects.**
`S/a` is a file, `T/a/hidden` a local file. Set root input to
`PhysicalSubtree` and explicitly narrow `a` to
`Focused([route_only("hidden", true, true)])`. The route-only leaf
should block traversal if reached. Result: **`Completed`, `Complete`,
one file removed**, `T/a` now the donor file. As a control, a
`mirror_checked` refusal on `hidden` stopped collapse and preserved it.

The [nearest override](../../tree/inspect/src/observation.rs#L491-L578)
works on ordinary descent. `Collapse` instead starts [a new physical
preflight](../../transfer/sync/src/stream/scope.rs#L2973-L3014) and
[physical removal](../../transfer/sync/src/stream/scope.rs#L3065-L3074).
The adapter rebases policy callbacks, but neither walk receives the manifest.
The new checks are real; they cannot enforce restrictions they never see.

**A second route to the same loss:** declare `a` twice at root, as
`route_only("a", true, true)` and `endpoint("a", true, false)`, with
`a → Exact([])`. Alone the first refused and the second kept the target.
Together, in **either order**, the operation succeeded and deleted `hidden`.
[Duplicate merging](../../tree/inspect/src/observation.rs#L2974-L2983)
ORs the lookups and promotes the whole result to `Endpoint`. Only the route
requested target evidence. The [slot guard](../../transfer/sync/src/stream/policy.rs#L931-L949)
now sees an ordinary endpoint.

The observed effects are certain; **whether an endpoint implicitly owns
every descendant on type change is underspecified**. I would block these
combinations until explicit. Reject conflicting duplicates or preserve
endpoint authority independently of lookup union. Keep a full physical
census for collapse, but require every destruction to be covered by the
original intent, refusing an incompatible narrowing before removal. Test
both cases against a deliberately unrestricted collapse. Neither finding
requires changing the simple [two-receiver `docs/` case](../../transfer/sync/tests/streaming_sync.rs#L4930-L5005).

## 4. A partial question can come back clean or complete

**Reproduced · new focus/report interaction.** Two independent failures:

* A paired read-only `SyncStream` lane with `collect_observed_summary=true`,
  `T/hidden` and root `Exact([])` returned `last_coverage=Partial { pruned_children: 0 }`
  **and `observed.is_clean() == true`**. [Read-only finish](../../transfer/sync/src/stream/mod.rs#L1095-L1140)
  saves coverage but only the writer marks the summary scoped. [Clean](../../tree/compare/src/model.rs#L59-L87)
  is a full-root claim. Project coverage for both lanes; assert the result
  alongside a full physical control that finds `hidden`.
* With paired `docs/`, only `T/docs/hidden`, root `PhysicalSubtree` and
  `docs → Exact([])`, stop after root group, docs group, docs finish.
  Continue directly: root **Partial**, scoped summary. Resume the emitted
  `PartsV6` with the **same** policy and manifest: root **Complete**,
  `observed=None`. No input changed. [Finish propagates](../../tree/compare/src/walker.rs#L1740-L1763)
  the child's focused bit, but [snapshot](../../tree/compare/src/walker.rs#L1143-L1183)
  omits it and [resume](../../tree/compare/src/walker.rs#L1302-L1313)
  reconstructs only the open directory's own focus. [Lane restoration](../../transfer/sync/src/stream/checkpoint.rs#L692-L727)
  also drops the summary. Persist reduced partiality, and retain the requested
  summary or explicitly limit its lifetime. Compare every quiescent cut to
  uninterrupted execution, especially after the last narrowed child closes.

Another reason to qualify `observed`: I compared `one` against `two` with
equal size and mtime using `exact_bytes()`. It correctly found and replaced
the difference, but reported comparator **`diff-dirs.stat-key`**.
[Binding](../../transfer/sync/src/stream/mod.rs#L573-L581) hardcodes it.
Only claim an identity established by the selected recipe(s). Ordinary
stat-key facade calls really do use that predicate.

## 5. A snapshot can report success after a known publication error

**Reproduced · new snapshot over inherited deferred failure.** Use an absent
target under `0755`, one donor file, `RequirePrivate` and
`inject_wrapper_cleanup_error("", …)`. Stop immediately after the second
`step_once` (root finish). The file was visible, `published_roots=1`,
`visible_completed=2`, and the snapshot had a `remove_private_wrapper`
primary effect error **alongside `Completed` and `policy.satisfied=true`**.
Draining gave `Failed` with the same correct visible credit. The stream
was pinned at the bad snapshot; hard pause did not certify it.

[Walker marks the root completed](../../tree/compare/src/walker.rs#L1736-L1738)
before finalization. [Failure is queued](../../tree/compare/src/walker.rs#L717-L725)
until [the next pull](../../tree/compare/src/walker.rs#L1558-L1564);
[snapshot](../../transfer/sync/src/stream/mod.rs#L1253-L1293) trusts the
old outcome. Settle the failure before returning the step. Extend the
[existing drained test](../../transfer/sync/tests/streaming_sync.rs#L5435-L5486)
to inspect this boundary too.

**Also reproduced:** after root and `p` groups for absent route-only `p`
and reopened `p/a`, both existed, but snapshot showed one copy, zero
directories, one visible completion. Finish correctly added the directory.
[Lazy credit](../../transfer/sync/src/stream/scope.rs#L1165-L1185) waits
for finish/cleanup; the [snapshot fold](../../transfer/sync/src/stream/scope.rs#L973-L1009)
doesn't peek at it. Include unclaimed materializations without consuming
them; two snapshots followed by finish should agree, counting `p` once.

## 6. Smaller wrong answers at the read-only boundary

* **Peer-only, reproduced.** One peer containing `a`, `ObserveAll`:
  `TargetCensus` yielded `NotRequested / NotAssessed`, mirror preview empty.
  `bind_peers_with_config(..., WalkerConfig::default())` uses `Physical`:
  **`Observed(Absent) / Different`, preview `RemoveLeaf`**. No write took
  place. [Root binding](../../tree/compare/src/walker.rs#L929-L980) knows
  there is no donor; [physical slots](../../tree/inspect/src/observation.rs#L2776-L2780)
  lose that distinction. Carry peer-only through entry classification.
  [Parity tests](../../tree/compare/src/walker_tests.rs#L1617-L1675)
  compare names, membership and work; compare the views and previews too.
  [Directory Linker](../../examples/correspondence/src/linker.rs#L267-L275)
  explicitly uses the sound census case.
* **Source-only request, reproduced.** With identical `a` on both sides,
  `endpoint("a", true, false)` correctly caused no write, but the summary
  reported one **added** file. [Classification](../../tree/inspect/src/observation.rs#L3500-L3568)
  handles unrequested donor, not unrequested target; [summary](../../transfer/sync/src/stream/mod.rs#L1372-L1405)
  turns that into an addition. The asymmetric verdict predates RFC2.
  Assert `NotAssessed` and zero additions in both request permutations.
* **Pick Two specimen, reproduced.** Master contains only a five-byte
  `README`, two empty drives, choose both with `OneBasePerProject`.
  Dense and sparse both settled at five bytes/one file, then rejected
  their own witnesses with `CorruptSpool("missing project base for \"\"")`.
  [Pricing includes loose root files](../../examples/correspondence/src/pick_two.rs#L799-L815);
  [base assignment](../../examples/correspondence/src/pick_two.rs#L375-L382)
  omits their empty project key, which [construction requires](../../examples/correspondence/src/pick_two.rs#L628-L638).
  Give loose files a base or refuse this domain up front. Test actual
  post-unplug construction, including a withheld root cell. The original
  three-project fixture need not fail.

## Evidence limits

I ran standalone `cargo run --offline` witnesses in ignored project scratch,
not the full matrix. I checked the [recovered EOF assertions](../../tree/inspect/src/recipe_observation_tests.rs#L769-L828),
[listed no-replace branch](../../transfer/sync/src/listed/walker.rs#L242-L300)
and the [three terminal receipt tests](../../transfer/sync/tests/streaming_sync.rs#L5278-L5649)
by inspection; the live checks above targeted adjacent failure boundaries.
The [Entry 12 64-file trace](../performance/cutover-log0.gem4nh.md) (lines 1084–1099)
is fresh-absent: it cannot exercise an equal-pair repair. I did not test
parallel schedules, other OSes, hostile mutation, crash recovery, external
consumers or every policy combination. These findings concern the named
callers and conditions, not a claim of observed loss in a user's workspace.
