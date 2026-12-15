---
type: CorrectnessReview
title: "Replacement failures: when is the old name still there?"
description: "Round 1 A: preservation by operation, the default replacement decision, and a late-failure acceptance test."
resource: /design/overnight-review/replacement1.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a58ffeCEEyEda725tIcs"
    title: "Reconcile round-zero replacement experiments with the specification and failure ordering."
  - resource: /design/overnight-review/README.md
    title: "Round 1 A Astra questions."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    revision: 7352a3ae
    title: "Real source-open and Btrfs clone failures, staged control and wrapper snapshot."
  - resource: /design/overnight-review/correctness0.glm53m.md
    revision: e8ae7078
    title: "Claim that failed publication preserves the old leaf."
  - resource: /design/overnight-review/architecture0.gpt63a.md
    revision: 82501cc3
    title: "Injected direct and staged clone failure comparison."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    revision: 303bd85f
    title: "Independent terminal receipt checks."
  - resource: /transfer/sync/README.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Public replacement and failure promises."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: "Deliberate direct default and coupled transition design."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: eb54db01
    title: "Retirement, preparation, publication and cleanup order."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: eb54db01
    title: "Entry 12 dirty replacement control."
verification:
  method: "Reconciled prior live witnesses and independent reports with source and tests; no new suite."
  scope: "Streaming sync at ecaee572; final rename and mid-removal failures inferred, not injected."
---

# 1. What survives failure?

**A failed copy can mean either “your old file is safe” or “the name is
gone.”** On the [same Btrfs clone failure](correctness0.gpt63a.md#new-trigger-ensureshared-can-keep-renewing-without-fixing-sharing),
both runs reported zero visible completions. Staged replacement kept the old
bytes; direct replacement lost them. [Astra B](architecture0.gpt63a.md#4--keep-the-receipts-close-the-gap-between-two-physical-steps)
independently got that split with an injected fault.

The strongest evidence for [GLM A's preservation claim](correctness0.glm53m.md#what-i-verified-as-sound-the-strong-claim-audit)
is real: [C's terminal tests](outcomes0.gpt63a.md#2-what-i-would-use-today)
confirm private work can be discarded without publication, and the
[expansion test](../../transfer/sync/tests/streaming_sync.rs#L508-L558)
checks the original bytes after a child write fails. The distinction is
**which step failed**. Here is the boundary for the affected name, not
earlier siblings:

| Operation | Last safe point and what follows |
| --- | --- |
| Ordinary `mirror`, changed leaf or direct renewal | Selection failure or failure to unlink leaves the old name. [Unlink precedes installation](../../transfer/sync/src/stream/scope.rs#L1923-L1939). Even donor open can now fail with the name gone. Reproduced. |
| `AtomicStagedReplace` | [Prepare a sibling, then rename over the leaf](../../transfer/sync/src/stream/scope.rs#L1940-L1951). Preparation failure preserves the old name, as expressly promised and reproduced. An ordinary local rename refusal also leaves it there (source inference). |
| Private creation | There is **no old leaf**. Before [no-replace rename](../../transfer/sync/src/stream/scope.rs#L2086-L2143), failure leaves the final name absent or a collider intact. After successful rename, wrapper cleanup can fail with the new tree visible and credited. I reproduced the latter. `PreferPrivate` can choose visible creation up front; that can leave partial contents. |
| Expansion, leaf → directory | Preparation and staged chmod precede retirement. [Finish unlinks, then renames](../../transfer/sync/src/stream/scope.rs#L2048-L2085). If rename fails after unlink, the old leaf is gone; [cleanup](../../transfer/sync/src/stream/scope.rs#L2204-L2220) discards the stage. Inferred, not injected. |
| Collapse, directory → leaf | [Preflight refusal](../../transfer/sync/src/stream/scope.rs#L1889-L1918) leaves the subtree intact. Afterward removal can fail partway, or finish before donor open fails. I reproduced both intact refusal and complete loss on open failure. Staged leaf mode does not govern collapse. |

I qualify my warning accordingly. [RFC1](../architecture/assessment-first-rfc1.gem4nh.md)
explicitly tolerates inconsistent direct replacement (§D4), specifies
unlink then rename for expansion, and requires collapse to catch preserved
descendants before deletion. The [public contract](../../transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy)
promises non-destructive **staging**, not rollback. I found no demonstrated
breach of staged-leaf preservation. Losing a name after authorized retirement
is risky but permitted. Expansion's test comment claiming atomic replacement
overstates the implementation. Ignoring a preservation veto would instead
break authorization; [manifest narrowing](correctness0.gpt63a.md#3-focus-can-widen-into-recursive-deletion)
needs its own rule. Losing credit for successful interior deletions on a
later removal error would violate [partial progress](../../transfer/sync/src/model.rs#L125-L141)
even without rollback (inferred).

# 2. Smallest useful default change

**Default existing-leaf replacement and renewal to the already implemented
staged path.** Align [both defaults](../../transfer/sync/src/stream/policy.rs#L104-L114)
including [the mirror's explicit choice](../../transfer/sync/src/stream/policy.rs#L1597-L1608).
Keep direct opt-in for disposable targets. This costs a sibling and rename
per replacement: [Entry 12](../performance/cutover-log0.gem4nh.md), lines
1043–44, reports 40.14 versus 33.09 ms for 256 replacements. Absent
creation needn't pay it.

Opening and holding the donor early closes the unreadable-source case cheaply,
but cannot make a clone, later read, metadata write or postcheck succeed.
Staging moves those failures before retirement. It doesn't prove sharing or
protect type changes: prepare collapse's incoming leaf before dismantling;
expansion still has its two-step gap. For destructive paths, record **old
name retired, replacement pending** at unlink, clear on installation, and
surface an unfilled name on failure. Preserve successful interior removals
as they happen. This explains loss; it cannot prevent it.

**One acceptance test:** readable normal donor, different existing target
under Btrfs `+C`, default `mirror` with `ReflinkRequired`. Establish clone
incompatibility on a disposable sibling first. Require clone failure, old
target inode and bytes intact, zero installs and no stage left. This proposed
facade variant rejects an open-early-only fix. The existing
[fault hook](../../transfer/sync/src/stream/scope.rs#L2635-L2649) fires before
the real open, so moving that hook alone could make a weaker test pass.
