---
type: ExampleGuide
title: Production reconciliation across fresh processes
description: Runnable source-to-many synchronization with application-owned versioned JSON, native path spelling, bounded calls and production-kernel effects.
resource: /examples/reconcile/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: 2026-10-28 }
updated: { by: "model:google/gemini-4-neon#high", at: 2026-12-24 }
sources:
  - resource: "agy://425bb18e-e3ea-4340-a9d2-4ee926570865"
    title: Synced reconcile example README with 0.13/1.0 QuiescentSync, PartsV7 (experimental-continuation), and current --steps/--drain/--prune/--abort CLI
  - resource: "opencode://ses_e5009bd83ffehhoGoyVjYkbBmu"
    title: Adopts provider 0.12 and v5 transport with required nullable per-entry recipe identities and strict profile decoding
  - resource: "opencode://ses_e61a61730ffeutznwHTPSh88xz"
    title: Connects the verified saved-state inspection fixture to the production process example
  - resource: "opencode://ses_e74387c29ffep4tyaHAb72eQ86"
    title: Migrates receiving pins to provider0.9; listed-only metadata effects leave ordinary version4 totals unchanged
  - resource: "opencode://ses_e744de129ffeJFNaoEhNajEXMV"
    title: Adopts provider0.8 and version4 postcheck-bound continuation with explicit codec vocabulary
  - resource: opencode://ses_e7a2771c3ffez3sv1oPgD5gPH4
    title: Promotes contextual selected semantics and resumed-effect evidence, then records the explicit schema3 retention-accounting correction
  - resource: /design/architecture/execution0.sol61x.md
    title: Provider 0.3 adoption, common semantic validation and 15 passing process cases
  - resource: /design/architecture/execution1.sol61x.md
    title: Generic v2 transport, fresh-process contextual comparison and 18 passing reconcile cases
  - resource: /design/architecture/execution2.sol61x.md
    title: Actual contextual A-accepted/B-unstarted process continuation and 20 passing reconcile cases
  - resource: /design/architecture/execution3.sol61x.md
    title: Verified schema3 transport and separate deviation/retention totals
  - resource: "opencode://ses_e7be6b24fffeDISpWdV1xNbqhD"
    title: Adopts exact 0.2 library pins and locks and extends the example's action vocabulary for source-only conditional routing
  - resource: "opencode://ses_e7e6c1941ffeFqyy1fEbFTKVmf"
    title: Reviews the delivered process consumer, fixes explicit-subset failure publication and the complete-file transport limit, and verifies wide diagnostic counters
  - resource: "opencode://ses_e7e8964e7ffe0nSda1UFEvX5PL"
    title: Implemented production sync continuation and this independent transport/CLI consumer, then verified partial lane heads and accepted decisions through new processes
  - resource: /transfer/sync/README.md
    title: Streaming SyncStream and opt-in experimental-continuation QuiescentSync/PartsV7 contract
  - resource: /tree/compare/src/walker.rs
    title: Unified Walker traversal, lent observation groups, and postorder finish/cleanup steps
  - resource: /examples/walk/src/codec.rs
    title: Earlier example precedent for separate cursor publication outside tree roots; its local codec dependency is not used here
---

# Production reconciliation across fresh processes

This runnable consumer uses [`QuiescentSync` and `PartsV7`](/transfer/sync/README.md#quiescent-continuation-quiescentsync-and-partsv7)
(enabling the opt-in `experimental-continuation` feature on
`diff-dirs-transfer-sync`), driving the streaming `SyncStream` and unified
`Walker` engine across fresh processes. Every mutation uses sync's staged
copy/reflink, literal-link, removal, collision, metadata, and permission
kernel; `Walker` owns admitted multi-lane directory traversal.

The package is excluded from the root workspace: building it is explicit, and its
Serde/JSON/Clap transport dependencies do not enter the library's default dependency
graph. It needs no local codec project or universal continuation framework.

## Run

Source and destinations must be real directories under stable, nonhostile
caller ownership. Destination roots must be disjoint from each other and from
the source. The cursor's existing parent must lie outside every tree.

From the repository root:

```sh
cargo run --manifest-path examples/reconcile/Cargo.toml -- start \
  --source /data/source --target A=/data/target-a --target B=/data/target-b \
  --copy-policy copy --cursor /data/checkpoints/reconcile.json \
  --steps 1 --drain

cargo run --manifest-path examples/reconcile/Cargo.toml -- resume \
  --cursor /data/checkpoints/reconcile.json --steps 0
```

The first command runs up to `--steps N` `Walker` steps and pauses cleanly at a
quiescent boundary (with `--drain`, settling any active pinned directory scope
through its closing `Step::Finish`). The second is an independent process:
callbacks and policies are reconstructed from saved configuration, not restored
from serialized code. On `resume`, `--steps 0` runs to completion.

`--copy-policy` is required: `copy`, `reflink-required`, or `reflink-or-copy`.
Required reflinks never silently fall back. `--steps` bounds `Walker` steps
(not bytes, memory, syscalls, or latency); without `--drain`, a hard step
budget stops at the quiescent parent boundary before entering a pinned child
scope, or returns `BusyPinnedRegion` if already inside a pinned scope.

Optional explicit example policies on `start`:

```sh
# B preserves this name and subtree before child metadata acquisition.
--preserve B=a

# A refuses this actual observed slot.
--refuse A=opaque/bad
```

There are no built-in foreign-directory names or ignore defaults. Relative rule
paths, their native spelling, and their policy descriptors are verified on
resume before touching disk. Only one refusal path per target is supported by
this example.

## Controls and continuation boundaries

See the [experimental continuation reading guide](/doc/continuation/README.md)
for `PartsV7` semantics, pinned-region rules, and current wire/policy limits.

`resume` also exposes explicit controls:

```sh
# Prune pending unentered children for target B before stepping to completion.
cargo run --manifest-path examples/reconcile/Cargo.toml -- resume \
  --cursor /data/checkpoints/reconcile.json --steps 0 --prune B

# Abort all active lanes and unwind open scopes cleanly.
cargo run --manifest-path examples/reconcile/Cargo.toml -- resume \
  --cursor /data/checkpoints/reconcile.json --steps 0 --abort
```

Stdout is one JSON diagnostic object (`steps`, `stop`, `checkpoint_written`,
`cursor_superseded`, `root_hooks`, and per-lane `reports` with status,
satisfaction/exclusion/prune counts, finished directories, visible work, and
completed progress). Exit status **0** means a successful pause or completion;
**2** means returned lane failures; **1** means a command, schema, validation,
binding, publication, or other global error. Healthy lanes can complete even
when another lane failed.

## Transport and effect boundaries

[`transport.rs`](src/transport.rs) defines explicit application DTOs under
`schema = "diff-dirs.reconcile-example.v7", version = 7` (`PARTS_V7_VERSION`),
wrapping `diff_dirs_transfer_sync::PartsV7<LaneContext>`. Unknown fields,
legacy versions (`v3`/`v5`/`v6`), incompatible policy descriptors, and invalid
saved state are rejected before touching disk.

[`NativeString`](src/native.rs) stores Unix bytes or Windows UTF-16 units so
roots, basenames, and rule paths never pass through lossy Unicode conversion.
The 32 MiB document limit bounds transport bytes, not total parsing or frontier
memory.

Cursor publication uses a separate staged complete-file replacement outside the
trees. Its parent is resolved and checked before effects. If a process exits
inside a pinned region without `--drain` (`BusyPinnedRegion`), any stale
pre-mutation cursor file is removed (`cursor_superseded: true`). Publication
failure does not roll back tree effects, and no crash-durability or
exactly-once delivery guarantee is made.

## Verification

```sh
cargo test --locked --offline --manifest-path examples/reconcile/Cargo.toml
cargo clippy --locked --offline --manifest-path examples/reconcile/Cargo.toml --all-targets -- -D warnings
```

The process suite in [`tests/process.rs`](tests/process.rs) exercises separate
executable invocations across quiescent pause/resume, hard step budgets vs.
`--drain`, `BusyPinnedRegion` stale-cursor supersession, preserve/refusal
isolation, caller `--prune`, non-UTF-8 pending directories, changed working
directories with bound relative roots, policy-descriptor drift refusal, and
forward-only `v7` rejection of legacy `v6`/`v5` checkpoints.
