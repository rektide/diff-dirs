---
type: PerformanceEvidence
title: "After Slice 3: clean streams, sibling writes and boundary cases"
description: "Frozen public-API probes for the pre-Slice-4 review, including 96 release samples, a separate allocation census, a syscall count and disposable-tree counterexamples."
resource: /perf/results/assessment-first-cb851f62/README.md
status: measured-bounded
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-13" }
sources:
  - resource: "opencode://ses_d91e561fcffexje7cNrE7ZXVJa"
    title: "Built and ran the two probes on local Btrfs for the architectural assessment."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "SyncStream driver and reports under review."
  - resource: /transfer/sync/src/lib.rs
    revision: cb851f62faa9638814b8446eb8ef83c26816439d
    title: "Same-checkout mirror control using Applier."
  - resource: /perf/results/assessment-first-cb851f62/clean.rs
    title: "Fixture, timing boundaries, allocation wrapper and assertions."
  - resource: /perf/results/assessment-first-cb851f62/cases.rs
    title: "Disposable public-API scenarios and trace fixture."
verification:
  method: "Release timing, separate counted allocator build, debug filesystem cases, and a separate strace run."
  scope: "One unprivileged Linux host, default features, sequential. No JJ or JW process in these samples."
---

# After Slice 3: the evidence behind the review

The two probe sources are **archived consumers** of diff-dirs
`cb851f62faa9638814b8446eb8ef83c26816439d`, outside the build. Their API
dependencies are deliberately frozen here. Both use [this manifest](probe.Cargo.toml)
and [standalone lock](probe.Cargo.lock), not the provider workspace's lock.
Host: Ryzen 7 5800X, Linux 7.3.0-debplus.2 x86-64, local Btrfs,
`rustc 1.102.0-nightly (0d885462f 2026-12-07)`. No CPU pinning, host
exclusivity, cache dropping or CPU-time measurement.

## Clean API comparison

[clean.rs](clean.rs) creates separate source, A and B trees. Each has 8,192
empty files with fixed exact mtime, in either one child or 1,024 children.
One warmup per arm, then 12 cyclically rotated rounds per shape in one release
process. Each arm occupies each position three times. Shape order is fixed.
Construction/bind, traversal, report, assertions and disposal are timed.
All use `ReflinkRequired`; all report zero work. `mirror` must return a clean
observed summary. Streams must complete every lane, return every directory
finish and count one donor listing per directory and one donor metadata
acquisition per entry. These are different APIs with different reports and
binding checks. The fixture does not test equivalence of their guarantees.

| Arm | One × 8,192, ms median [range] | 1,024 × 8, ms median [range] | Peak requested live bytes above entry, one / many |
| --- | ---: | ---: | ---: |
| 0 · `mirror` A | 34.89 [34.19–35.34] | 64.66 [63.13–68.58] | 18,382,082 / 2,253,562 |
| 1 · `SyncStream` A | 28.18 [27.32–31.96] | 41.81 [41.34–48.02] | 13,521,175 / 2,411,735 |
| 2 · one stream A+B | 46.81 [45.10–48.85] | 65.57 [63.88–76.34] | 19,815,237 / 3,996,531 |
| 3 · stream A then stream B | 55.51 [54.82–61.17] | 84.23 [82.44–87.81] | 13,521,175 / 2,411,735 |

[Timing](timing.csv) and [allocation](allocation.csv) columns, no header:
`child_dirs, round, arm, wall_us, requests, requested_bytes, peak_live_delta`.
All samples retained. The final three fields are zero placeholders in the timing
build. Use only the final three fields of the separate `measure` build (two
rounds; same peaks in each). It counts Rust global allocation requests, counting
realloc as one request for the new size and replacing the old live size. It
doesn't measure allocator overhead, transient physical realloc overlap, kernel
memory or RSS. The library's own standard stream counters remain active.

## Boundary cases and trace

[cases.rs](cases.rs) prints **observed behavior**, including failures of the
intended contract. See [umask 0077](cases-0077.txt) and [umask 0022](cases-0022.txt).
The only difference was inherited setgid on the created directory. Everything,
including the symlink referent and simulated local data, is under a fresh owned
temporary directory. `replace` injects a clone-stage error; the other cases use
normal filesystem operations. `resume` changes the effect setting deliberately;
the malformed pending path is only passed to `validate()`.

In a separate debug `trace` invocation the receiver exists, `payload/` does
not, and the donor has 64 one-byte regular files inside `payload/`. The stream
returned 2 donor listings, 65 donor metadata acquisitions, 1 target listing,
0 target metadata acquisitions, 21 route checks, 64 reflinks and 1 mkdir.
[Trace counts](trace-counts.csv) are from `strace -qq -e trace=%file,ioctl -s 400`:
the closing quote in the first filter picks the exact destination directory,
the trailing slash picks its children. There were 64 no-follow `statx` calls
on **that same directory** and 64 exclusive output opens. These filters are
not a census of all calls. No timing from tracing is used.

## Replay

From a checkout containing the evidence and the named Git object, use an
unused directory under project scratch. Paths and host conditions affect
the numbers. The sources were rustfmt-formatted for archiving; the clean
measurement and the trace predate formatting. The ordinary cases include two
additional lifecycle probes and were run after formatting.

```sh
e=perf/results/assessment-first-cb851f62
base=.test-agent/replay-cb851f62
mkdir -p .test-agent
mkdir "$base"
git archive cb851f62faa9638814b8446eb8ef83c26816439d | tar -x -C "$base"
p="$base/.test-agent/rfc1-annealing"
mkdir -p "$p/src/bin"
cp "$e/probe.Cargo.toml" "$p/Cargo.toml"
cp "$e/probe.Cargo.lock" "$p/Cargo.lock"
cp "$e/cases.rs" "$p/src/main.rs"
cp "$e/clean.rs" "$p/src/bin/clean.rs"
export TMPDIR="$PWD/$p"
cargo run --locked --release --manifest-path "$p/Cargo.toml" --bin clean
cargo run --locked --release --manifest-path "$p/Cargo.toml" --bin clean --features measure
cargo build --locked --manifest-path "$p/Cargo.toml" --bin anneal-probe
(umask 0077; "$p/target/debug/anneal-probe")
(umask 0022; "$p/target/debug/anneal-probe")
strace -qq -e trace=%file,ioctl -s 400 -o "$p/trace.log" "$p/target/debug/anneal-probe" trace
```
