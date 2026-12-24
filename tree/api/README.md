---
type: CrateGuide
title: Public tree comparison facade
description: Convenient exports of immediate inspection, unified Walker traversal, and read-only audits without filesystem effects.
resource: /tree/api/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-22 }
updated: { by: "model:google/gemini-4-neon#high", at: 2026-12-24 }
sources:
  - resource: "agy://425bb18e-e3ea-4340-a9d2-4ee926570865"
    title: Removed retired coordinated/Parts section and documented the 0.13/1.0 diff-dirs-tree-api facade surface and experimental-continuation gate
  - resource: "agy://c5b9ba28-4b38-4d43-978f-c5b37bc04c6a"
    title: Updated dependency description to document libc on Unix/Linux and self-contained test fixtures
  - resource: "opencode://ses_e7eb31c84ffev4GUeYjdmZO7mY"
    title: Connects the delivered coordinated module and its continuation owner to the facade guide
  - resource: "opencode://ses_e9d314c29ffeboK450qrHM3qhF"
    title: Relocated the public facade, API integration tests and perf example into the path-derived workspace
  - resource: /design/architecture/draft2.gpt6a.md
    title: Accepted crate ownership, dependency direction and relocation scope
  - resource: /README.md
    title: Maintained comparison specification and embedding contract
  - resource: /tree/api/src/lib.rs
    title: Same-identity exports from inspection and comparison
  - resource: /doc/api/v1-surface.txt
    title: Checked-in v1.0 public API export inventory across all six library crates
---

# Public tree comparison facade

`diff-dirs-tree-api` is the convenient embedding entry point. Rust imports use
`diff_dirs_tree_api`; the old root package `diff-dirs` no longer exists. The
[`diff-dirs` executable](/app/cli/Cargo.toml) keeps its command name.

This crate re-exports the same inspection types and comparison functions, not a
second implementation. [Inspection](../inspect/README.md) owns neutral
`ObservationPolicy`, `DirectoryManifest`, immediate facts, and comparison
recipes; [comparison](../compare/README.md) owns unified `Walker` traversal,
bounded prefetch, `Walk` / `PoolWalk`, prefix summaries, and read-only audits.
Neither depends on the facade or on
[filesystem synchronization](/transfer/sync/README.md).

## Exported `0.13` / `1.0` surface

- **Unified multi-lane traversal:** [`Walker`](../compare/README.md#unified-walker-pull-traversal),
  `WalkerConfig`, `LaneSpec`, `Step::{Group, Finish, Cleanup}`, `GroupVisit`,
  `DirFinish`, `CleanupFrame`, `CommitPlan`, `LaneCommit`, `ChildChoice`,
  `LaneOutcome`, and `Coverage`.
- **Neutral observation & manifests:** `ObservationPolicy`, `ObserveAll`,
  `DirectoryInput`, `DirectoryManifest`, `DeclaredDirectory`, `DeclaredEntry`,
  `DeclaredRole`, `FocusedEntry`, `ComparisonRecipe`, `Demand`, `SideDemands`,
  `Correspondences`, `CorrespondenceScratch`, and `ObservationResources`.
- **Compatibility paired walks & read-only audits:** `Walk`, `walk`,
  `walk_checked`, `walk_scoped`, `walk_with_options*`, `PoolWalk` /
  `walk_in_pool*` (under feature `parallel`), `Check`, `Scope`, `audit`, and
  `audit_scoped`.
- **Read-only boundary & continuation gate:** The facade stays strictly
  read-only; filesystem effects live in
  [`diff-dirs-transfer-sync`](/transfer/sync/README.md). Snapshot restoration
  primitives (`experimental-continuation`) are feature-gated directly on
  `diff-dirs-tree-compare` and `diff-dirs-transfer-sync` and are **not**
  re-exported by `diff-dirs-tree-api` by default. See the checked-in
  [v1.0 public API inventory](/doc/api/v1-surface.txt) for exact exports across
  all feature sets.

Default builds depend only on `std` plus `libc` on Unix/Linux (via
`diff-dirs-tree-observe` for no-follow `fstatat` and extended-attribute
syscalls; verify with `cargo tree -p diff-dirs-tree-api -e normal`).
`file-comparison` enables optional content/layout checks (`xxhash-rust` and
Linux `rustix`). `parallel` forwards to inspection/comparison and adds a direct
optional Rayon dependency. `native-dirent` forwards the opt-in Linux/nightly
backend; it is never a default. `phase-diagnostics` and `phase-histograms`
forward per-run phase accounting. `walk()` remains sequential regardless of
features.

API integration tests live in `tests/` with their self-contained fixture helper
in `tests/support/mod.rs`:

```sh
cargo nextest run -p diff-dirs-tree-api --all-targets
cargo test -p diff-dirs-tree-api --doc
```

The [root specification](/README.md) governs behavior. The
[performance guide](/perf/README.md) owns harness commands and timing boundaries;
relocation itself was not a performance result. The subsequent
[rebuild](/design/architecture/rebuild0.gpt6a.md) records coordinated implementation
and its verification separately.
