---
type: ExperimentBrief
title: "Wave 2 — How much failure protection can direct replacement afford?"
description: "Compare reordering, failure accounting, selective staging and optimized staged replacement before changing any default."
resource: /design/performance-safety/wave2-replacement0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Performance-first revision of the default recommendation and replay of unreadable-source failures."
  - resource: /design/overnight-review/replacement1.gpt63a.md
    title: "Which names survive each preparation, publication and cleanup failure."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: "Direct overwrite and independent private-root policy."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 7298dd65
    title: "Unlink order, staged sibling creation, file installation and collapse."
  - resource: /perf/operation/src/bin/stream-guard.rs
    revision: 7298dd65
    title: "Dirty replacement workload and verification boundary."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: eb54db01
    title: "Entry 12 timing and allocator samples."
---

# Wave 2 — How much failure protection can direct replacement afford?

[Shared rules and baseline](README.md) · Sol high D owns the production
candidate after [Wave 1](wave1-correctness0.gpt63a.md). Sol high E can
start the experiment early on an isolated copy. Compare both on the same
integrated revision before choosing defaults.

**The old copy is useful until the new one is ready.** Today ordinary
`mirror` can remove a file or a whole directory and only then discover
that the donor file cannot be opened. The smallest intervention moves
an existing operation. More expensive protection may make sense when
one failed install could cost a directory full of files.

## D · Reorder work and report actual losses

Land each behavior separately. Preserve [direct creation and the existing
publication choices](../../transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy).

1. **Open once, earlier.** For changed and renewed regular files on the
   handle-based path, move the [existing donor open](../../transfer/sync/src/stream/scope.rs#L2693-L2742)
   before [retiring the receiver](../../transfer/sync/src/stream/scope.rs#L1962-L1993).
   Pass that handle to copy, clone and fallback. Do this for the current
   operation only. Avoid a second open, permission precheck, speculative
   batch of descriptors or extra path allocation. State the separate
   behavior of symlinks and platforms with path-only clone primitives.
2. **Tell the caller what survived.** Distinguish donor-open failure,
   old name removed but installation incomplete, and publication followed
   by cleanup failure. Preserve the failing side and any secondary cleanup
   error. Build detailed diagnostics on failure. Count actual interior
   removals as they occur and restore relaxed modes on surviving directories.
3. **Protect directory-to-file collapse separately.** After authority and
   the full read-only [preflight](../../transfer/sync/src/stream/scope.rs#L1928-L1958),
   prepare the incoming leaf outside the doomed subtree before deleting
   anything inside it. Reuse sibling staging if suitable. Verify permissions,
   collision cleanup and visibility accounting. A later removal or rename
   can still fail. Measure this path independently of ordinary overwrites.

## E · Challenge the staging cost

[Entry 12](../performance/cutover-log0.gem4nh.md#entry-12--post-annealing1--opt-in-xattr--pairwise-btrfs-sharing-yqoqutxx)
reported these local Btrfs controls. They are historical, not the new baseline.

| 256 changed files | Median wall | Allocation requests | Requested bytes |
|---|---:|---:|---:|
| Direct | 33.09 ms | 6,074 | 962,308 |
| Staged | 40.14 ms | 7,098 | 1,059,076 |

The gap is 7.05 ms per batch and four allocation requests per replacement on a
[single directory of 32 → 64 byte files](../../perf/operation/src/bin/stream-guard.rs#L1618-L1673).
Find out what generalizes.

- **Fix the measuring instrument first.** The [residue check](../../perf/operation/src/bin/stream-guard.rs#L1709-L1732)
  looks for `.diff-dirs-stage-`; staged leaves use `.diff-dirs-leaf-`.
  Compare the exact expected directory contents and bytes outside timing.
  Prove the check catches a leftover and preserves legitimate lookalike names.
- Use the cover's `stream-guard` commands with `--suite dirty`. Retain
  the tiny-file control. Add scattered replacements, a mostly clean tree,
  larger incompressible files, clone-required and byte-copy runs. Include
  clean and fresh controls. Measure actual syscalls, allocations, CPU and
  peak open descriptors as well as wall time.
- Compare unchanged direct and staged implementations, D's reordered
  direct path, and isolated staging improvements. Start with reusable
  [name and path storage](../../transfer/sync/src/stream/scope.rs#L2623-L2651).
  Try directory-relative operations only if evidence points there. Preserve
  exclusive creation and collision handling. Rename replaces an unlink in
  the sequence; equal syscall counts need not mean equal filesystem cost.
- Optional investigation: can atomic exchange improve a type transition?
  Account for unsupported filesystems, the displaced object, its cleanup
  and failure credit. Keep this experiment independent of ordinary staging.

## Joint acceptance and decision

| Inject or arrange | What must be observable |
|---|---|
| Unreadable donor, ordinary user | Earlier open preserves the old file; prepared collapse preserves the old subtree. |
| Readable donor, real incompatible Btrfs clone | Establish incompatibility on a disposable sibling. Staged mode preserves old inode and bytes. Direct mode must report any loss. |
| Late copy, attribute, postcheck or rename failure | Check final name, content, modes, stage residue, failed side and prior visible work. Never count an unpublished install as visible. |
| Second interior removal fails under a read-only parent | First deletion credited; surviving names, restored mode and any cleanup failure match the report. |

The [existing injected clone fault](../../transfer/sync/src/stream/scope.rs#L2674-L2688)
fires before the real open. Moving only that hook cannot prove late-failure
protection. Use real operations where supported and label simulated cases.

Recommend separately for ordinary replacement, equal-file renewal and
type changes. Prefer earlier open if the fast path holds. Prefer staging
for high-consequence collapse if the cost stays local. Retain the direct
default unless matched evidence justifies changing it. Include JW's
[explicit choice](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L601-L608)
in the decision: a library default change alone will not reach it.
