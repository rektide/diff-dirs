---
type: ExperimentGuide
title: Compare leaf staging inside one absent selected root
description: Rerun staged and direct construction in a disposable Linux build, with visible progress, failure, reflink, and syscall controls.
resource: /perf/experiments/private-subtree/README.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc5dcbc7ffeX1Hdh2LBvOpXiH"
    title: Built the pinned constructor specimen and matched timing and semantic checks
  - resource: /design/performance/opportunities0.gpt6am.md
    title: S05 proposals for leaf preparation inside already-private subtrees
  - resource: /transfer/sync/src/opaque.rs
    title: Production selected creation and private replacement paths
---

# Compare leaf staging inside one absent selected root

This Linux specimen builds one **absent directory payload**. The production
control calls the real `Applier::initialize` from the unmodified base. There
is no JJ workspace, no execution of `jw`, and no target merge. The previously
measured actual JW commands have their own [guide](/perf/experiments/routes/README.md).
See the [experiment report](/design/performance/private-subtree0.sol62h.md)
for results and implications.

| Mode | Build | Final root | Leaves |
| --- | --- | --- | --- |
| `visible` | Unmodified `8b6afced` | Created in its final location before descent | Production per-directory arenas and per-leaf renames |
| `visible-patched` | Experiment, new mode off | As above | As above; checks for build/dispatch perturbation |
| `staged` | Experiment | An owned sibling directory installed by one `renameat2(RENAME_NOREPLACE)` | Same leaf staging as production |
| `direct` | Experiment | Same absent-only root publication | Exclusive creation at leaf locations inside that private root |

The [patch](experiment.patch) applies to the scratch source extracted at
`8b6afced6bc092b682be05a43f15845e82724b32`. The example drives the existing
visitor, prepared selection, regular-file clone/stamp/mode and directory
finish kernels. The visitor excludes `__excluded__` before its metadata is
needed. The private arms require an exclusively owned mode-0700 parent;
the root is staged as a sibling so its donor mode can be finalized before
publication even when read-only. The random sibling name is observable by
anyone already able to enter the parent. A visitor can see this private work
if it goes looking for it. Through the selected final name there is no
payload until publication. On failure, the parent scope recursively cleans
its owned stage root.

## Rerun

Run from the diff-dirs checkout on Linux. Requirements: Bash, Git, Rust
Cargo, Python 3.10+, GNU coreutils, `strace`, and `xfs_io`. Use an ordinary
user and a local filesystem that supports required reflinks, shared FIEMAP
extents, exact nanosecond regular-file mtimes and `RENAME_NOREPLACE`.
The reported run used Btrfs.

```sh
base=.test-agent/private-subtree
mkdir -p "$base"
perf/experiments/private-subtree/build.sh "$base/build-new"
perf/experiments/private-subtree/run.py "$base/build-new" "$base/check-new" --semantic-only
perf/experiments/private-subtree/run.py "$base/build-new" "$base/matrix-new"

# Reproduce the additional sample with the locally installed Effect package:
perf/experiments/private-subtree/run.py "$base/build-new" "$base/payload-new" \
  --payload "$HOME/src/opencode-bus-smart/node_modules/.bun/effect@4.1.0"
```

Build and output directories must be new. Both binaries share one private
Cargo target cache; the build does not install or edit either checkout.
The runner takes an exclusive advisory flock on the absolute
`.test-agent/sol-transfer-measure.lock` shared with the other transfer
experiments. It holds the lock across fixture setup, timing, verification,
and syscall attribution. Do not separately wrap this command with the
same lock. The optional input must be stable while `cp -a --reflink=always`
snapshots it; only the snapshot is read during the experiment.

The main matrix defaults to eight balanced rounds of all four arms at 750 and
1,500 package directories, with eight small nonempty regular files each.
The files have deterministic data, modes, and fixed mtimes. All arms read the
same donor per fixture, with a fresh destination for every invocation. The
first four rounds rotate the mode order; the next four reverse direction
and rotate again. Fixture order alternates. Matched traces run separately
from timing. The receipt records time inside the Rust probe (binding through
returned result), process wall time, and child user/system CPU. Fixture
setup, metadata/content hashing, trace runs and cleanup are outside the
reported transfer intervals; verification does warm the filesystem. No
cache reset or filesystem commit/durability timing is implied.

`timing.csv` keeps every untraced row. `syscalls.csv` counts successful
stage-arena mkdirs, ordinary leaf renames, absent-only root renames and
FICLONEs from separate traces. `semantics.json` keeps the observed midpoint,
result and progress for 22 controlled checks, including actual shared
extents and two-way independent writes, a selected FIFO, a third FICLONE
failure injected after its output opens, and final-name collisions with a
file, a symlink, and empty and nonempty directories. The raw traces and
donor snapshots stay in scratch; [the result bundle](results/run.json)
identifies the measured fixtures and builds.
