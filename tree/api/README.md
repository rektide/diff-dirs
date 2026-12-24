---
type: CrateGuide
title: Public tree comparison facade
description: Convenient exports of immediate inspection, paired traversal and coordinated source-to-many continuation, without filesystem effects.
resource: /tree/api/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-22 }
updated: { by: "model:openai/gpt-6-astra#high", at: 2026-10-28 }
sources:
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
---

# Public tree comparison facade

`diff-dirs-tree-api` is the convenient embedding entry point. Rust imports use
`diff_dirs_tree_api`; the old root package `diff-dirs` no longer exists. The
[`diff-dirs` executable](/app/cli/Cargo.toml) keeps its command name.

This crate re-exports the same inspection types and comparison functions, not a
second implementation. [Inspection](../inspect/README.md) owns immediate facts,
visitor policy and validated plans; [comparison](../compare/README.md) owns paired
and coordinated traversal, pruning, audits, summaries and owned continuation.
Neither depends on the facade or on
[filesystem synchronization](/transfer/sync/README.md).

`diff_dirs_tree_api::coordinated` re-exports the comparison owner's module. Its
`Coordinated` machine shares source observations across destination lanes and
retains partial ancestor frames, child memberships and controls through `Parts`.
The [coordinated guide](../compare/README.md#coordinated-comparison) owns construction,
binding, per-call policy loans and restoration. The separate sync crate composes
that frontier with production effects; the facade itself stays read-only.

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
