---
type: Verification
title: "After Wave 4: what the manifest costs and what reaches the JW user"
description: "Final-pair experiments on Linux path identity, donor and receiver failures, attribute-only changes and the cost of unrelated manifest entries."
resource: /design/performance-safety/recheck0.gpt63a.md
status: measured-bounded
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Ran pinned release comparisons, a scratch range variant, provider and adapter controls, and real reseed CLI fixtures."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    revision: 19e26b6a
    title: "Proposed final pair and follow-up claims."
  - resource: /tree/inspect/src/observation.rs
    revision: 9344c7a3afdbdbd526b48c3cc7df7470a881332b
    title: "Per-slot manifest authorization; compared with 24bd36ee21aac8c7bf0974fe2de218be626da0ee."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 9344c7a3
    title: "Direct donor-open and late failure paths."
  - resource: /transfer/sync/src/facade.rs
    revision: 9344c7a3
    title: "Library-side failure projection."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/tests/reseed.rs"
    revision: b328ba138636b949135039be5c19278576c7656c
    title: "Repo fixture used for the additional end-to-end tests."
  - resource: "file:///home/rektide/src/jj-waltz/native/jj/src/embedded.rs"
    revision: b328ba13
    title: "Tracked file lookup in the embedded read backend."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: b328ba13
    title: "Ordinary selection, preview and error projection."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs"
    revision: b328ba13
    title: "Command report and JSON fields."
verification:
  scope: "Linux x86-64, unprivileged, local Btrfs, rustc 1.102.0-nightly 0d885462f. Archived sources and disposable JJ repositories. Focused checks, not the full build matrix."
  method: "Offline locked builds. Default debug JW CLI and adapter tests with fixture-only additions; release read-only observation ABBA and separate scratch comparison."
---

# Four checks on the proposed pair

`diff-dirs` **`9344c7a3`** + `jj-waltz` **`b328ba13`**, the pair in the
[joint decision](wave4-decision0.gem4nh.md). `19e26b6a` adds documentation.
These new cases sit outside the earlier reviewers' passing controls.

## 1. A faster reader selected an extra directory

**Both `jw reseed` commands completed. Only the default embedded backend
created a directory outside the intended selection.** This requires a
particular, legal Unix spelling. In the table, the backslash is a literal
character in one directory name.

| Tracked ignore file | Its only rule | Should `outdir/` be copied? |
|---|---|---|
| `a/b/.gitignore` | `outdir/` | Yes |
| `a\b/.gitignore` | `keep-local/` | No |

Use the [CLI's disposable repository fixture](file:///home/rektide/src/jj-waltz/app/cli/tests/reseed.rs#L28-L115).
Add both tracked files, snapshot the baseline and create a receiving
workspace. Confirm `jj file list` contains both spellings. Create
`outdir/file` under both donor paths after that snapshot. Compare
`reseed worker --from <donor> --copy-ignored '**/outdir' --allow-unbookmarked
--format=json --dry-run --inspect` with `JW_JJ_BACKEND=cli` and `embedded`.
The first selected only `a/b/outdir`; the second selected both.

For execution, remove the file inside the literal-backslash `outdir`,
leaving an empty directory so no new tracked file is involved. Use a fresh
receiver per backend and drop `--dry-run --inspect`. Both copied
`a/b/outdir/file`. Only embedded created the empty `a\b/outdir`. This
demonstrates a wrong write, not an observed deletion.

[Enumeration](file:///home/rektide/src/jj-waltz/native/jj/src/embedded.rs#L346-L376)
preserves the distinct paths. [The file reader](file:///home/rektide/src/jj-waltz/native/jj/src/embedded.rs#L379-L396)
replaces backslashes with slashes before lookup. [Frozen ignore construction](file:///home/rektide/src/jj-waltz/transfer/workspace/src/frozen.rs#L207-L215)
then associates another file's bytes with the original key. Keep repository
paths literal throughout. Test both query backends against an independently
specified selection, including the case with no slash-spelled counterpart.

## 2. The receiver disappeared; the adapter said it had not been retired

I ran the provider's `mirror` and JW's `sync_cohort` on matching disposable
fixtures with `cache/item` selected, direct replacement and required
reflinks. Reset the receiver to `old` before each call. Inspect the
`OrdinarySyncError.failure`, including `disposition()`, alongside the
lane report and the disk.

| Donor | Disk after either call | Provider failure | JW typed failure |
|---|---|---|---|
| Different-length regular file, mode `0000` | `old` survives | `open_donor`, donor path, `PreRetirement` | `open_donor`, **receiver path**, `PreRetirement` |
| Readable 64 KiB incompressible file created under `chattr +C`, incompatible with the receiver | `cache/item` **absent** after clone `EINVAL` | `reflink_file`, `RetiredUnfilled` | `reflink_file`, **`PreRetirement`** |

In both cases the provider and JW lane counted one planned operation;
the typed JW failure said zero. [The adapter](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1384-L1476)
resolves every effect against the receiver, reconstructs the cause without
the disposition, and sets `planned` from visible completions. The
[fallback for missing disposition](../../transfer/sync/src/model.rs#L158-L167)
is affirmative `PreRetirement`.

I repeated both failures through the default **CLI** using `--copy-ignored
cache --allow-unbookmarked --format=json`. Both exited unsuccessfully.
The open error named the receiver. The late error reported `Invalid
argument`, one planned operation and zero completed copies, without telling
the user that the previous name was gone. The false enum is in the adapter;
the CLI omits it. Native work was already established in these runs.

## 3. The dry run hid the only intended change

Create empty `cache/` on both sides and set `user.review=abc` only on
the donor directory. Compare `--dry-run --inspect --xattrs none` and
`--dry-run --inspect --xattrs user` on the same pair. Both JSON inspection
lanes showed one retained directory, all displayed change counts zero
and no obstruction. Neither preview mutated the target.

Running with `--xattrs user` transferred the tag, verified via `getfattr`.
The ordinary report said `satisfied=true`, `planned=0`, `applications=0`,
all completed counters zero. The write was authorized. It was **invisible
in the command report**. [The adapter counts the proposed change](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1681-L1694),
but [the wire projection omits it](file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs#L629-L649).
Keep namespace counts distinct; add the missing metadata counts instead
of inventing a copy.

## 4. A preview fix made an unrelated read 45 times slower

Observe **one directory** of 2,048 paired empty regular files. No writer,
no directory-to-file transition, no listing of `other/`. Vary only how
many unrelated directories under `other/` have explicit empty selections.

| Unrelated entries | Before `24bd36ee` median [range], ms | After `9344c7a3` median [range], ms |
|---:|---:|---:|
| 0 | 6.80 [6.27–7.82] | 6.87 [6.69–7.64] |
| 128 | 6.78 [6.42–7.18] | 29.75 [28.69–31.31] |
| 512 | 6.95 [6.37–7.61] | 96.54 [89.77–103.79] |
| 2,048 | 7.31 [6.32–8.31] | 329.69 [318.20–350.23] |

These are adjacent commits. The [final slot loop](../../tree/inspect/src/observation.rs#L3498-L3502)
asks whether every slot could authorize a recursive deletion. When a
physical subtree is inherited, [the answer scans the manifest](../../tree/inspect/src/observation.rs#L592-L614)
looking for narrower descendants. None match here: at least 2,048 × 2,048
unrelated key visits. This is **not** a slowdown measured on a plain
`DirectoryInput::Physical` walk or on JW as a whole. The Wave 4 release
suite predates this change; the later feature toggle compared two builds
that both contained it.

**Reproduction.** In each archive build a `tree/inspect` example with
`cargo build --offline --locked --release -p diff-dirs-tree-inspect --example probe`.
Use common existing source and target directories with `payload/f0000`
through `f2047` and empty `other/r0000` through `r2047`. Reuse one
`ObservationResources`. For each row build the map before timing:

```rust
let mut map = BTreeMap::from([(PathBuf::new(), DeclaredDirectory::PhysicalSubtree)]);
for i in 0..other {
    map.insert(PathBuf::from(format!("other/r{i:04}")), DeclaredDirectory::Exact(vec![]));
}
let input = DirectoryInput::Manifest(map);
let counters = Arc::new(ObservationCounters::new(1));
let before = Instant::now();
let result = observe_group(&ObserveAll::including_one_sided(), &s, Path::new("payload"), None,
    vec![GroupLaneRequest { lane: 0, sides: Sides::BOTH, context: (),
        target_root: &t, target_route: None }],
    &input, Execution::Sequential, resources.clone(), counters);
let elapsed = before.elapsed();
assert!(result.failed_lanes.is_empty());
assert_eq!(result.group.lane(0).unwrap().len(), 2048);
```

Order A–B–B–A, four samples per row per invocation after one warmup,
eight per binary. Raw µs for the last row:

```text
A 8313 7508 7520 7113 | 7721 6316 6386 6432
B 327345 335302 335746 321921 | 332030 350225 318200 318897
```

**Discriminator, not a proposed patch to ship as-is.** In a separate
scratch build I changed only the final `map.iter().any(...)` in the
collapse helper to a `BTreeMap` range starting at `Included(dir_rel)`,
stopping at the first key outside `starts_with(dir_rel)`. Same protocol,
range–final–final–range: 16.83 [12.58–28.20] vs 371.17 [313.34–419.55] ms
at 2,048. The directory-input, narrowed-collapse and G-N1 preview tests
passed. This supports the scan diagnosis; it doesn't establish general
path-order equivalence or the best design. Host load was uncontrolled.
The [separate route lookup](../../tree/inspect/src/observation.rs#L621-L659)
also scans; it was not exercised by this timing.
