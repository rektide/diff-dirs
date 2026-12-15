---
type: Verification
title: "Which workspace failures survive a serial run?"
description: "Isolate test contention, environment sensitivity and two persistent tooling failures at the morning snapshot."
resource: /design/overnight-review/workspace0.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c39a47ffer3gnPw5WN0EONo"
    title: "Serial workspace run, targeted mask control and history check of the lost recorder."
  - resource: /design/overnight-review/correctness0.glm53m.md
    title: "Parallel suite and hypotheses A2–A3."
  - resource: /design/overnight-review/architecture0.glm53m.md
    title: "Alternative failure counts and scope."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    title: "Trace of the two compensating permission changes."
  - resource: /perf/operation/src/main.rs
    revision: cf5dadf53a09bae40ff8f4e3884c0ae56f279965
    title: "Slice 5.2 migration of the diagnosed mirror entry point."
  - resource: /perf/runner/tests/retirement.rs
    title: "Definition of an active Python file."
  - resource: /transfer/sync/tests/streaming_sync.rs
    title: "Lazy ancestor mode and syscall-count assertions."
verification:
  scope: "Linux, rustc 1.102.0-nightly 0d885462f, cargo-nextest 0.9.122, product tree at ecaee572 plus review documents."
  method: "One serial all-feature workspace run, then only its three failures serially with the alternative umask."
---

# Three failures remained with one test at a time

**309 passed, 3 failed, 0 skipped.** With the default file creation mask
(`077`), the new permission-count test failed alongside two existing tooling
checks. Changing the mask to `022` cleared only the permission-count failure.
So neither the parallel failures nor a blanket “green” describes this checkout.

| Test | `077`, full run | `022`, three-test rerun | What the failure means |
|---|---|---|---|
| `annealing1_p2b_lazy_ancestor…` | 4 vs 2 | Pass | The [assertions](../../transfer/sync/tests/streaming_sync.rs#L6155-L6182) already checked the payload and restored `0550` parent. Two new `0755` directories need extra permission changes under `077`, as [traced independently](outcomes0.gpt63a.md#4-who-benefits-yet). Test the parent separately from total calls. |
| `diagnosed_instrument_emits_valid_schema_two_rows` | No events | No events | The performance tool loses its recorder, below. |
| `supported_tree_and_cli_are_native_and_historical_csv_still_reports` | `run-jw.py` | `run-jw.py` | The [recursive check](../../perf/runner/tests/retirement.rs#L3-L25) includes [the route experiment](../../perf/experiments/routes/README.md). Both Python files were already tracked at `f0c6a150`. Decide whether to retire the scripts or narrow the declared tool boundary. The test stops before its CLI checks. |

**Why zero events?** `git show cf5dadf5 -- perf/operation/src/main.rs`
shows the original cutover replacing diagnosed calls with ordinary mirror
calls. [The new function](../../perf/operation/src/main.rs#L60-L98) accepts
`_recorder` but never uses it. The harness still [allocates and snapshots
those recorders](../../perf/operation/src/main.rs#L269-L297), so the
[nonzero assertion](../../perf/operation/tests/phase_rows.rs#L60) catches
a real instrumentation gap. Restore the link or explicitly reject that
diagnostic mode. This concerns phase attribution in this binary; it does
not invalidate separate `stream-guard` allocator counts.

## Reproduction

Run at the repository root. The first run used nextest ID
`ad43b76f-9d51-4f2e-b459-3f79a7c6c1ae`. Nextest also warned about missing
build-script output files for two performance crates; it ran all 312 tests.

```sh
export TMPDIR="$HOME/.cache/opencode/tmp"
(
  umask 077
  cargo nextest run --offline --locked --workspace --all-features --no-fail-fast -j 1 \
    --status-level fail --final-status-level fail
)
(
  umask 022
  cargo nextest run --offline --locked --workspace --all-features --no-fail-fast -j 1 \
    -E 'test(annealing1_p2b_lazy_ancestor) | test(diagnosed_instrument_emits_valid_schema_two_rows) | test(supported_tree_and_cli_are_native)'
)
```

No host-lock failures occurred in the serial run. The [nonblocking lock](../../perf/runner/src/lib.rs#L49-L60)
and [parallel observations](correctness0.glm53m.md#checks-performed)
make contention plausible; this doesn't identify which processes competed.
The two standalone example workspaces have [separate results](outcomes0.gpt63a.md#4-who-benefits-yet).
