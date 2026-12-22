---
type: ImplementationBrief
title: "Wave 3 — Make optional sharing verifiable in jj-waltz"
description: "Connect consumer capability, pairwise evidence, repair policy, independent verification and measured coverage on representative Btrfs payloads."
resource: /design/performance-safety/wave3-sharing0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Repeated the JW feature and syscall checks after provider hardening and scoped the consumer follow-up."
  - resource: /design/overnight-review/consumer0.gpt63a.md
    title: "A test that passes by privatizing one hardlink without examining the independent copy."
  - resource: /design/overnight-review/sharing1.glm53m.md
    title: "Evidence after repair, policy conflicts and unknowns."
  - resource: /tree/inspect/src/sharing.rs
    revision: 7298dd65
    title: "Physical layout verdicts and separate inode relations."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 7298dd65
    title: "Current built-in policy and live copy-policy checks."
  - resource: /transfer/sync/tests/streaming_sync.rs
    revision: 7298dd65
    title: "Independent-copy and disabled-backend provider controls."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: d7de022a156d164bf5ebf226646a3afa56ac3ba3
    title: "JW's separate selection logic, previews and combined fixture."
---

# Wave 3 — Make optional sharing verifiable in jj-waltz

[Shared rules and baseline](README.md) · Sol high F owns one paired
provider/consumer effort. Start from the agreed directory semantics in
[Wave 1](wave1-correctness0.gpt63a.md) and replacement behavior in
[Wave 2](wave2-replacement0.gpt63a.md). Keep repairs off by default.

**Ask three different questions.** Do these files compare equal under the
chosen rule? Can the receiver be edited independently? Do the two files
share their data blocks? A hardlink can satisfy the third and fail the
second. Files with equal size and time may even differ in content.
Keep the comparison rule, permission to renew and [physical evidence](../../tree/inspect/src/sharing.rs#L26-L70)
separate in both API and user-facing reports.

## Start at the consumer

The [combined JW test](../overnight-review/consumer0.gpt63a.md#the-sharing-test-passed-without-checking-block-sharing)
passed again against the recomposed provider: the hardlink split, the
independent copy stayed untouched and there were zero block-map calls.
The default CLI graph showed `diff-dirs-tree-inspect features=[]`.
The library's [new checks](../../transfer/sync/src/stream/policy.rs#L1691-L1710)
live in `MirrorEffectPolicy`; [JW makes its own decisions](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L800-L875).
An all-features library test cannot settle this.

From the paired JW checkout, inspect the dependency path and enabled
features for the actual binary:

```sh
cargo tree --locked --offline -p jj-waltz -e normal -i diff-dirs-tree-inspect -f '{p} features=[{f}]'
```

## Delivery order

1. **Prove capability.** Wire the Linux `file-comparison` backend through
   the intended JW build. Test the shipping feature set and one deliberately
   unavailable build. If a build exposes a sharing option it cannot honor,
   reject that request before mutation. Don't silently map an unavailable
   backend to per-file `Keep` or `Renew`. Record dependency and build cost.
2. **Share the decision.** Factor the smallest common interpretation of
   inode privacy, pair verdict, copy policy and unknown handling. Keep JW's
   payload selection and reporting in JW. Keep the existing exclusions:
   no unconditional renewal combined with conditional sharing, no copy
   fallback presented as required cloning. A preview missing execution
   settings must say which checks remain conditional.
3. **Expose the result.** Distinguish an observed positive, known negative,
   vacuous file, unknown with reason, attempted renewal, completed install
   and verified repair. Count privacy separately. An install is still a
   real effect if its verification fails. Report those two outcomes together.
4. **Decide the guarantee.** Compare an explicitly best-effort mode with
   a strict mode that re-probes repaired pairs using fresh evidence before
   crediting them. My lean: reserve “ensure” for verified results or
   explicit unmet obligations. Recheck only repairs, not every already
   settled pair. If using staging, specify what is checked before publication
   and what binds that evidence to the installed file. Measure both modes
   before settling names or defaults.

## Cases that must stand alone

| Fixture | Evidence to require |
|---|---|
| Independent, equal, incompressible regular files | Establish a known negative first. Run repair. Independently observe `FullyShared` and the required inode relation, then zero repeat writes. |
| Same inode, cross-linked donor, or receiver with another name | Check donor and outside names, private receiver when requested, tags and final bytes. A clone count alone proves none of these. |
| Tiny inline and compressed data | Establish the actual verdict. Test keep and renew on consecutive runs; disclose skipped unknowns and repeated writes. |
| Partial sharing, empty file and sparse holes | Verify logical byte counts where supported; keep vacuous cases separate from shared data. |
| Incompatible clone or unavailable backend | Distinguish runtime failure from missing capability. Check surviving names and the Wave 2 failure report. |

Use the [provider controls](../../transfer/sync/tests/streaming_sync.rs#L8000-L8117)
and [unavailable case](../../transfer/sync/tests/streaming_sync.rs#L8553-L8606)
as anchors. Repeat the independent-copy case through the actual JW adapter
and a disposable `jw reseed` command. Verify the enabled build really
queries block maps. Trace an equal-file run with repairs disabled too.

## Decision for Wave 4

Return paired commits and a workload table for compressed source trees,
dependency payloads and larger binaries. Record files **and logical bytes**
by verdict, reason for unknown, attempted and verified repairs, repeat
writes, elapsed time and extra probes. Separate observation cost from
repair and verification. Logical sharing is not a measurement of space
freed. Recommend which workloads benefit, where to expose only observation
and whether deeper compressed-layout work is worth commissioning.
