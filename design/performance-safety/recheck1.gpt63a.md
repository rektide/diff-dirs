---
type: Verification
title: "23 December recheck — green suites, open contracts"
description: "Replayed the release-sensitive cases on e5412e3f and JW 3896ddd3, checked distribution artifacts, and found a new mixed-lane enrichment discrepancy."
resource: /design/performance-safety/recheck1.gpt63a.md
status: measured-bounded
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-23" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Fresh Linux checks, public-API probes, artifact checks, and the operator's clarification of heavy concurrent workstation I/O."
  - resource: /design/performance-safety/recheck0.gpt63a.md
    revision: 47bd1a35
    title: "Previous receiver, path, xattr and manifest controls."
  - resource: /design/performance-safety/adr-continuation0.gpt63a.md
    title: "Continuation and custom descent cases replayed here."
  - resource: /design/performance-safety/adr-sharing0.gpt63a.md
    title: "Public deferred verification and privacy cases replayed here."
  - resource: /tree/inspect/src/observation.rs
    revision: e5412e3ff1705ee3d9f62dd7762f7bf62c779b71
    title: "Lane views, donor enrichment, collapse query and shared slot construction."
  - resource: /tree/inspect/src/sharing.rs
    revision: e5412e3f
    title: "Conditions on donor extent reuse and fallback."
  - resource: /tree/observe/src/resources.rs
    revision: e5412e3f
    title: "Lifetime of the layout identity cache."
  - resource: /app/cli/src/render.rs
    revision: e5412e3f
    title: "Wire output checked against independently specified pairs."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/tests/reseed.rs"
    revision: 3896ddd314ee53b9da1f0e54854fddaf11bc64d5
    title: "Live FIEMAP assertion and disposable CLI fixtures."
verification:
  scope: "Linux x86-64, local Btrfs, stable Rust 1.99.0 and nightly 1.102.0 (0d885462f). Selected JW tests, not its entire workspace. No publication."
  method: "Serial nextest, stable Cargo tests, release observe_group probes, disposable sibling archives, separate CLI and transport processes, offline Cargo packaging."
---

# 23 December recheck — green suites, open contracts

`diff-dirs` `e5412e3f` and `jj-waltz` `3896ddd3`. The six provider and
two consumer commits since the [last assessment](assessment0.gpt63a.md)
addressed the old suite failures and three performance opportunities.
**The four ADRs still describe live decisions.** This recheck used the
new source pair, including rebuilt binaries for the previous probes.

## What passed

| Check | Result and scope |
|---|---|
| `umask 077`, `cargo nextest run --offline --locked --workspace --all-features --no-fail-fast -j 1` | **367/367**, zero skipped, run `8fb7c1e8-3842-430c-8b39-8e2fbc8c3784`. Nextest warned about missing perf build-script output files. Standalone examples are outside this workspace. |
| Stable 1.99.0, `cargo +stable test --locked --offline --no-default-features` selecting the four tree crates, sync and CLI, `-- --test-threads=1` | **235 passed** in the normal checkout. A longer archive path first hit Unix socket `SUN_LEN` in the facade fixture. Shorten fixture paths for deep CI checkouts. This isn't an MSRV determination. |
| JW prepare-preview fixture and real CLI sharing trace | Both passed. The current [one-file case](file:///home/rektide/src/jj-waltz/app/cli/tests/reseed.rs#L2518-L2543) checked zero FIEMAP calls disabled, three enabled and an independent final sharing verdict. |
| External paired comparison oracle | **81/81** default CLI JSONL cases matched the expected exit code, immediate classifications, counts, coverage and examined directory count. |

For the oracle, cross nine states in both directions at one Unix basename
`x` + byte `ff`: absent, directory, regular file, mode-only variant,
one-nanosecond mtime change, size change, different bytes at equal size and
mtime, symlink to `a//b`, symlink to `a/b`. Directories contain a child.
Only paired directories expose the child. A directory/leaf transition
contributes to two categories. The mode-only and same-stat byte changes
**should** compare clean under the documented heuristic. The two symlink
spellings **should** differ. This is a bounded check of the simple reader.

## New finding: a neighbor changes which donor facts are available

**Reproduced via public `observe_group`**, release build, default features,
sequential physical input. On the donor put `link → donor-link` and `x`
containing `some data` with `user.review=donor-tag`. Give each receiver
`link → receiver-link` and one-byte `x`. Use `ObserveAll::including_one_sided()`.
Lane 0 is `Sides::TARGET_ONLY`. Change only whether another lane asks for
`Sides::BOTH`. Call the same methods on lane 0 in both runs:

| Lane 0 result | Alone | With paired lane 1 |
|---|---|---|
| `entry_summary(i).source_kind` for both names | `Observed(Absent)` | `Observed(Absent)` |
| `enrich_donor_link(0)` | `NotFound` | **`Ok("donor-link")`** |
| `enrich_donor_attributes(1)` | `None` | **9 bytes** |
| `enrich_donor_xattrs(1, UserOnly)` | `None` | **`donor-tag`** |

The [normal view checks each lane](../../tree/inspect/src/observation.rs#L2003-L2017).
Late enrichment instead reads the group's shared donor slot directly:
[link](../../tree/inspect/src/observation.rs#L2265-L2295),
[attributes](../../tree/inspect/src/observation.rs#L2316-L2332),
[tags](../../tree/inspect/src/observation.rs#L2420-L2446).
The second lane causes the [donor cell to exist](../../tree/inspect/src/observation.rs#L4176-L4189).
This is a result that depends on the other receivers, not a demonstrated
built-in wrong write. I found it during this review; the affected helpers
predate the latest cache changes.

**Rule to pin:** sharing an acquisition can save work but cannot grant a
lane a missing side. Consult lane eligibility before changing demand or
accessing the cell. Test alone, either lane order, both cold and already
enriched, all three methods, physical and declared inputs. Decide the
[existing `None` versus error inconsistency](../../tree/inspect/src/observation.rs#L2298-L2305)
before advertising this API as stable.

## Earlier counterexamples on the new pair

| Case replayed | Observation |
|---|---|
| [Same cursor, different cwd](adr-continuation0.gpt63a.md#2-same-cursor-different-receiver) | Exit 0; removed **second** receiver's `docs/local` instead of first's. Absolute arguments fixed the control. Native-byte JSON publication still failed after writing, leaving the prior cursor untouched. |
| [Private staging and summaries](adr-continuation0.gpt63a.md#what-a-pause-changed) | Both forced stage-name collisions exposed a name early and failed on resume. Typed cleanup failure disappeared on restore. A custom stopped paired descent still claimed clean; normal descent found the extra file. |
| [Two ignore files](recheck0.gpt63a.md#1-a-faster-reader-selected-an-extra-directory) | CLI-backed JJ reads selected only `a/b/outdir`. Embedded reads also created the distinct Unix `a\b/outdir`. Both commands completed. |
| [Failure receipt and tag-only change](recheck0.gpt63a.md#2-the-receiver-disappeared-the-adapter-said-it-had-not-been-retired) | Real incompatible clone left the name absent. Provider `RetiredUnfilled`; JW typed failure `PreRetirement`, zero planned versus one on the lane. Unreadable donor still blamed receiver. The tag-only CLI case still changed the directory without a corresponding metadata count. |
| [Deferred sharing decisions](adr-sharing0.gpt63a.md#a-second-gap-a-custom-caller-can-lose-the-check-entirely) | Two inline pairs, staged custom selector: forward order completed with two reflinks and zero verification probes. Reversing the jobs or using immediate selection failed verification before publication. With mtime-only comparison, unequal-length targets with outside links remained linked, with zero probes. These were provider callers. |
| [Manifest width](recheck0.gpt63a.md#4-a-preview-fix-made-an-unrelated-read-45-times-slower) | Same 2,048-file group, four release samples after warmup per size. Medians at 0 / 128 / 512 / 2,048 unrelated rows: **7.30 / 28.36 / 87.00 / 335.63 ms**. Same binary, one ascending sweep, uncontrolled host. This confirms the scaling shape, not a fresh matched comparison or a JW latency figure. |

**Host condition:** the operator reported heavy concurrent I/O during this
recheck. Don't compare these elapsed times to earlier runs or use their ratio
as a release threshold. The [per-slot map scan](adr-manifest0.gpt63a.md#where-the-work-went)
is independently visible in the code. Count visits now and repeat matched
timings when the host is quiet.

The additional probes collect diagnostics. Their successful exit means
the experiment ran, not that the desired safety assertions passed.

## What the optimizations actually promise

- The [staging PID](../../transfer/sync/src/stream/scope.rs#L712-L750)
  is now lazy. [Phase rows](../../perf/operation/tests/phase_rows.rs)
  are live again. The retirement check now [exempts evidence bundles](../../perf/runner/tests/retirement.rs)
  rather than removing them. The changed chmod test isolates parent work.
- [Verification now reuses a ready donor map when the stamp matches](../../tree/inspect/src/sharing.rs#L499-L552).
  A fresh target compared to a prior donor observation is a different
  guarantee from two fresh maps. `ObjectStamp` is [explicitly not a live
  change counter](../../tree/observe/src/file.rs#L38-L68). Keep the faster
  scope under stable-layout assumptions and label the evidence. The old
  Wave 4 per-repair timings predate these changes.
- The device cache lives on [shared `ObservationResources`](../../tree/observe/src/resources.rs#L48-L59),
  not necessarily one walk. Define expiry for long-lived callers and
  remounts. [Lookup and recording](../../tree/observe/src/layout.rs#L579-L596)
  bracket unlocked I/O: overlapping cold misses can both probe. The donor
  cache's “zero-sized” comment also overlooks [three unconditional counters](../../tree/inspect/src/sharing.rs#L364-L414).
  These are source observations, not measured slowdowns or proof of stale results.

## Distribution rehearsal

- `cargo +stable package --offline --locked` with the five library packages
  and `diff-dirs-measure-phases` explicitly selected packaged and verified
  all six. The CLI has `publish = false`. All six warned about missing
  license and project metadata. The local registry also flagged locked
  `pin-project-lite` and `serde` family versions as yanked. Check live
  resolution before release; this was offline.
- Unpacked `diff-dirs-tree-observe` outside the workspace: `cargo +stable
  check --lib` passed; `cargo +stable test --lib --no-run` couldn't find
  `../../../tests/support/fixture.rs`. [Inspect](../../tree/inspect/src/lib.rs#L65)
  and [compare](../../tree/compare/src/lib.rs#L34) use the same external
  fixture pattern. Package verification alone doesn't run the shipped tests.
- Default `cargo doc --no-deps` for the five libraries emitted **11**
  warnings including seven stale `PartsV6` links. `cargo fmt --all --
  --check` reported differences in **34 files**. The [facade README](../../tree/api/README.md)
  still promises std-only defaults, while `cargo tree -p diff-dirs-tree-api
  -e normal` resolves `libc` on Linux.
