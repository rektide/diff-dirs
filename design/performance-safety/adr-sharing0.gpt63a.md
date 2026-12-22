---
type: ArchitectureDecisionRecord
title: "OPEN — Should success mean verified repairs or a shared payload?"
description: "A Btrfs counterexample through jw reseed, a lost public verification obligation, and a choice of scope, cost and authority for donor sharing."
resource: /design/performance-safety/adr-sharing0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d60633723ffejQTzKp7y91DBG3"
    title: "Independent review, public SyncStream and fixed-release jw experiments, and open decision proposal."
  - resource: /design/performance-safety/README.md
    title: "Stable-tree and performance constraints."
  - resource: /design/performance-safety/wave3-sharing0.gpt63a.md
    title: "Distinguish comparison, privacy, extent evidence and repair."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    revision: 19e26b6a847ffac56c143878459a82efd98a9fa2
    title: "Fixed pair, default release binary digest and disabled-path recheck."
  - resource: /design/performance-safety/wave4-perf-review0.gem4nh.md
    title: "Earlier candidate's matched ordinary-phase measurements and ioctl traces."
  - resource: /design/performance-safety/wave4-correctness-review0.gem4nh.md
    title: "Earlier candidate's two-file JW success and unavailable-build counterexample."
  - resource: /design/comparison/reflink0.gpt6a.md
    title: "Earlier clone-or-proven retention proposal and its distinct tracked handoff."
  - resource: /doc/consumer/jj-waltz.md
    title: "Ordinary payload and native ownership boundaries."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 9344c7a3afdbdbd526b48c3cc7df7470a881332b
    title: "Compared selection, decision capture and validation with 8a5ca92ccd48ce0fe3914ce4a29885b8a760393c."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 9344c7a3
    title: "Direct and staged outcomes and verification obligations."
  - resource: /tree/inspect/src/observation.rs
    revision: 9344c7a3
    title: "Pair eligibility, including unequal-length return."
  - resource: /tree/inspect/src/sharing.rs
    revision: 9344c7a3
    title: "Pairwise observation, inode identity, cache and fresh probes."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: b328ba138636b949135039be5c19278576c7656c
    title: "Consumer selection, preview and lane projection."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs"
    revision: b328ba13
    title: "Resolution, admission, native work and ordinary ordering."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs"
    revision: b328ba13
    title: "Public JSON and text reports."
verification:
  method: "Read both pinned trees; exercised a small external Rust caller and a digest-matched default release CLI on local Linux Btrfs compress=zstd:5. No timing runs."
  scope: "Stable disposable files, one receiver; cost and multi-receiver evidence attributed to earlier reviews."
---

# OPEN — Should success mean verified repairs or a shared payload?

**Proposed, unresolved.** I got `jw reseed --sharing ensure-renew-private-unknown`
to return **complete** while leaving the selected file hardlinked to a name
outside the workspace. With the default comparison, the same request replaced
the file successfully, then **failed on the next identical run**. These are
different consequences of asking a repair hook to stand for a final condition.

**My recommendation:** keep optional, selective **repair** in the existing
sync walk. Name its stronger variant **verify repairs**. Reserve **ensure** for
an explicit set of files for which the caller requires positive evidence, and
only offer that promise with complete accounting. I would ship the narrower
contract first. Keep normal reseeds free of extent probes. The owner choice is
whether an unsupported layout should make delivery fail even when all requested
bytes were installed. Neither the [Wave 3 brief](wave3-sharing0.gpt63a.md) nor
the [Wave 4 recommendation](wave4-decision0.gem4nh.md) resolves that choice.

## What happened on the fixed pair

Provider `19e26b6a` is documentation above `9344c7a3`; consumer `b328ba13`.
I used the [recorded default release binary](wave4-decision0.gem4nh.md#h-r1-performance-recheck-on-the-fixed-pair-9344c7a3--b328ba13)
(SHA-256 `052a577b0fde489972303704986001d31834d366c129adbb7304eff90e2a8e66`).
Both workspaces inherited the same tracked `.gitignore` containing `cache/`
before putting files in it. One donor `cache/x` held 64 `d` bytes; the
receiver's held 63 `r` bytes, with another hardlink outside both roots. Both
files had exactly the same mtime and were synced to disk.

From the donor, run the following in order with the extra options in the table:

```sh
jw reseed worker --from "$PWD" --copy-ignored cache --allow-unbookmarked \
  --sharing ensure-renew-private-unknown --format json
```

| Extra options | Observed command result | File and ordinary report |
|---|---|---|
| `--refresh-check mtime --dry-run --inspect` | 0, planned | `cache` selected, one equal leaf, zero replacements, zero sharing probes. |
| `--refresh-check mtime` | 0, complete, `satisfied: true` | One equal, zero probes, zero unknowns, zero installs. Still 63 bytes, **same inode as outside**, link count 2. |
| None (default `mtime,size`) | 0, complete | One different, one ordinary reflink, **zero** sharing probes. Now 64 donor bytes, distinct inode, link count 1. |
| None again | 1, failed, native established, ordinary partial | One equal, `Unknown(Inline)`, one renewal installed, one fresh probe, one unmet, zero verified. Donor bytes in place. |

The first fixture attempt lacked the receiver ignore rule; native retirement
removed the receiver file before ordinary work. The table uses the corrected
fixture; the distinction matters whenever comparing live preview to execution.

Why these results are possible:

* JW passes [the selected stat checks](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L258-L266)
  to a [comparison that can omit size](/tree/inspect/src/comparison.rs#L257-L271).
  The [pair probe](/tree/inspect/src/observation.rs#L2473-L2533) returns `None`
  for unequal lengths, **before** reporting even the link relation.
  [Selection](/transfer/sync/src/stream/policy.rs#L654-L700) turns that into
  `NotApplicable`, outside both unknown handling and accounting. This is a
  privacy hole even if one accepts the weaker content comparison. No outside
  write was observed; the retained names still couple future edits.
* [JW's equal branch](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L788-L853)
  and [the built-in mirror](/transfer/sync/src/stream/policy.rs#L2795-L2837)
  consult sharing only for equal pairs. Missing, mismatched and type-changing
  installations take the ordinary writer. A successful required clone is an
  operation receipt. Its destination may still yield no interpretable data map.
* JW uses [direct replacement](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L601-L607).
  [Direct verification](/transfer/sync/src/stream/scope.rs#L2082-L2193) follows
  visible installation; failure reports `InstalledVerificationUnmet`.
  The provider's staged option checks the sibling **before** rename and can
  preserve the old leaf instead. Neither rolls back earlier files or native work.

## A second gap: a custom caller can lose the check entirely

I ran an external Rust caller against the pinned provider with `file-comparison`,
`ObserveAll`, one sequential `SyncStream` writer, `ReflinkRequired`, staged
replacement and two independent stat-equal 64-byte inline pairs. The custom
`EffectPolicy::select` used the public API as follows (error handling elided):

```rust
let policy = SharingPolicy::EnsureShared {
    require_private_inode: true, on_unknown: UnknownSharingAction::Renew,
};
b.validate_sharing_policy(policy, false)?;
let mut jobs = Vec::new();
for i in 0..b.len() {
    let decision = b.decide_equal_file_sharing(i, policy)?;
    jobs.push((i, decision.renew_reason().unwrap())); // both Unknown(Inline)
}
for (i, why) in jobs {
    b.renew_owned(i, ReplaceMode::AtomicStagedReplace, why)?;
}
```

**Observed:** two unknown observations, **completed**, two changed receiver
inodes and `files_reflinked=2`, but zero sharing installs, verification probes
or unmet obligations. Reversing the jobs failed on the first verification
before publication; the built-in immediate policy also failed before publication.
Both controls left both inodes intact.

The [helper stores just one pending plan](/transfer/sync/src/stream/policy.rs#L680-L699).
Decision B overwrites A. Renewing A [takes and filters out B](/transfer/sync/src/stream/policy.rs#L1923-L1943).
The writer receives two ordinary renewals. The built-ins and JW consume each
decision immediately; this particular failure is **not** evidence against their
current ordering. It is a blocker for relying on the exported helper's
“subsequent renewal” contract. `8a5ca92c` had inline mirror selection and no
fresh verification; the [new split](/transfer/sync/src/stream/policy.rs#L86-L113)
is meaningful, but its obligation must travel with the operation.

**Proposed fix boundary:** make the builder decide and enqueue a sharing renewal
in one call, returning the observation and whether the caller still owes a
keep/attribute choice. Keep a pure probe for audit. If deferred decisions are
needed, store obligations by lane/group/slot only for active repairs and reject
lost or mismatched obligations at seal. Validate the writer's copy rule there,
not by convention in each custom caller. A reason string is not a proof token.
Test both orderings, ordinary renewals interleaved, and preview parity.

## Three promises worth separating

1. **Refresh from an authoritative donor.** Equality is the selected heuristic.
   In a separate control I changed one byte in each of two independent random
   64 KiB copies, keeping size and mtime. With `EnsureShared`, private + keep
   unknown, the mirror observed two negatives, replaced both differences with
   donor bytes and verified both. Legitimate mirror behavior; a user expecting
   “just save space, preserve my bytes” needs a different operation. For that
   operation require actual byte equality before replacement, preserve receiver
   metadata by contract or refuse, and require explicit write authority. A
   different map alone says nothing about content inequality.
2. **Private receiver.** Distinct from donor and exactly one receiver link.
   Check this independently of size, extent support and size filters, using
   prepared identity/link facts where sound. An outside link matters even if
   every data byte is shared. A privacy-only mode need not pay FIEMAP costs.
   In my two-inline-hardlink control, private + keep unknown split both, with
   two fresh probes, **zero unknown kept, zero verified, zero unmet**. The
   [verifier accepts private + still unknown](/transfer/sync/src/stream/scope.rs#L3094-L3146)
   for that case. It did not establish shared storage.
3. **Shared with this donor.** Same length, matching holes and matching Btrfs
   addresses at each corresponding allocated logical offset in one live
   [layout domain](/tree/observe/src/layout.rs#L13-L25), under stable, nonhostile
   trees. [Empty and all-hole pairs are vacuous](/tree/inspect/src/sharing.rs#L301-L361);
   do not credit shared data for them. A hardlink can satisfy this alone.
   Neither a generic shared flag nor clone history identifies the pair. Evidence
   is for this observation/publication, not after subsequent writes, across
   arbitrary pauses, or a measure of disk space freed.

The [earlier tracked proposal](/design/comparison/reflink0.gpt6a.md#what-the-filesystem-can-establish)
had another useful goal: retain proven pairs **or obtain a required clone** at
native handoff. Call that “clone or retain proven.” It can succeed on compressed
data without certifying the physical result. Do not extend an ordinary-payload
option to [tracked adoption](/doc/consumer/jj-waltz.md#current-contextual-adoption),
link-owned paths, unselected siblings or the final workspace by implication.

## Where to pay

These are **prior measurements**, not estimates from my fixtures. [Wave 4 H](wave4-perf-review0.gem4nh.md)
used `2b44690e` + `f60e978d`, Linux Btrfs `compress=zstd:5`, four rotated
rounds, two receivers. Paired deltas below are in the ordinary phase, not
whole-command speedups. The [fixed-pair recheck](wave4-decision0.gem4nh.md)
covered **disabled** sharing, not a rerun of the opt-in matrix.

| Receiver workload | Cost over disabled | Useful evidence |
|---|---|---|
| 4,096 tiny inline files | +204 ms best effort; +199.5 ms verify | All unknown, no repairs. |
| 512 already shared × 64 KiB incompressible | +31.5 / +32.5 ms | All positive, no writes; even the quiet repeat pays to observe. |
| 512 independent × 64 KiB incompressible | +99.5 / +146 ms | 512 installations; only the latter verified 512. Marginal verification +46.5 ms, about 91 µs/repair. |

Observation took 768 FIEMAPs on that last fixture (256 donor + 512 receiver);
verification added 1,024 plus 2,048 filesystem/subvolume identity ioctls.
The [fresh probe](/tree/inspect/src/sharing.rs#L669-L695) deliberately starts
over. Reusing pre-write data would change that promise. One fresh donor map
per stable post-write cohort would mean **N+1**, not N, endpoint maps instead
of 2N per donor, before pagination; it also needs a valid observation boundary
across publications. Avoid ineligible probes before optimizing identity caches.
[FIEMAP SYNC can initiate writeback](/tree/observe/src/layout.rs#L70-L82),
including during inspection. These extremes do not establish actionable byte
coverage on a real compressed dependency tree. Unknown is not evidence that
cloning would save nothing.

| Option | When it earns its cost | What it gives up |
|---|---|---|
| **Selective fused repair (my lean)** | During ordinary sync, probe explicitly chosen retention candidates, preferably known asset roots. Optional minimum logical size limits extent work only. Re-probe repairs on request. | No final-payload guarantee. Count skipped candidates; size predicts neither compression nor inline storage. |
| **Fused ensure over selected regular outputs** | A caller needs a gate before accepting delivery. Reuse initial positives on untouched pairs; verify **every** install route, including new, different, collapse and parallel creation. | More writer hooks and probes. Normal inline trees can fail after native work. Staging protects a leaf, not the command. |
| **Separate audit, then authorized repair** | Occasional capacity work, many ordinary reseeds per audit, or a requirement to inspect the actual final tree. Audit without a clone requirement; report unknowns before inviting writes. | Another traversal, re-establish ownership, identity and evidence at repair time. A stale audit list grants no authority. Reuse the same selection and probe machinery. |
| **Clone or retain proven / always renew** | Known widespread drift or a clone-operation requirement. Always renew can avoid initial maps entirely; compare it on high-hit workloads. | Churn, metadata changes and no physical postcondition. Repeat unknown renewal can rewrite forever. |

## Proposed interface and acceptance boundary

* Keep `file-comparison` [compiled into JW](file:///home/rektide/src/jj-waltz/app/cli/Cargo.toml#L42-L49),
  runtime `none`. The fixed comparison cell is 216 vs 208 bytes; the 12k
  disabled recheck found no repeatable earlier tax. No blanket cost claim.
  [Current eight active spellings](file:///home/rektide/src/jj-waltz/refill/engine/src/lib.rs#L60-L140)
  encode verification × privacy × keep/renew unknown. `ensure-shared` and
  `ensure-private-shared` **keep** unknowns absent privacy trouble. Prefer
  `repair` / `verify-repairs`, independent `private`, and explicit unknown
  handling. Do not silently strengthen saved requests. Explain donor overwrite
  and scope in [CLI help](file:///home/rektide/src/jj-waltz/app/cli/src/cli.rs#L381-L396).
* Until privacy is independent, reject active private repair without `size`
  in JW resolution; require a typed length-mismatch outcome in the provider.
  Do not silently insert a stronger comparator that also changes native writes.
  Reject contradictory or empty configured scope for a requested guarantee.
  Distinguish no matched files from no qualifying data and from no backend.
* [Resolution](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs#L130-L141)
  rejects a missing build feature early. [Execution admission](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs#L460-L466)
  tries a real root-to-root clone; this does **not** establish Btrfs mapping
  support or per-file cloneability. `Ready` means configured. Runtime backend
  unavailability fails [initial evaluation](/transfer/sync/src/stream/policy.rs#L345-L398);
  other unknowns can be kept. Even best effort can fail. For strict requests,
  check known route incompatibilities before preservation, disclose remaining
  per-file risk, and refuse an unprovable pair without rewriting it by default.
  Offer speculative retry only explicitly, preferably staged.
* **Proposed success rule for any future `ensure`:** declare scope per receiver
  before looking at verdicts. Require complete traversal and effects, and for
  each in-scope regular output a bound positive or vacuous result plus required
  privacy. Unknown, unassessed, failed or missing evidence cannot pass. Keep
  `delivery` and `sharing` results separate; return nonzero for an unmet
  requested guarantee. Report empty scope explicitly. If users need one final
  instant across lanes or across resumed work, require a stable snapshot or
  fresh closing audit; per-slot receipts alone cannot promise that.
* [Today's report](file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs#L285-L310)
  carries initial verdicts and overlapping reason counters. One install may
  serve both privacy and sharing, and verified can exceed sharing installs
  ([two verified vs one](wave4-correctness-review0.gem4nh.md)). Add disjoint
  file/length totals for eligible, intentionally excluded, unassessed and final
  verdicts, with initial vs final unknown reasons, separate privacy results,
  unique attempts/installs and structured failure disposition. Keep mapped
  data bytes distinct from file length. [Preview counts kept leaves and folds
  renewals into replacements](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1658-L1683);
  show would-renew reasons there, not verified outcomes. On failure, distinguish
  partial coverage from zero probes: [only sealed groups contribute](/transfer/sync/src/stream/mod.rs#L886-L935).

**What would change my vote:** a consumer that must reject a successfully
cloned but unprovable payload, with representative roots showing high provable
coverage by **files and bytes**, justifies fused ensure. If most probes repeatedly
see positives or unknowns and drift is rare, move repair to periodic audit.
Compare those choices on the same mixed roots, including fresh and changed
files, retry writes, lost receiver metadata, unique negative bytes corrected,
and ordinary versus total latency. Measure actual space separately if that
is the goal. Until then, protect the fast path and make the two reproduced
gaps regression gates for the narrower claim. **No option is accepted here.**
