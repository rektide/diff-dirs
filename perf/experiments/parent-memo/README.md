---
type: ExperimentGuide
title: Descriptor-free admission reuse in JW leaf publication
description: Reproduce a scope-local publication memo crossed with indexed and uncached route admission in isolated default-release JW adds.
resource: /perf/experiments/parent-memo/README.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc4a80d6ffdoYjvmntUh48w7E"
    title: Implemented the positive-only publication memo, adapted the existing JW fixture, and verified behavior and timing
  - resource: /perf/experiments/parent-relative/README.md
    title: Previous isolated build, matched fixtures, route counters and syscall verifier
  - resource: /transfer/sync/src/kernel.rs
    title: Scope ownership, write lease, stage arena and named-path publication
  - resource: /tree/inspect/src/epoch.rs
    title: Indexed and uncached no-follow route admission
---

# Descriptor-free admission reuse in JW leaf publication

[Results and limits](/design/performance/parent-memo1.sol62h.md).
[The patch](admission.patch) targets diff-dirs
`8b6afced6bc092b682be05a43f15845e82724b32` directly. That baseline already
contains the route experiment feature. The first wave's descriptor patch
is not an input. `prepare.sh` restores the first wave's scripts from
`a164a980ca6d7656d17f5e44d4a7c64adbdccf11` and applies
[a small harness patch](harness.patch) to change only the publication
experiment, mode settings and analysis contrasts. The code archives are
built against jj-waltz `644c20e33ddb36ef69b0912822c37d376bc009af`.

| Mode | Parent admission for leaf publication | All other route admissions |
| --- | --- | --- |
| `stock` | Every time | Stock index; untouched binary |
| `indexed` | Every time | Indexed |
| `indexed-memo` | First successful admission in each scope | Indexed |
| `uncached` | Every time | Uncached |
| `uncached-memo` | First successful admission in each scope | Uncached |

Every mode uses the same fresh, no-follow leaf check and absolute rename.
The memo uses the ordinary full-route validator on first use, under the
selected route policy. The four factorial modes use one patched binary with
the same feature set. The index policy switch is independent of the optional
counters, which are off in timing runs.

## Build and run

Run from the diff-dirs checkout on Linux and a reflink filesystem, with
Git, Python 3.10+, stable Rust, cached locked Cargo dependencies, strace
for the syscall fixture, and an appropriate JJ binary. Keep run directories
new. The runner takes the shared measurement lock for each matrix.

```sh
exp=perf/experiments/parent-memo
scratch=.test-agent/parent-memo
harness=$("$exp/prepare.sh")
lock="$PWD/.test-agent/sol-transfer-measure.lock"
flock "$lock" "$harness/build.sh" ~/src/jj-waltz "$scratch/build"

"$harness/run.py" "$scratch/build" "$scratch/trace" \
  --jj /usr/local/bin/jj --repeats 1 --observe strace --packages 2 --shapes deep
"$harness/run.py" "$scratch/build" "$scratch/timing" \
  --jj /usr/local/bin/jj --repeats 5
"$harness/run.py" "$scratch/build" "$scratch/counts" \
  --jj /usr/local/bin/jj --repeats 1 --observe counts \
  --modes indexed indexed-memo uncached uncached-memo
"$harness/run.py" "$scratch/build" "$scratch/broad-followup" \
  --jj /usr/local/bin/jj --packages 1500 --shapes broad --repeats 5 \
  --modes indexed indexed-memo uncached uncached-memo

"$harness/summarize.py" timing "$scratch/timing"
"$harness/summarize.py" timing "$scratch/broad-followup"
"$harness/summarize.py" counts "$scratch/counts"
"$harness/trace.py" "$scratch/trace"
```

This runs actual `jw add --copy-ignored node_modules --cow` with default
JW features and a release build, adding only the scratch route adapter
to the experiment binary. Each trial has its own donor, receiver, JJ config
and JW state. The default shapes have 750 or 1,500 packages of eight small
nonempty files, either broad or beneath 24 additional levels of shared
ancestry. The reused driver measures command wall, user and system time
and then validates the complete payload tree, bytes, modes and mtimes.

## Behavior checks

In the patched scratch archive, with no route capture env vars:

```sh
(
  cd "$scratch/build/diff-dirs"
  export CARGO_TARGET_DIR="$PWD/../target"
  export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none
  rustfmt +stable --edition 2024 --check transfer/sync/src/parent_memo_tests.rs
  cargo +stable test --locked --offline --release -p diff-dirs-transfer-sync --lib
  cargo +stable test --locked --offline --release -p diff-dirs-transfer-sync \
    --lib --features route-experiment,parallel kernel::parent_memo_tests
  export DIFF_DIRS_PARENT_MEMO=1 DIFF_DIRS_SYNC_REQUIRE_REFLINK=1
  cargo +stable test --locked --offline --release -p diff-dirs-transfer-sync \
    --features route-experiment,parallel --test conditional
  cargo +stable test --locked --offline --release -p diff-dirs-transfer-sync \
    --features route-experiment,parallel --test checked clean_repeat_has_zero_progress
  cargo +stable test --locked --offline --release -p diff-dirs-transfer-sync \
    --features route-experiment,parallel --test sync sibling_batches_preserve_collision_names
  cargo +stable clippy --locked --offline --release -p diff-dirs-transfer-sync \
    --features route-experiment,parallel --lib -- -D warnings
)
```

The kernel fixtures isolate startup and matching, first admission and
retry, two concurrently publishing scopes plus sibling contention within
each, collision and rename failures with cleanup, and a controlled
out-of-contract replacement of a live parent. The reused integration cases
exercise the regular applier with the experiment switch enabled.
