---
type: Example
title: Assessment-first consumers on one donor and two destinations
description: Runnable paired drift, all-interior read-only assessment and optional coordinated sync on a small common fixture.
resource: /examples/assessment-first/README.md
status: exploratory
generated: { by: "model:openai/gpt-6.2-sol#high", at: 2026-12-05 }
updated: { by: "model:google/gemini-4-neon#high", at: 2026-12-24 }
sources:
  - resource: "agy://425bb18e-e3ea-4340-a9d2-4ee926570865"
    title: Updated historical banner to point to PartsV7 and implemented examples/correspondence
  - resource: "agy://3edb1ee5-c520-4893-a0cd-058d4d7fda3c"
    title: Marked as historical pre-0.13 prototype specimen and pointed active callers to 0.13.0 examples
  - resource: "opencode://ses_dbc5dcbc0ffe6Vutf7zN7Rg1OI"
    title: Built and tested the fixture, current API calls, neutral postorder adapter and optional production mirror
  - resource: /examples/assessment-first/tests/specimen.rs
    title: Exact finishes, no-write snapshots, partial coverage, donor acquisition and mirror outcomes
  - resource: /design/execution/assessment-first0.sol62h.md
    title: Findings and limits of the experiment
---

# Assessment-first consumers

> [!NOTE]
> **Historical pre-`0.13` prototype specimen.** This exploratory crate targets
> removed `0.12` APIs (`inspect_directory`, `inspect_group`, `next_group_with`,
> `SyncCursor`) and is retained as design evidence for the `0.13.0` RFC1 split.
> For active `0.13.0` consumers, use
> [`examples/reconcile`](/examples/reconcile/README.md) (`QuiescentSync` /
> `PartsV7` via `experimental-continuation`),
> [`examples/cursor`](/examples/cursor/README.md) (`Walker` +
> `ObservationPolicy`), or
> [`examples/correspondence`](/examples/correspondence/README.md) (multi-tree
> correspondence specimens).

Run from the diff-dirs checkout. The default demonstration is read-only **after**
creating the fixture; `mirror` adds an effectful demonstration on a fresh fixture.
Each fixture is temporary. Set `ASSESSMENT_SCRATCH` to choose its parent directory
(default `$HOME/.cache/opencode/tmp`).

```sh
cargo run --locked --manifest-path examples/assessment-first/Cargo.toml
cargo run --locked --manifest-path examples/assessment-first/Cargo.toml --features mirror
cargo nextest run --locked --manifest-path examples/assessment-first/Cargo.toml --all-features
```

Both receivers have a different `changed` and an equal `equal`. The donor's
`new/` has two children: regular file `a` and empty directory `empty/`. A lacks
`new/` and has `retired/old` instead. B has paired `new/` and `new/empty/`;
its `new/a/` contains `old` and collides with the donor file.

| Consumer | Entry point | What it returns |
| --- | --- | --- |
| Ordinary drift | [`drift`](src/lib.rs) via `walk` | A has one divergent batch, B has two. One-sided interior sizes are outside its paired contract. |
| Legacy assessor | [`assess_legacy`](src/lib.rs) via `inspect_directory` | One immediate inspection per participating lane per directory; consumer-defined postorder counts. |
| Stock coordinated comparison | [`coordinated`](src/lib.rs) via `next_group_with` | Immediate counts for A+B at root, B at `new` and its clean `empty`. |
| Grouped assessor | [`assess_grouped`](src/lib.rs) via `inspect_group` | Same results as the legacy path; shares donor acquisition even at A's source-only / B's paired `new`. |
| Optional mirror | [`mirror::run`](src/mirror.rs) via `SyncCursor` | Uses production preparation and effects; copies two files per lane. Equal leaves are retained. |

A finish reports union slots below that coordinate (the directory's own slot is
counted by its parent). A collision counts once as changed, and the actual
directory side's descendants are visited separately. At the roots, counts in
`(equal, changed, source-only, target-only)` order are A `(1, 1, 3, 2)` and B
`(3, 2, 0, 1)`. Regular-file equality is by size and mtime. Each visited lane and
directory emits once in the successful in-process run, even when empty. Pruning
an edge leaves its observed boundary slot and adds an omitted-interior count to
the visited ancestors. A failed group stops this specimen and leaves the emitted
prefix; unfinished ancestors emit nothing.

The [small consumer driver](src/assessment.rs) owns recursion and results.
Its adapters use the actual library's immediate acquisition and comparison.
It assumes stable real roots; no persisted continuation or durable delivery is
implemented. The [findings](../../design/execution/assessment-first0.sol62h.md)
explain what the current APIs already provide, what remains tied to selection,
and what the donor counters do and do not measure.
