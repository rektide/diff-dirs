---
type: ReviewAddendum
title: "Lens A round 1 — the engine can lie: union-promoted routes and hardlinked donors"
description: "Round-1 answers: independent reproductions of Astra's focused-union bypass (both recipes) and cross-hardlinked donor xattr corruption; the RouteOnly and alias guards named; peer-binding writer reachability settled with severity revised down."
resource: /design/overnight-review/boundaries1.glm53m.md
status: draft
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a31ffekbEAGyxvRwBe3r"
    title: "Lens-A reviewer round 1: boundary reproductions against Astra A/B round-0 claims; revises round-0 conclusions."
  - resource: /design/overnight-review/correctness0.glm53m.md
    revision: e8ae7078
    title: "This reviewer's round-0 assessment being revised."
  - resource: /design/overnight-review/architecture0.gpt63a.md
    title: "Astra B §1 (union invents write authority) — reproduced here."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    title: "Astra A §2 (cross-linked donor) and §6 (peer-only boundary) — reproduced and settled here."
---

# Lens A round 1 · `boundaries1.glm53m.md`

In plain language: **I was wrong that the engine cannot lie.** Two of Astra's
cases reproduce exactly on my own disposable trees, and one rewrites the
*donor* — the source of truth — while reporting success. My round-0 probes
never aliased inodes and never declared one name twice, so the guards I
mapped per-slot were never asked about combinations. The one warning I
overshot (peer-binding "delete everything") turns out unreachable through any
shipped writer; the misleading surface is real but read-only.

## 1 · Both cases reproduce; the guards they slip past

**Focused-union bypass (Astra B §1, A §3) — reproduced, both recipes.**
Donor empty, `T/a` a regular file, root manifest
`Focused([route_only("a", true, true), endpoint("a", false, true)])`:

| Declaration | Outcome | Disk |
|---|---|---|
| `route_only` alone | Failed: "routing-only prefix blocked by non-directory target entry" | `a` survives |
| `endpoint("a", false, true)` alone | Completed, 0 removals (`NotRequested` never deletes) | `a` survives |
| **Both, either order** | **Completed, `files_removed=1`** | **`a` gone** |

The A §3 collapse variant also reproduces: `route_only("a", true, true)` +
`endpoint("a", true, false)` with `a → Exact([])` deleted `T/a/hidden` and
replaced `T/a` with the donor leaf, `Completed`.

**Guard present:** per-slot RouteOnly enforcement —
`SelectionBuilder::reject_if_route_only`
([`policy.rs` lines 931–949](../../transfer/sync/src/stream/policy.rs)) and
the RouteOnly arms in `MirrorEffectPolicy::select` (lines 1685–1745). **How
it gets past:** Focused union normalization
([`observation.rs` lines 2974–2984](../../tree/inspect/src/observation.rs))
ORs `source_requested`/`target_requested` across duplicate declarations of
one name and promotes the role to `Endpoint` whenever *any* duplicate is an
endpoint. The merged slot looks legitimate — a full endpoint whose source
was requested — so the donor lookup runs, the empty donor yields
`Observed(Absent)`, and mirror's remove arm fires. Individual entries
validate correctly (my controls); **combination** defeats the contract, in
both orders. The inherited `Exact` last-wins merge sits in the same function.

**Cross-linked donor (Astra A §2) — reproduced; this retracts my headline.**
`S/a`, `S/b` identical, `user.tag` red/blue; `T/a` hardlinked to `S/b`, `T/b`
to `S/a`; `Require(UserOnly)`, sharing disabled. Result: `Completed`,
`xattrs_conformed=2`, and the donor flipped — `S/a` now **blue**, `S/b` now
**red**. The self-aliased variant reproduces too (T/a and T/b one inode:
final `blue/blue`, second conform undoes the first, report says two
conformances), as does the effect-policy-only root gap (leaf tags copied,
donor-root `user.tag` skipped, `Completed`).

**Guard present:** `apply_xattrs_in_place`'s `nlink == 1` check
([`scope.rs` lines 2801–2835](../../transfer/sync/src/stream/scope.rs)) —
but it runs *only* inside the `PermissionDenied` retry, after the write was
attempted, and checks the target's link count, not whether the target inode
*is* the donor's or a pending sibling's. No-follow does not isolate an inode;
no donor-vs-target `(dev, ino)` check precedes an in-place write, so the
aliased writes simply succeed. New in Stage 2 for xattrs; inherited for
`ConformMetadata` chmod (present at `f0c6a150`). Notably, Stage 3's sharing
probe *detects* this exact situation (`InodeRelation::SameInode`) and
privatizes on demand — the two overnight features disagree on hardlinked
targets; the safe order (xattrs applied after a `require_private_inode`
renewal, which my round-0 probe 1 verified) holds only when sharing is on
with that flag.

**Confirmed/retracted from round 0:** all positive results stand (renewal
xattr reapply, in-place conform, resume, churn) — now scoped explicitly to
unaliased inodes. I retract "could not make the engine … lose data": the
cross-link recipe is donor data loss plus a false success report, the worst
class in my own taxonomy. I qualify "no path where a routing prefix
authorizes deleting unlisted siblings": per-slot true, false under
duplicate union.

**Smallest decisive regression/decision:** (a) union — reject conflicting
duplicates of one name during normalization, in both orders (and decide the
`Exact` last-wins case); test: the table above. (b) alias — refuse in-place
xattr/metadata conformance when the target inode is linked (`st_nlink > 1`)
or is the donor's inode, offering renewal instead; test: Astra's recipe
asserting donor xattrs and every final name unchanged. Both are written as
passing reproductions in my scratch (`tests/boundaries.rs`); inverting the
assertions makes them regressions.

## 2 · Peer binding: no reachable writer — severity revised

**No built-in writer is reachable from peer binding.** The peer-only surface
is exactly `Walker::bind_peers` / `bind_peers_with_config`
([`walker.rs` lines 929–1062](../../tree/compare/src/walker.rs)) — a
read-side Walker. Every writing entry point binds a donor root:
`SyncStream::bind` and `QuiescentSync::bind`/`resume`
([`checkpoint.rs` lines 571–579](../../transfer/sync/src/stream/checkpoint.rs)).
The guard making my A6 unreachable is the bind-time side/operation
agreement ([`mod.rs` lines 532–571](../../transfer/sync/src/stream/mod.rs)):
a `WriteOperation::Mirror` writer admitted without `sides.source` is
rejected at bind; `Clear` writers are pinned to target-only, whose removal
*is* the explicit contract. Astra A §6 and my new probe agree on what
remains: with `Physical` input the peer-only walker classifies the donor as
`Observed(None=absent)`/`Different` and the **public**
`SelectionBuilder::preview` projects `PlannedAction::RemoveLeaf` — a
misleading read-only projection (no write occurred in either run), plus the
inherited classification wart. I retract A6's "delete everything" hazard
framing: it needs a caller-built executor outside the library. The
recommendation stands as doc/validation work — reject non-census inputs on
peer-only walkers or carry peer-only through classification — with Astra's
parity test (compare views *and* previews, census vs physical) plus one test
pinning the bind guard: a custom `ObservationPolicy` admitting a TARGET_ONLY
mirror writer must fail `SyncStream::bind`.

Checks: six targeted scratch tests only (per the brief); no workspace suite.
Round-0 document and evidence unchanged.

