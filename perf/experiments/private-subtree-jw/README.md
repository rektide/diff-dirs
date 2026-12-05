---
type: ExperimentGuide
title: Rerun private payload publication in a fresh JW add
description: Pin both repositories, opt into staged or direct construction at the paired frontier, and measure and check a disposable creation lifecycle.
resource: /perf/experiments/private-subtree-jw/README.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc4a80d6ffewtMU5rIfdal0og"
    title: Integrated the private subtree specimen with fresh JW creation and ran the comparison
  - resource: /perf/experiments/private-subtree/README.md
    title: First-wave private kernel, failure controls, and same-parent constraint
  - resource: /perf/experiments/parent-relative/README.md
    title: Pinned paired-workspace build and timing precedent
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    title: Consumer boundaries and decisions for the second wave
---

# Rerun private payload publication in a fresh JW add

[Report](/design/performance/private-subtree-jw1.sol62h.md) ·
[Build](build.sh) · [Driver](run.py) · [Timing summary](summarize.py)

This Linux experiment compares four arms against one fresh, absent JW
receiver per trial. `stock` is an unmodified binary. `off` uses the patched
binary with the same visible creation path and a core timer. `staged` and
`direct` publish one selected absent ignored directory from a same-parent
stage, with or without per-leaf staging. The experiment requires the
immediate parent to have the effective UID and mode `0700` at stage
allocation. It fails explicitly on an ineligible parent; it never relaxes
that parent to make it eligible or substitutes a visible copy. A selection
with no matches has no payload phase, as in unmodified JW.

## Build and run

Use an unprivileged Linux user, a local reflink filesystem for scratch, the
two pinned Git objects, stable Rust with the archived lockfile dependencies
cached, and a standalone JJ executable. The controls use `strace` and
`xfs_io`; `--mount-control` also requires unprivileged user/mount namespaces
and mounts a temporary tmpfs there. The example is from the diff-dirs root:

```bash
scratch=.test-agent/private-subtree-jw
experiment=perf/experiments/private-subtree-jw
mkdir -p "$scratch"
"$experiment/build.sh" "$HOME/src/jj-waltz" "$scratch/build-rerun"
"$experiment/run.py" "$scratch/build-rerun" "$scratch/authority-rerun" \
  --jj /usr/local/bin/jj --only authority
"$experiment/run.py" "$scratch/build-rerun" "$scratch/controls-rerun" \
  --jj /usr/local/bin/jj --only controls --mount-control
"$experiment/run.py" "$scratch/build-rerun" "$scratch/timing-rerun" \
  --jj /usr/local/bin/jj --only timing --packages 1500 --repeats 8 \
  --payload "$HOME/src/blockrek/node_modules"
"$experiment/summarize.py" "$scratch/timing-rerun/timing.csv"
```

All output directories must be new. `--only all` (the default) runs the
three suites in that order. Omit `--payload` for the synthetic matrix alone;
an alternative installed dependency tree is a different fixture. The
driver makes one CoW snapshot and copies from that disposable snapshot for
each new donor. It stops on failed clones rather than replacing reflinks
with copied bytes. Both archived build binaries, their revisions, compiler
information, and patch fingerprints stay under scratch. For runtime, the
driver isolates HOME, XDG directories, JJ config, and the JJ executable
on PATH, and takes `.test-agent/sol-transfer-measure.lock`. The option and
hooks exist only in the disposable patched binary.

## What changes and when

[Build](build.sh) pins JW `644c20e3` and diff-dirs `8b6afced`. It reads the
first-wave [specimen patch](/perf/experiments/private-subtree/experiment.patch)
from commit `6c2484ed` and applies it without the standalone initialize
adapter. It then applies the [paired-frontier delta](paired.patch) and the
[JW lifecycle adapter](jw.patch), and builds
with the existing default serial features. The path is actual
`jw add receiver --cow --no-colocate --bookmark receiver --copy-ignored …`,
with the same frozen selection, mount topology guard, CoW probe,
workspace-relative `Auxiliary` visitor, paired frontier, native checkout
and record, required links, and existing failure rollback. The opt-in
recognizes one finalized selected absent `Create` action, while the actual
run remains rooted at the workspace. Neither the provider's root
initialization path nor a walk rooted at the selected payload is used.

The **authority** suite exercises inherited umask and explicit `0022`,
`0002`, and `0077`. It observes a default sibling workspace and some
custom nested selections with existing or newly installed routing
ancestors. A hook samples same-parent state immediately before
publication. It makes no permission change there. The scratch hierarchy
is independently private for fixture isolation; that does not make its
descendant immediate parent have mode `0700`.

The **controls** suite uses two packages and deliberately read-only
payload and first-package directories. A trace checks the payload FICLONE
count and stage/rename pattern. A separate run injects EIO at the real
second-package FICLONE in each arm, using the success trace to identify
the syscall occurrence and checking the actual injected FD. The
publication hook inserts a file, dangling link, or empty directory at the
last possible test seam before `RENAME_NOREPLACE`. The post-provider
observer records the workspace, receiver record, link visibility, partial
payload, stage cleanup, and colliding inode before normal JW rollback.
The driver separately checks the final workspace path, JJ registration,
bookmark, and JW record. All collision names created by the hook are
inside its own disposable receiver.

The **timing** suite forces the same command umask `0077` for **all**
arms. Trial setups and validity checks are outside the command timer.
The timer covers the process and its subprocesses; the patched core
interval measures binding and executing the paired provider (after JW's
selection and validation, before required-link application). The stock
binary has no core timer. Each repeat rotates arm order. The traces,
hooks, FIEMAP, and deliberate failures run separately. Every timed add
is checked for selected file bytes, nanosecond mtime and mode, directory
mode, literal symlink targets, checkout registration, bookmark, management
record, tracked file, and successful configured link.

Checked-in receipts: [timing run and build fingerprints](results/run.json),
[fixture fingerprints](results/fixtures.json), [whole-command and core times](results/timing.csv),
[parent authority](results/authority.json), and [control evidence](results/controls.json).
