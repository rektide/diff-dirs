---
type: ExperimentGuide
title: Observe route retention in real JW commands
description: Isolated JW builds, matched 8-leaf fixtures, live route counters and a serial replay of finish and active-only retention.
resource: /perf/experiments/routes/README.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#xhigh", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc7f7a21ffer7aaM4VcjmhaFL"
    title: Implemented the opt-in recorder, disposable JW driver, and checked serial replay
  - resource: /tree/inspect/src/epoch.rs
    title: Actual route checks, acquisition reuse and namespace/attribute invalidation
  - resource: /design/observation/returns0.sol61h.md
    title: Observation and execution lifetimes and actual JW call contracts
---

# Observe route retention in real JW commands

The [findings](/design/observation/route-lifetime0.sol62xh.md) distinguish a route
read from a lookup, immediate comparison from recursive effect completion,
and retaining only active paths from retiring completed ones. Use this
experiment for actual `jw add --copy-ignored` and clean `jw reseed`; the
[comparison profiling tools](/perf/comparison/README.md) exercise different
entry points.

## Rerun

From the diff-dirs root, use a Linux filesystem with working reflinks,
Python 3.10+, and a real JJ binary supported by the pinned JW revision
`644c20e33ddb36ef69b0912822c37d376bc009af` (verified with JJ 0.47.1).
The build reads that revision via Git, uses the current diff-dirs tree and
locked JW dependencies, and writes both release builds into a new private
directory. It neither installs a binary nor edits the JW checkout.

```sh
mkdir -p .test-agent/route-lifetime
base=.test-agent/route-lifetime
perf/experiments/routes/build-jw.sh ~/src/jj-waltz "$base/build-new"
perf/experiments/routes/run-jw.py "$base/build-new" "$base/timing-new" \
  --jj /usr/local/bin/jj
perf/experiments/routes/run-jw.py "$base/build-new" "$base/traces-new" \
  --jj /usr/local/bin/jj --modes trace counts --repeats 2
perf/experiments/routes/replay-jw.py "$base/traces-new/1500-00-trace-add.trace" > "$base/add-replay.json"
perf/experiments/routes/replay-jw.py "$base/traces-new/1500-00-trace-reseed.trace" > "$base/reseed-replay.json"
```

Output directories must be new. Each trial creates its own JJ repo, donor,
receiver, HOME, configuration, state and temporary directories. It tracks
only `.gitignore`, seeds 750 and 1,500 package directories with eight small
nonempty regular files each, and runs a fresh private CoW add and subsequent
clean reseed. Fixture setup, content, mtime and mode verification, and trial
cleanup are outside the command timers. Reseed also verifies complete tracked
coverage and zero ordinary effects. The driver keeps stdout/stderr, raw
timings and enabled recordings. It rotates mode order and alternates scale
order. The serial trace is paired with a counts-only peer separately from
the ordinary timing matrix. Avoid running the matrices concurrently.
Absolute ancestor depth contributes to component attempts and peaks; changing
the fixture's location can shift those counts.

## Watch an actual command

The scratch JW adapter explicitly starts and finishes the `route-experiment`
capture around the normal command; existing gate, listing and publication
calls are used. A consumer can likewise enable
`diff-dirs-transfer-sync/route-experiment` and call
`diff_dirs_tree_inspect::route_experiment::Capture::start()` and `finish()`
before and after its joined run. Build feature off to omit the recorder and
policy switch entirely.

| Driver mode | Binary | Environment | Meaning |
| --- | --- | --- | --- |
| `plain` | `jw-plain` | no route settings | Ordered-index baseline, feature absent |
| `off` | `jw-routes` | no route settings | Same-build whole-index timing control |
| `counts` | `jw-routes` | `DIFF_DIRS_ROUTE_COUNTS=NEW_FILE` | Actual whole-index counters |
| `none` | `jw-routes` | `DIFF_DIRS_ROUTE_POLICY=none` | Actual uncached route admission |
| `none-counts` | `jw-routes` | both policy and counter settings | Actual uncached counts |
| `trace` | `jw-routes` | `DIFF_DIRS_ROUTE_COUNTS=NEW_FILE DIFF_DIRS_ROUTE_TRACE=NEW_TRACE` | Actual whole-index counters and events |

The counts file is tab-separated, with totals per epoch role: route requests,
component attempts, actual no-follow metadata reads (including failed reads),
and the largest entry count in any one epoch of that role. It is bounded by
the labeled roles and has no path data. The deeper trace streams lookup
coordinates, attempted component counts, caller locations, acquired inserts,
invalidations, epoch drops and selected scope returns to a file. It contains
absolute paths encoded as hex and grows with the number of events; it records
ordering rather than timestamps. Neither
mode counts all filesystem metadata operations. The event trailer records
whether the events came from one or more threads. The replay requires a
complete successful serial trace from this one-receiver fixture and the same
source lines that built the binary. It checks its whole-index counts and
per-epoch peaks against the live counter file before reporting.

The baseline and uncached command timings are actual implementations. Replay
leaves every request, source observation, invalidation, call and epoch boundary
in place. Its `finish` model retires an opaque effect scope's source and output
subtrees after its children have joined and cleanup/finalization have returned.
The `active` model also skips retaining unentered routes in the modeled effect
and coordinated comparison scopes, retaining the current paths, active
ancestors and active staging paths. Other epochs are unchanged in both
models. The replay predicts the number of route reads and indexed entries;
there is no timed implementation of either replay policy.
