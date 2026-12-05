---
type: ExperimentGuide
title: Hold an output parent through sibling publication
description: A Linux patch and actual JW release-build controls for scoped parent reuse, fd-relative publication, and fresh destination checks.
resource: /perf/experiments/parent-relative/README.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc5dcbc1ffeoidtTPOeCszVrq"
    title: Built and verified the scoped publication controls, kernel tests, and fresh JW add measurements
  - resource: /transfer/sync/src/kernel.rs
    title: Actual destination binding, directory lease, staging, publication, and cleanup
  - resource: /perf/experiments/routes/README.md
    title: Original JW fixture and indexed versus uncached route measurements
---

# Hold an output parent through sibling publication

[Findings and scope](/design/performance/parent-relative0.sol62h.md).
[The experiment patch](publication.patch) targets diff-dirs `8b6afced`. It
changes the actual `BoundDestination` and `DirectoryScope` used by fresh
`jw add --copy-ignored node_modules --cow`; it does not edit either source
checkout. All modes prepare the same contents in the actual private arena,
check the destination immediately before publication, and apply the same
grant. A run creates a disposable donor, receiver, JJ configuration, and JW
state, then checks the entire payload tree, file contents, modes, and mtime
outside the timing interval.

## Rerun

Run from the diff-dirs checkout on Linux with Btrfs or another reflink
filesystem, cached locked Cargo dependencies, stable Rust (tested on 1.99),
Python 3.10+, Git, and JJ 0.47.1. Syscall verification uses `strace` and the
captured Linux x86-64 call spellings. Output directories must be new. The
driver takes the shared `.test-agent/sol-transfer-measure.lock` across each
matrix. The build command uses that lock too so it does not contend with
another measurement.

```sh
exp=perf/experiments/parent-relative
scratch=.test-agent/parent-relative
mkdir -p "$scratch"
flock "$PWD/.test-agent/sol-transfer-measure.lock" \
  "$exp/build.sh" ~/src/jj-waltz "$scratch/build-new"

"$exp/run.py" "$scratch/build-new" "$scratch/trace-new" \
  --jj /usr/local/bin/jj --packages 2 --shapes deep --repeats 1 --observe strace
"$exp/trace.py" "$scratch/trace-new"

"$exp/run.py" "$scratch/build-new" "$scratch/timing-new" \
  --jj /usr/local/bin/jj --repeats 5
"$exp/run.py" "$scratch/build-new" "$scratch/counts-new" \
  --jj /usr/local/bin/jj --repeats 1 --observe counts \
  --modes indexed uncached absolute-at reopen held-absolute held-relative

"$exp/summarize.py" timing "$scratch/timing-new"
"$exp/summarize.py" counts "$scratch/counts-new"
```

The build uses only Git archives of pinned diff-dirs and JW revisions. It
builds stock JW before applying the diff-dirs patch, then enables the existing
opt-in route probe in the scratch JW adapter and builds the experiment. For
timing, the probe's counts and trace are off in every mode; `uncached` uses
its route-policy switch alone. Run shapes broad and deep (the same 8-leaf
packages under a 24-component shared chain) at 750 and 1,500 packages.
Use `--packages 750` to run a smaller matrix. Trials are blocked by repeat,
shape and package count; mode order rotates across repeats. Only one fixture
exists at a time. The driver stores timing, build identity, and any enabled
route counts and syscall traces.

| Mode | Route admission at publication | Destination check and rename |
| --- | --- | --- |
| `stock` | Original epoch, every time; untouched release control | std, absolute paths |
| `indexed` | Same epoch, every time, in the patched binary | std, absolute paths |
| `uncached` | Walk all ancestor names every time; no application epoch retention anywhere | std, absolute paths |
| `absolute-at` | Indexed, every time | rustix, both names absolute via `AT_FDCWD` |
| `reopen` | Indexed, every time; reopens the parent for each publication | rustix, both names relative to that FD |
| `held-absolute` | Indexed once on opening the parent, then skip repeated publication admission | rustix, both names absolute via `AT_FDCWD` |
| `held-relative` | Indexed once on opening the parent, retain it across siblings | rustix, both names relative to the held FD |

The experiment retains up to 16 simultaneous publication-parent FDs process-wide.
A saturated budget falls back to indexed absolute routing without waiting.
Successful acquisitions are owned by the active scope or transient publication
and released by RAII. The FD is opened for traversal using
`O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`. Route-epoch invalidation and
other source and destination observations remain in place. The stage-slot
source of an fd-relative rename is `arena/basename`; the destination is one
basename. Arena creation, staged-file open, source open, directory creation,
permission lease/finalization and cleanup retain the base implementations.
The checks do not make publication race-free against another writer.

For the patch's adversarial fixtures (collision, refusing a link route, parent
rename, bounded acquisition, independent output scopes, and release during
cleanup after a failed publication), use the patched scratch source:

```sh
(
  cd "$scratch/build-new/diff-dirs"
  ulimit -n 24
  CARGO_TARGET_DIR="$PWD/../target" cargo +stable test --locked --offline --release \
    -p diff-dirs-transfer-sync --lib kernel::parent_relative::tests -- --test-threads=1
)
```

The two-output fixture joins two independent scopes in the real publication
kernel on one epoch; the CLI timing matrix uses one receiver. The rename
fixture restores the original route before path-based cleanup. See the
[report](/design/performance/parent-relative0.sol62h.md) for what that
deliberate split means for a production name-binding contract.
