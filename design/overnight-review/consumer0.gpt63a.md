---
type: Verification
title: "What the two repair switches do in jj-waltz"
description: "Post-review adoption check: ordinary payload selection, two out-of-scope attribute changes and a passing sharing test with no extent probe."
resource: /design/overnight-review/consumer0.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Checked the pinned consumer feature graph, traced its sharing test and ran isolated root and alias controls."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    title: "Earlier adapter check at JW 773e72d5."
  - resource: /design/overnight-review/boundaries1.glm53m.md
    title: "Provider alias and split root-policy reproductions."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/src/cli.rs"
    revision: d7de022a156d164bf5ebf226646a3afa56ac3ba3
    title: "Reseed options and defaults."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/lib.rs"
    revision: d7de022a156d164bf5ebf226646a3afa56ac3ba3
    title: "Mapping the two options to provider policies."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: d7de022a156d164bf5ebf226646a3afa56ac3ba3
    title: "Ordinary transfer, preview and test fixtures."
  - resource: /tree/inspect/src/observation.rs
    revision: eb54db01
    title: "Sharing fallback without file-comparison."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: eb54db01
    title: "Writer root attribute selection at bind."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: eb54db01
    title: "Directory finalization and in-place attribute writes."
verification:
  scope: "Archived JW d7de022a and diff-dirs ecaee572; x86-64 Linux, Btrfs, rustc 1.102.0-nightly 0d885462f. Ordinary transfer adapter, not a full reseed or installed binary."
  method: "Locked offline feature graph, strace of the unmodified sharing test, then two test-only variations in the archived JW fixture. No production changes."
---

# What the two repair switches do in jj-waltz

The [first review](outcomes0.gpt63a.md#4-who-benefits-yet) stopped at JW
`773e72d5`. **JW `63180596` added `jw reseed --xattrs` and `--sharing`**.
Both [default to none](file:///home/rektide/src/jj-waltz/app/cli/src/cli.rs#L391-L396).
I checked the later `d7de022a` with the reviewed provider. Keep both off
for now. Removing either API would now require a consumer change.

## Selecting `cache/` also changed the workspace root

I used the [ordinary transfer fixture](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1755-L1785)
on fresh trees. Only `cache/` was selected. Both `cache/item` files had
the same bytes and mtime. I read `user.review` at the path of interest
before and after the default transfer, preview and actual `BestEffort(UserOnly)`
transfer (the [mapping for `--xattrs user`](file:///home/rektide/src/jj-waltz/refill/engine/src/lib.rs#L48-L57)).
Default transfer and preview preserved the tag state in both cases.

| Only other setup | Preview: attribute actions | After opt-in transfer | Report |
|---|---:|---|---|
| Tag the receiver workspace directory itself; donor root untagged | 0, all other proposed writes also zero | Workspace tag **removed** | `satisfied=true` |
| Tag donor `cache/item`; hardlink receiver `cache/item` to untagged donor `unselected` | 1 | Donor `unselected` **acquired the tag** | `satisfied=true` |

In the first case **no hardlink was needed**. JW starts in
[search mode](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L284-L305)
at the workspace, then decides which subdirectories to mirror. It passes
[the attribute setting to the whole writer](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1187-L1227).
The provider [compares roots at bind](../../transfer/sync/src/stream/mod.rs#L387-L444)
and [writes at finish](../../transfer/sync/src/stream/scope.rs#L1996-L2008).
The per-entry preview never sees that action. In the second case the
[in-place write](../../transfer/sync/src/stream/scope.rs#L2798-L2835)
changes every name for one file, as in the [provider tests by reviewers](boundaries1.glm53m.md).

**Regression:** repeat both rows via `preview_cohort_with_options` and
`sync_cohort_with_options` using `f.visitor(&["cache"], &[], &[])`.
Require unchanged search roots and donor names. Refusal before mutation
is acceptable for the alias; a private replacement needs its own permission.
Include a normal selected leaf that really must change.

## The sharing test passed without checking block sharing

In sibling archives, from JW:

```sh
cargo tree --offline --locked -p jj-waltz -e normal -i diff-dirs-tree-inspect -f '{p} features=[{f}]'
cargo test --offline --locked -p jj-waltz-transfer-workspace --lib --no-run
```

The default CLI graph showed `diff-dirs-tree-inspect ... features=[]`.
I ran the printed test executable under `strace -f -yy -e trace=ioctl,unlink,unlinkat,openat`
with filter `opt_in_sharing_policy_privatizes_hardlink_and_repairs_unshared_copy_on_btrfs`.
It passed. **Zero FIEMAP calls** to read block locations. One clone for
the fixture's capability check, one for `hardlink.bin`, none for
`unshared.bin`. The independent copy wasn't replaced. The [test](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L2506-L2586)
checks that the hardlink split, at least one file was cloned, and the next
run was quiet. The hardlink alone satisfies all three.

Without `file-comparison` the [provider fallback](../../tree/inspect/src/observation.rs#L2337-L2356)
can still recognize hardlinks on Unix but returns `Unknown(BackendUnavailable)`
for physical sharing. [JW's two “ensure” modes keep unknowns](file:///home/rektide/src/jj-waltz/refill/engine/src/lib.rs#L73-L96);
the two renewal modes can rewrite even a private, already-shared file on every run.
This precedes any compression limitation.

**Regression:** test the independent copy alone. Establish a known negative
with an enabled observer, require a verified positive after repair and zero
repeat writes. Test the unavailable build separately: surface the missing
capability. Enabling the backend alone still leaves [repair and publication](sharing1.glm53m.md)
to verify. See the [consumer account](../../doc/consumer/jj-waltz.md#current-contextual-adoption)
for where ordinary transfer fits in reseed.
