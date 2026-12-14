---
type: PerformanceEvidence
title: "0.13 cutover: release JW commands, syscall counts and semantic probes"
description: "Pinned pre/post JW and diff-dirs builds; 72 whole-command timings, separate Linux traces, preview versus execution, and provider counterexamples."
resource: /perf/results/assessment-first-013/README.md
status: measured-bounded
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-14" }
sources:
  - resource: "opencode://ses_d91e561fcffexje7cNrE7ZXVJa"
    title: "Follow-up review: built both pairs, ran timing and tracing separately, and exercised the 0.13 APIs on disposable trees."
  - resource: /perf/results/assessment-first-013/commands.py
    title: "Fixture, timed boundaries and per-command checks."
  - resource: /perf/results/assessment-first-013/cases.rs
    title: "Provider public-API cases."
  - resource: /perf/results/assessment-first-013/projections.py
    title: "Two real preview/execute pairs, one with a read-only routing ancestor."
  - resource: /perf/experiments/routes/run-jw.py
    title: "Prior disposable JJ setup and ignored-payload fixture."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native.rs"
    revision: 286a7e63003b88c364055b6c4c6a544388f04e21
    title: "Native workflow exercised by the candidate."
verification:
  method: "Alternating release binaries on fresh owned trees; separate strace invocations; direct public-API diagnostics."
  scope: "Linux, local Btrfs, default JW builds, one host, four pairs per cell, no live workspaces."
---

# 0.13 cutover evidence

These are archived diagnostics, outside both production builds. The
[provider review](/design/architecture/assessment-first-annealing1.gpt63a.md)
and [JW review](file:///home/rektide/src/jj-waltz/design/coordinated-refill/cutover-review0.gpt63a.md)
interpret the results. Both JW packages identify as `0.13.0`. Identify an
arm by **both revisions**, not `jw --version`.

| Arm | diff-dirs | jj-waltz | `jw` SHA-256 |
| --- | --- | --- | --- |
| old | `8b6afced6bc092b682be05a43f15845e82724b32` | `644c20e33ddb36ef69b0912822c37d376bc009af` | `9801e0d5800907b53955fea9b1736d3e8bd9104a083d15881eb14135c2bb54d6` |
| new | `361c02b75db404424c0e9e5cfbfc16d037dbd92b` | `286a7e63003b88c364055b6c4c6a544388f04e21` | `cb4fdc6a53101fdccbd3b498b21a6530430c28622601770902f624c9d9b5e184` |

Separate local `git archive` pairs, release builds with each JW lock, default
features, same `rustc 1.102.0-nightly (0d885462f 2026-12-07)` from the
diff-dirs checkout. Linux 7.3.0-debplus.2 x86-64, Ryzen 7 5800X, local
Btrfs, unprivileged user. Direct `/usr/local/bin/jj` 0.48.0-79319b9bf2bbf4eff60f8b16f563dfbf9ea3f113
(SHA-256 `2751f039461f696674cdeacab20087c9ae282e3da073d836d0f1d4101af8b3d2`),
no mise shim in the trials. No installation, cache drop, affinity or exclusive
host. Results are descriptive; changing fixture scale also changes run time
and host conditions.

## Whole commands

[Runner](commands.py) · [2,048 leaves](paired.csv) · [12,000 leaves](large.csv) ·
[summary code](summarize.py). One candidate N2 smoke trial preceded measurement.
No measured rows discarded, including slow first adds. Per size and lane count:
four rounds, arm order reversed each round, umasks `0077,0022,0022,0077`.
Each arm gets a fresh non-colocated repo, HOME, XDG and temporary directories.
One commit contains `.gitignore` plus 32 files. Each ignored package has eight
small nonempty regular files. In order:

1. `jw add` one or two workspaces in one invocation, `--cow --no-colocate
   --no-links --no-bookmark --copy-ignored node_modules`.
2. Clean `jw reseed` on those receivers using default refresh, `--from` the
   donor, `--allow-unbookmarked --copy-ignored node_modules --format=json`.
3. Same reseed after removing one package at N1 or **all** of A's payload at
   N2, changing one file and adding a stale leaf at the last receiver.

The timer brackets the subprocess including capture, not fixture preparation,
mutation or verification. User and system CPU are differences in
`RUSAGE_CHILDREN`; `ordinary_ms` is JW's own integer phase report. For every
command the runner checked a tracked sentinel plus **every expected payload
file** for bytes, mtime and inode separation from the donor, and absence of the
stale leaf. Every reseed also checked complete native manifests, ordinary
satisfaction, expected ordinary reflink/removal counts and zero byte-copy
fallbacks. This warms subsequent operations. We did not verify
physical extents for each timed leaf, take a full extra-name census, or time
a large tracked manifest, colocated workspaces, builders, bookmark checks,
`D ≠ S`, parallel JW, or a real project.

Medians in ms. `Δ` is the median of **per-round** `(new/old − 1)` in percent,
not the ratio of the two displayed medians. CPU columns are user/system.

| Leaves / lanes | Phase | Wall old → new | Δ | New faster | CPU old → new | Ordinary old → new |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 2,048 / 1 | add | 492 → 397 | −17.2% | 4/4 | 191/238 → 165/167 | — |
| | clean | 796 → 858 | +7.9% | 1/4 | 450/305 → 489/327 | 41 → 11.5 |
| | mixed | 765 → 873 | +14.8% | 0/4 | 446/275 → 486/344 | 41.5 → 12 |
| 2,048 / 2 | add | 787 → 608 | −21.7% | 4/4 | 315/372 → 208/284 | — |
| | clean | 1,229 → 1,453 | +18.2% | 1/4 | 759/400 → 794/580 | 68.5 → 18.5 |
| | mixed | 1,346 → 1,480 | +9.5% | 1/4 | 735/565 → 816/597 | 186.5 → 62.5 |
| 12,000 / 2 | add | 2,258 → 1,129 | −49.5% | 4/4 | 904/1,225 → 270/702 | — |
| | clean | 2,289 → 1,524 | −31.6% | 4/4 | 1,605/560 → 830/614 | 1,054.5 → 105 |
| | mixed | 2,679 → 1,974 | −26.2% | 4/4 | 1,526/1,049 → 820/876 | 1,462 → 353.5 |

## Separate traces and semantics

[Trace counts](traces.csv) are **different runs** at 2,048 leaves / N2,
one per mask/arm/phase. `strace -f` tracks the process tree. `jj` counts
`execve` lines naming the direct JJ binary. `distinct_root_argv` counts
distinct rendered `workspace root --name` argument arrays, not equivalence of
their operating contexts. `donor_dir_opens` matches `openat` with the absolute
donor `/repo/node_modules` prefix and `O_DIRECTORY`. `clone_ok` counts lines
with `FICLONE` and a zero return, including probes and tracked work. Sibling
and wrapper counts pick successful `RENAME_NOREPLACE` with a stage name,
distinguishing a moved `/root` inside a wrapper. The filters are in
[summarize.py](summarize.py); no trace-derived latency.

[Provider cases](cases.rs) → [output](cases.txt) use a separate debug build
with `parallel` compiled in, sequential calls, and the [probe manifest](probe.Cargo.toml)
and [lock](probe.Cargo.lock). The mixed clear case checks **binding only**.
The intentional policy switch at resume illustrates a missing check, not a
promise that policy changes are supported. [JW projections](projections.py) →
[results](projections.jsonl) compare the new release CLI's live inspection with
execution on the same input, then check the diagnostic path of a target-only
administrative entry. Only the preview-paired executions are traced for directory opens.
`$CASE` replaces the temporary prefix. Neither diagnostic is an assertion
that today's behavior is desirable.

## Replay

From diff-dirs with the named Git objects and the two local repositories,
use a **fresh** scratch path. The archived provider manifest expects to live
two levels below its provider checkout. For exact code on a later checkout,
put the probe two levels under the extracted candidate as shown.

```sh
e=perf/results/assessment-first-013
mkdir -p .test-agent
p=$(mktemp -d "$PWD/.test-agent/review-013.XXXXXXXX")
export TMPDIR="$p"
cp "$e"/{commands,projections,summarize}.py "$p"
build_pair() {
  mkdir -p "$p/$1"/{diff-dirs,jj-waltz}
  git archive "$2" | tar -x -C "$p/$1/diff-dirs"
  git -C ~/src/jj-waltz archive "$3" | tar -x -C "$p/$1/jj-waltz"
  cargo build --offline --release --locked -p jj-waltz --bin jw \
    --manifest-path "$p/$1/jj-waltz/Cargo.toml" --target-dir "$p/$1/target"
}
build_pair new 361c02b7 286a7e63
build_pair old 8b6afced 644c20e3
python3 "$p/commands.py" smoke
python3 "$p/commands.py" paired
python3 "$p/commands.py" trace
python3 "$p/commands.py" large
python3 "$p/summarize.py"
python3 "$p/summarize.py" trace
python3 "$p/projections.py"
q="$p/new/diff-dirs/.test-agent/probe"
mkdir -p "$q/src"
cp "$e/probe.Cargo.toml" "$q/Cargo.toml"
cp "$e/probe.Cargo.lock" "$q/Cargo.lock"
cp "$e/cases.rs" "$q/src/main.rs"
cargo run --offline --locked --manifest-path "$q/Cargo.toml"
```
