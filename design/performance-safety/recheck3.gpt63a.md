---
type: Verification
title: "24 December follow-up — repaired provider, unported JW"
description: "Tests of the tightened API against the real consumer, an isolated JW port and the previous witnesses, plus two limits in preview reporting and API verification."
resource: /design/performance-safety/recheck3.gpt63a.md
status: measured-bounded
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-24" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Retested the proposed freeze, trial-ported the consumer outside its checkout and ran public-client and inventory negative controls."
  - resource: /design/performance-safety/recheck2.gpt63a.md
    revision: 3bcc7cd1
    title: "Previous same-slot and donor-side failures, package controls and release judgment."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 2a07dc1c312b27453d86b7a909679e6714961f22
    title: "Provider under review: atomic binding, preview validation and unsupported privacy."
  - resource: /transfer/sync/tests/coordinated_receipts.rs
    revision: 2a07dc1c
    title: "Both denied sides, changed-file control and native path JSON round trip."
  - resource: /transfer/sync/tests/api_inventory.rs
    revision: 2a07dc1c
    title: "Nightly rustdoc JSON checks and impl filtering."
  - resource: /tree/inspect/src/observation.rs
    revision: 2a07dc1c
    title: "Authored TryFrom implementation used for the inventory negative control."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 0baebf36d983fdc80ebfb17732b947cbddae2d94
    title: "Consumer under review: ordinary preview, selection, configuration and adapter cases."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/lib.rs"
    revision: 0baebf36
    title: "Native CLI choice to provider policy mapping."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/tests/v1_release_scenario.rs"
    revision: 0baebf36
    title: "Multi-receiver acceptance scenarios exercised after the trial port."
verification:
  scope: "Unprivileged Linux x86-64 on local Btrfs. Locked offline provider and selected JW runs; trial JW patch separate from both checkouts."
  method: "Nextest, stable Cargo, six packaged crates, rustdoc, external policy client, disposable JJ workspaces and an API removal control."
---

# Repaired provider, unported JW

**Keep the seven provider changes. Hold the 1.0 tag.** `2a07dc1c`
addresses the [previous findings](recheck2.gpt63a.md), but JW `0baebf36`
no longer compiles against it. I got the real workspace scenarios running
again with an API-only port in a disposable archive. That sharply limits
the integration risk. The remaining provider behavior I'd fix before
freezing is a misleading preview for custom selectors.

## The pair as checked in

In `~/src/jj-waltz`, `JW_TEST_REQUIRE_COW=1 cargo test --locked --offline
-p jj-waltz --test v1_release_scenario` stops compiling the transfer
library with **15 E0639 errors**, before running any tests. The consumer
still uses literals for newly non-exhaustive structs. The refill engine
also names the old provider variant. Both sides still say `0.13.0`.
The [previous qualification](recheck2.gpt63a.md#what-earned-the-baseline)
was for `cea2fca9`, not this API.

**What worked in the trial port** (four JW files, no provider changes):

- Replace `Demand { attributes: x, ..Demand::NONE }` with
  `Demand::NONE.with_attributes(x)` in [ordinary selection](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L385),
  [explicit roots](file:///home/rektide/src/jj-waltz/transfer/workspace/src/transfer.rs#L233)
  and [native listed selection](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs#L169).
- Use `ScopeOptions`, `WalkerConfig` and `SyncStreamConfig` defaults and
  `with_*` methods for [execution](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1181-L1214),
  preview and the bad-copy-policy test. Preserve required clones, publication,
  postcheck, xattrs, execution, shared resources, failure policy and pool.
- Map [the four existing JW choices](file:///home/rektide/src/jj-waltz/refill/engine/src/lib.rs#L140-L155)
  to `VerifyRepairedShared` and update the adapter tests. Keep the CLI
  spellings and the existing privacy and unknown-action combinations.

The local trial patch is `.test-agent/dec24b/migration.diff` in the provider
checkout (ignored scratch, `git apply --check` passed against JW `0baebf36`).
The evidence below is for that trial, **not a landed consumer revision**.

| Trial run, real CoW required | Result |
|---|---|
| [CLI release scenario](file:///home/rektide/src/jj-waltz/app/cli/tests/v1_release_scenario.rs), multi-name add, selected reseed | 3 + 2 + 6 passed. Includes reversed order, failure, path identity, xattrs, unequal-length hardlinks and FIEMAP trace. |
| Donor work | Two-receiver reseed: 4 listings / 9 metadata / 1 link vs 8 / 18 / 2 separately. Three-receiver adapter: 5 / 10 / 1 vs 15 / 30 / 3, including clean repeat. |
| Workspace adapter | Two no-default checks passed. All features: 62/65 initially; three `SUN_LEN` failures in the long archive checkout. The same three passed with only the two fixture scratch directories redirected to shorter paths. |
| [Unreadable equal donor](recheck2.gpt63a.md#the-unreadable-donor-has-two-error-paths) | Preview, JSON and text now agree on the donor. Execution reports `probe_pair_sharing`, `donor`, `pre_retirement`, errno 13 and the donor path. Original receiver inode survived. |

**Recommendation:** land that port and the equal-file CLI regression,
then qualify the exact two tips together. Make the real consumer build
part of API-change review. The generic external client below passed even
while JW couldn't compile.

## What the provider fixed

- The [atomic selector](../../transfer/sync/src/stream/policy.rs#L1875-L1976)
  now owns the repair plan. I deliberately **caught** the error on a second
  `Disabled` selection and let the first choice execute. For a 64-byte
  inline file linked outside, strict staged repair still verified once,
  failed on unknown extents and preserved the old inode. Privacy-only
  copy installed once and left `nlink=1`. The second call neither erased
  the obligation nor counted the alias twice. Keep this design and the
  narrower `VerifyRepairedShared` name.
- [Pair errors](../../tree/inspect/src/sharing.rs#L29-L61) carry a side at
  acquisition, including [verification](../../transfer/sync/src/stream/scope.rs#L3716-L3781).
  The [denied-side controls](../../transfer/sync/tests/coordinated_receipts.rs#L712)
  and [lossless primary and secondary JSON receipts](../../transfer/sync/tests/coordinated_receipts.rs#L920)
  passed. UTF-8 paths remain strings.
- [Unavailable privacy evidence](../../tree/inspect/src/sharing.rs#L175-L191)
  no longer becomes proof of privacy. [Backend simulation](../../transfer/sync/src/stream/policy.rs#L4294)
  passed. One portability cleanup: the [unconditional test](../../transfer/sync/src/stream/policy.rs#L3822-L3833)
  still expects `Ready` where non-Unix should get `Unsupported`. The
  [status docs](../../transfer/sync/src/stream/policy.rs#L209-L224) also
  overstate platform support. Source finding; I didn't run Windows.

## Preview can lose a copy requirement

External `EffectPolicy<()>` on two paired equal 64-byte files with matching
mtimes. Each receiver file has an outside hardlink. For `a` choose
`VerifyRepairedShared { require_private_inode: true, on_unknown: Renew }`;
for `b` choose `EnsurePrivateInode`. Use `SelectionBuilder::preview`
without a copy policy. For each index call `validate_sharing_policy(p, false)?`
then `select_equal_file_sharing(i, p, AtomicStagedReplace)?`.

| Selection order | Sorted actions | Extent observations | `sharing_validation` |
|---|---|---:|---|
| `a`, `b` | Two privacy renewals | 1 | **`Ready`** |
| `b`, `a` | Same | 1 | `ConditionalCopyPolicy` |

Both reject explicit `Copy` with `InvalidChoice`. The omitted-copy answer
should be conditional in both orders. With just `a` and **only** the atomic
selector, I also got `Disabled` alongside one probe and one planned renewal.
This contradicts [the preview field](../../transfer/sync/src/stream/policy.rs#L1635-L1641).
The [explicit validator](../../transfer/sync/src/stream/policy.rs#L1833-L1845)
overwrites the previous status; the selector checks requirements but
doesn't record that status. Live enforcement held. Mirror and JW validate
one uniform policy; this is a programmable preview issue.

**Small fix:** fold successful checks from both entry points into one
status: conditional dominates ready, ready dominates disabled. Return
each individual validation result as before. Test both orders, the
selector alone, explicit required clones and rejected ordinary copy.
This needs no additional filesystem work.

## How much to trust the new inventory

The [inventory](../../doc/api/v1-surface.txt) and narrower documented
exports are worthwhile. Raw restoration is feature-gated. A few plumbing
hooks are [hidden but still callable](../../transfer/sync/src/lib.rs#L66-L70);
keep the distinction between the documented contract and Rust visibility.

**Negative control:** I removed only the [authored `DirectoryManifest`
`TryFrom<BTreeMap<…>>` implementation](../../tree/inspect/src/observation.rs#L764-L770)
in a clean archive. `cargo test --locked --offline -p diff-dirs-transfer-sync
--test api_inventory` still passed with nightly available. The actual
`DirectoryManifest::try_from` caller in the inspect tests stopped compiling
with E0277. [The filter](../../transfer/sync/tests/api_inventory.rs#L766-L823)
already excludes compiler-generated and blanket impls, then also drops
authored `TryFrom` by [trait name](../../transfer/sync/tests/api_inventory.rs#L142-L160).
Narrow that filter. Require the snapshot and a known nightly in the release
job: the [ordinary test can return early](../../transfer/sync/tests/api_inventory.rs#L1123-L1142).
Treat the inventory as a review aid, not a substitute for compiling consumers.

## Verification record

- Provider: `umask 077`, offline locked workspace nextest, all features,
  one job: **413/413**, zero skipped. Stable 1.99.0, no default features,
  four tree crates, sync and CLI: **265 passed**. Standalone stable locked
  tests: **cursor 12**, correspondence 13, reconcile 10. The cursor now builds.
- All six libraries passed rustdoc with warnings denied, stable defaults
  and nightly all features. Packaged and verified all six offline from a
  clean archive. An external [API test](../../transfer/sync/tests/api_surface.rs)
  using the unpacked crates with `parallel,file-comparison` passed.
- Before publication, resolve the offline registry warnings for locked
  `pin-project-lite` 0.2.17 and `serde` family 1.0.229 and ship MIT text.
  No new continuation requirement or timing claim. The [multi-tree
  acceptance scenario](../roadmap/multi-tree-v1-0.gpt63a.md#the-release-scenario)
  remains the right one.
