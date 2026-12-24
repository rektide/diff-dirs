---
type: Verification
title: "24 December — the multi-workspace copier works; what to fix before freezing it"
description: "Independent provider and JW recheck, joined add and reseed work counts, privacy and error counterexamples, and an external consumer built from packaged crates."
resource: /design/performance-safety/recheck2.gpt63a.md
status: measured-bounded
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-24" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Owner's multi-tree requirement, independent replays, fresh client and JW probes, syscall counts and release judgment."
  - resource: /design/roadmap/multi-tree-v1-0.gpt63a.md
    revision: 9a0cb360
    title: "Acceptance scenario and scope of the proposed tickets."
  - resource: /design/performance-safety/recheck1.gpt63a.md
    revision: 3ea48655
    title: "Previous failed controls and host conditions."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: cea2fca9d8653758e8e07f465995cfccad2b94b4
    title: "Reviewed provider revision: privacy, pending decisions and loss of side during selection."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: cea2fca9
    title: "Staged versus direct verification and exported scope machinery."
  - resource: /transfer/sync/src/model.rs
    revision: cea2fca9
    title: "Failure and serializable receipt projections."
  - resource: /tree/inspect/src/observation_tests.rs
    revision: cea2fca9
    title: "Lane demand isolation, differential authority oracle and work counts."
  - resource: /transfer/sync/tests/cohort_release_scenario.rs
    revision: cea2fca9
    title: "Independent trees, permutations, borrowed pool, partial effects and source reuse."
  - resource: /transfer/sync/tests/api_surface.rs
    revision: cea2fca9
    title: "External test client for the six unpacked packages."
  - resource: /transfer/sync/src/stream/checkpoint.rs
    revision: cea2fca9
    title: "Experimental V7 binding, validation and saved evidence."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/tests/v1_release_scenario.rs"
    revision: 0baebf36d983fdc80ebfb17732b947cbddae2d94
    title: "Reviewed JW revision: real workspaces, native adoption, preview, receiver order and failure."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 0baebf36
    title: "Atomic receiver selection, projected errors and three-receiver controls."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs"
    revision: 0baebf36
    title: "Native wire paths and typed error consumption."
verification:
  scope: "Linux x86-64, local Btrfs, unprivileged; provider suite and selected JW cases. Offline dependency resolution. No wall-clock comparison."
  method: "Nextest, stable Cargo, external Rust callers, disposable JJ workspaces, strace, old/new writer processes and packaged consumer."
---

# 24 December — one donor, many workspaces

**I would use `cea2fca9` + JW `0baebf36` as the multi-tree baseline.
I would keep `diffdir-tree-v1` open.** The central bet now has good
evidence: actual workspace creation and reseeding share donor work while
preserving separate results. The [previous failures](recheck1.gpt63a.md)
have mostly been turned into good regression tests. I found two narrower
behavioral failures and some unfinished public API and release work.

This changes my earlier recommendation to hold the build. Keep the
multi-tree writer, required clones in JW, fast direct replacement, optional
staged replacement and pre-staging before a destructive directory collapse.
I see no case for another traversal rewrite or making durable continuation
a condition of [the release](../roadmap/multi-tree-v1-0.gpt63a.md).

## What earned the baseline

| Test | Joined | Independent controls |
|---|---|---|
| Built `jw add w1 w2 --no-links --copy-ignored cache`, also reversed | 2 donor `getdents64` calls including EOF on `cache/sub`, 1 `readlink` of its link, 2 opens of its data file | Two fresh single adds: 4, 2, 2 respectively |
| Built `jw reseed`, two receivers, ordinary paired counters | 4 donor listings, 9 metadata acquisitions, 1 link acquisition | 8, 18, 2 |
| JW adapter, three receivers, cold opaque / mixed / clean repeat | Each run: 5 donor listings including opaque work, 10 metadata acquisitions, 1 link acquisition | Each set of three: 15, 30, 3 |

The first row is an **independent whole-command trace**. In each new
non-colocated JJ repo, ignore `cache/`, snapshot a 64 KiB tracked file,
then create `cache/sub/{data,link}` (64 KiB and literal `a//b`). Trace
`strace -f -yy -e trace=getdents64,readlink,readlinkat,openat` and filter by
the absolute donor paths. Check both payloads, literal link text, separate
single-link data inodes and a write to the first workspace. Donor and peer
kept their bytes. Listing and link work were shared; opening the donor to
install each copy still cost one per receiver. These are different units
from the application counters in the other rows. No latency inference.

The [main JW scenario](file:///home/rektide/src/jj-waltz/app/cli/tests/v1_release_scenario.rs#L654)
creates workers individually, then joins the reseed. It checks independent
expected contents, fresh single-receiver controls, native state, untouched
local data, inspect without writes, reversal, a quiet repeat, and a third
obstructed receiver under soft fail-fast. The [actual multi-name add and
rollback tests](file:///home/rektide/src/jj-waltz/app/cli/tests/creation_ignored.rs#L527)
and the trace above matter separately. The [provider cohort](../../transfer/sync/tests/cohort_release_scenario.rs#L753)
also exercises successful C with a different selection, both orders, pooled
work, independent failure, shared donor failure and post-publication cleanup.
These checks complement each other; a successful three-way heterogeneous
JW CLI run isn't implied by the provider test.

### Earlier cases replayed

- **Lane isolation and coverage:** the old target-only caller gets the same
  absent donor facts alone and with a paired neighbor. The [wider test](../../tree/inspect/src/observation_tests.rs#L2202)
  varies order, warmth and inputs. Stopping at `docs` now gives
  `Partial { pruned_children: 0 }`, `stopped_paired=1`, `clean=false` live
  and after resume. A writer deliberately keeping it can be satisfied;
  descending instead finds `docs/local`. That distinction is right.
- **Selection and reporting:** the literal Unix `a\b` versus `a/b`
  [add/reseed controls](file:///home/rektide/src/jj-waltz/app/cli/tests/reseed.rs#L2726)
  passed. So did tag-only preview, execution and repeat, changed-file
  donor `EACCES`, and actual Btrfs `+C` clone failure after retirement.
  The latter correctly reports `RetiredUnfilled` with zero installs.
  [Publication credit survives cleanup failure](../../transfer/sync/tests/coordinated_receipts.rs#L395).
- **Manifest cost:** accept the [ordered-range design](adr-manifest0.gpt63a.md#recommendation-bind-once-query-locally).
  The [differential oracle](../../tree/inspect/src/observation_tests.rs#L3258)
  checks 2,621,440 pairs. With 2,048 equal files and 0/128/512/2,048
  unrelated overrides, [observation visits zero rows for either eager
  predicate](../../tree/inspect/src/observation_tests.rs#L3587). A detached
  collapse query visits at most one outside row; 512 populated routes
  visit one row each. Range seeks and relevant descendants still cost work.
  No need for a second index on this evidence.

## Privacy works; a repeated decision can still cancel it

**The separation was worth doing.** Without `file-comparison`, I used
`CopyPolicy::Copy`, mtime-only comparison and `EnsurePrivateInode`. One
64-byte donor, one 63-byte receiver linked outside its tree, one receiver
linked directly to the donor. Both orders installed two private files;
the outside inode and bytes survived. The repeat had zero payload progress.
`strace -f -e trace=ioctl` recorded **zero FIEMAPs**. The [JW adapter](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L3493)
can use this policy. [JW's CLI](file:///home/rektide/src/jj-waltz/app/cli/src/cli.rs#L509)
still offers the combined private/shared variants. A privacy-only spelling
would be useful; keep JW's required-clone installation rule.

The [old two-file deferred case](adr-sharing0.gpt63a.md#a-second-gap-a-custom-caller-can-lose-the-check-entirely)
now fails verification **before** publication in either order, as does the
immediate control. Both old inodes survive. The strict unequal-length
inline case also refuses rather than silently skipping an alias.

**Remaining P1 for public custom policies:** repeat the decision on the
*same* slot. One equal, already private 64-byte inline pair, fixed mtime,
`ReflinkRequired`, custom `EffectPolicy::select`:

```rust
let strong = SharingPolicy::EnsureShared {
    require_private_inode: true, on_unknown: UnknownSharingAction::Renew,
};
b.validate_sharing_policy(strong, false)?;
let reason = b.decide_equal_file_sharing(0, strong)?.renew_reason().unwrap();
// Insert just this line, or use EnsurePrivateInode on this private pair:
let _ = b.decide_equal_file_sharing(0, SharingPolicy::Disabled)?;
b.renew_owned(0, ReplaceMode::AtomicStagedReplace, reason)?;
```

| Second call | Result | Verification probes | Receiver inode |
|---|---|---:|---|
| Omitted | `verify_sharing` failed, `Unknown(Inline)` | 1 | Original |
| `Disabled` | Completed | 0 | Replaced |
| `EnsurePrivateInode` | Completed | 0 | Replaced |

Even without the backend, ask for `EnsurePrivateInode` on a receiver with
an outside link, observe `Renew`, then call `keep(0)`: seal rejects it.
Insert the `Disabled` decision before `keep` and it completes **satisfied**,
with one observed linked target and `nlink=2`.

The [documented obligation](../../transfer/sync/src/stream/policy.rs#L899-L915)
can be erased or replaced [before sealing](../../transfer/sync/src/stream/policy.rs#L1883-L1915).
This needs a custom selector. [Mirror](../../transfer/sync/src/stream/policy.rs#L3524)
and [JW](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L804)
already use the atomic selector once. **Prefer making that the stable
binding API** and leaving nonbinding probes available. If deferral is
needed, reject redecision while pending, including `Disabled`, before
changing accounting. Cover preview and execution. For K distinct deferred
renewals, the current vector also scans K(K−1)/2 existing entries just
to insert them. Immediate use keeps at most one pending; don't charge
every ordinary slot for optimizing deferral.

Two scope decisions before freezing [the policies](../../transfer/sync/src/stream/policy.rs#L94-L138):

1. On non-Unix the [metadata fallback](../../tree/inspect/src/sharing.rs#L114-L130)
   returns `DistinctPrivateInode` without evidence and [validation](../../transfer/sync/src/stream/policy.rs#L427-L440)
   accepts privacy-only. Source finding, not a Windows run. Refuse unsupported
   privacy before mutation and represent unavailable evidence honestly.
2. Name `EnsureShared` for **verification of repairs**. An ordinary changed
   pair installed two clones and performed zero verification probes; two
   inline same-inode pairs under unknown-keep installed private copies,
   rechecked twice and credited zero verified. Both completed. Ready donor
   maps can be reused under stable layout. This is a useful contract;
   neither clone success nor a quiet repeat certifies the entire payload.

## The unreadable donor has two error paths

**P1, reproduced through JW JSON and text.** Start from the [changed-file
fixture](file:///home/rektide/src/jj-waltz/app/cli/tests/reseed.rs#L3077).
Make both `cache/item` files 64 equal bytes with matching mtime. Set
only the donor file to mode `0000` as a non-root user. Run:

```sh
jw reseed worker --from "$donor" --source-at "$rev" --copy-ignored cache \
  --allow-unbookmarked --sharing ensure-private-shared --format=json
```

`--dry-run --inspect` correctly names the **donor** in the lane obstruction.
Execution exits 1, `probe_pair_sharing`, `EACCES`, `pre_retirement`, but
names **worker/cache/item**, `side=target`. The old inode survived. The
provider's own `IssueReceipt.message` names the donor while its `path` and
`side` name the target. Denying the target instead correctly names the
target; changing length with donor denied correctly names `open_donor`.

The [pair probe opens both sides](../../tree/inspect/src/sharing.rs#L597-L628).
[`from_inspect`](../../transfer/sync/src/stream/policy.rs#L1336-L1352)
retains the message but defaults to target; the [pair adapter](../../transfer/sync/src/stream/policy.rs#L2101-L2133)
doesn't distinguish the two. The [projection](../../transfer/sync/src/model.rs#L508-L520)
then reconstructs the wrong path. Carry a typed side from the failing
acquisition through selection and verification. Test both denied sides,
equal and changed, before altering CLI rendering.

**Separate wire gap:** inject a write failure on one of two writers, project
`lane.project_failure_receipt(&source)`, serialize with `serde_json::to_vec`.
`normal` succeeds; Unix `x` + byte `ff` yields `path contains invalid UTF-8
characters`. In memory both [path fields](../../transfer/sync/src/model.rs#L433-L446)
are correct and the peer succeeds. Use a lossless native representation
for primary and secondary paths before promising portable receipts.
[JW already has its own wire encoding](file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs#L24-L38).

## Before freezing the public API

**The external client passed. The boundary is still wider than that client.**
From a clean archive I packaged and verified all six libraries with
`cargo +stable package --locked --offline` (explicit `-p` selections).
I unpacked the `.crate` files outside the workspace, patched those six
dependencies into a new consumer, and ran [the API test](../../transfer/sync/tests/api_surface.rs#L149)
with `parallel`. It passed, including two differently filtered writers,
an observer, preview, a borrowed pool case and per-lane failure projection.
Keep the separate crates. An umbrella crate wouldn't solve the remaining
problem.

1. **Choose what to support.** The test proves a useful subset exists;
   I found no checked-in public API diff or export inventory as requested by
   `diffdir-tree-v1-surface`. Default builds still expose [stage and lazy
   ancestor types](../../transfer/sync/src/stream/scope.rs#L464), `StreamScope`,
   fault injection on [ordinary options](../../transfer/sync/src/stream/scope.rs#L233),
   [donor cache handoff](../../tree/compare/src/walker.rs#L435) and [raw
   frame restoration](../../tree/compare/src/walker.rs#L1396). Inventory
   the types reachable through signatures too. Hide what only the engine
   needs, then check export changes for default and supported feature sets.
   [`SyncStreamConfig`](../../transfer/sync/src/stream/mod.rs#L154-L185)
   gains public fields when another dependency enables parallelism or
   continuation. Favor defaults and setters for extensible configuration.
2. **Make the active examples a release check.** Stable `--locked --offline`
   fails on [cursor](../../examples/cursor/README.md): missing `libc` edge
   in its lock. Allowing that refresh in a disposable copy with local
   Kopacetic `bac8d93` exposes two `E0063` errors: [both `Demand` literals
   lack `xattrs`](../../examples/cursor/src/cursor.rs#L508-L515). This is
   already an example of the source-compatibility problem. `walk` and
   `assessment-first` identify themselves as historical 0.12 specimens;
   label them consistently where linked. Repair the [retired facade module](../../tree/api/README.md)
   and [old reconcile flags](../../README.md#coordinated-reconciliation-and-process-continuation). The [sync guide](../../transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy)
   misses privacy-only mode, describes the wrong fresh probe, and [needs the
   experimental feature and fallible pause](../../transfer/sync/README.md#quiescent-continuation-quiescentsync-and-partsv7).
3. **Finish the distribution decision.** MIT metadata, Rust 1.99 and
   self-contained fixture sources are real improvements. Ship the license
   text and resolve the offline registry warnings for `pin-project-lite`
   0.2.17 and the `serde` family 1.0.229 before release. Check live resolution
   then. Both installed formatters passed on a clean archive. Here they
   disagree with 123 files because `~/src/rustfmt.toml` imposes width 160.
   Pin the intended style locally; avoid another bulk formatting pass by
   accident.

## Experimental continuation

Keep the [feature gate](../../transfer/sync/src/lib.rs#L43-L47). Current
writer to current reader: the [changed-cwd and native-byte process cases](../../examples/reconcile/tests/process.rs#L443)
and [both stage-collision cases](../../transfer/sync/tests/streaming_sync.rs#L18216)
pass. My wrapper-cleanup replay kept `PublishedCleanupFailed`, the cleanup
event, two visible effects and one published root across two JSON restores.

I would still restrict resumption to a trusted, matching producer and
policy. An actual `e5412e3f` V7 cut with a pending private stage-name
directory failed to decode on `cea2fca9` (`NativeUnitsOrStr`), before
writing. Same version number doesn't establish wire compatibility. In the
[custom policy replay](adr-continuation0.gpt63a.md#policy-identity-is-about-future-choices),
two absent descriptors and absent caller identity still compare equal:
switching `remove_target_only` from false to true removed `docs/local` on
resume. Route validation could still change from `RevalidateOnChildMutation`
to `ScopeStable`. The [example's stale-cursor removal](../../examples/reconcile/src/main.rs#L250-L263)
is best effort on write failure. Require meaningful identity and a distinct
wire revision before promoting this. None of these cases runs in normal JW.

## Verification record and landing order

- Provider: `umask 077`, `cargo nextest run --offline --locked --workspace
  --all-features --no-fail-fast -j 1`: **406/406**, zero skipped, including
  the [81-case CLI oracle](../../app/cli/tests/paired_oracle.rs#L283).
  Stable 1.99.0 `cargo test --locked --offline --no-default-features`
  for observe, inspect, compare, API, sync and CLI, single test thread:
  **260 passed**. Stable default rustdoc with warnings denied passed for
  six libraries. Standalone reconcile process **10**, correspondence **13**
  passed; cursor failure above.
- JW: `jj 0.48.0-79319b9bf2bbf4eff60f8b16f563dfbf9ea3f113`, `jj-lib`
  0.48.0, sibling provider paths. Default CLI resolves sync `file-comparison`
  without experimental continuation. `JW_TEST_REQUIRE_COW=1`, locked offline,
  one test thread: **3** `v1_release_scenario`, **2** multi-workspace add,
  **5** targeted reseed, **2** no-default workspace adapter tests passed.
  Selected tests, not a claim about all JW builds.

**My cut:** keep the three original P0 fixes. Follow up independently on
repair binding, paired error attribution, native receipt encoding and
unsupported privacy. Decide the export boundary, fix the active example
and repeat the package rehearsal on that exact cut. Those are small enough
to review separately. Leave whole-payload extent assurance, another
continuation generation and matched elapsed-time studies off the critical
path.
