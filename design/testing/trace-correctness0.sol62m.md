---
type: ResearchNote
title: What PipeWire trace tests can teach diff-dirs
description: Separate diagnostic text, typed evidence, span lifecycle, and timing; start with one scoped inspector control-flow test.
resource: /design/testing/trace-correctness0.sol62m.md
status: draft
generated: { by: "model:openai/gpt-6.2-sol#medium", at: "2026-11-28" }
sources:
  - { resource: "opencode://ses_dde3d1b82ffez5TLNoxubIRbB5", title: "Read PipeWire test clients, capture and checker code, and compared them with diff-dirs replay" }
  - { resource: "file:///home/rektide/src/pipewire-native-rs-node/verification/trace.md", title: "PipeWire's maintained trace verification guide at local revision fd9bb071a441725e05026c4b40bdde39f2fc7187" }
  - { resource: /design/performance/profiling-tracy0.sol62xh.md, title: "Verified Tracy replay and independent timing controls" }
---

# What PipeWire trace tests can teach diff-dirs

**Recommendation:** keep Tracy as a timeline, keep the outcome oracle authoritative,
and use one scoped test subscriber to check one branch the output alone cannot
explain. Do not start by importing another trace backend or a generic checker.

This is a source review, not a test rerun. PipeWire references are to the local
`~/src/pipewire-native-rs-node` JJ parent `fd9bb071a441725e05026c4b40bdde39f2fc7187`.
Use `jj file show -r <revision> <path>` in that checkout for the pinned bytes.
Its history separates the capture helper (`6ce15fe2afc0`), real fixture clients
and subscriber gate (`15bed46e8332`), work checker (`14db93b19c62`), and failure
evidence (`42e0be70b55b`).

## What is actually used

- **`tracing-test` 0.2.6, for text.** The [PipeWire manifest][pw-manifest]
  pins the dev-dependency with `no-env-filter` so `pwn::` targets are admitted;
  `trace-message-tests` gates the separate integration binary, not the dev
  dependency itself. In [`failed_second_node_has_one_same_line_diagnostic`][pw-messages],
  the typed `InputNode` failure is asserted independently. `logs_assert` fails
  on zero or multiple lines containing *all* of the target, `setup_result`,
  `failed`, and `input_node` strings. It does not check typed fields or lifecycle.
  The macro uses a process-global subscriber and growing text buffer; the
  closure holds its lock, so the fixture finishes before checking. The
  [nextest recipe][pw-ci] selects both this binary and the structured test.
- **Scoped `tracing-subscriber` JSON, for typed events.** The local
  [`trace::capture::Capture`][pw-capture], gated by `trace-capture` in the
  [verification manifest][pw-ver-manifest], is **not** the external
  `tracing-capture` crate. It uses its own Dispatch, an explicit filter,
  time-disabled nested JSON, and bounded whole-record retention. In
  [`failed_setup_keeps_typed_result_and_direct_identity_across_graph_owner`][pw-setup],
  the same [nine-step fixture][pw-fixture] returns the typed failure and its
  processor (the processor panics if invoked). After the scripted server joins
  and the graph watch sender drops, the test requires no retention loss, exactly
  one failed setup result, two dispatch events with the same direct numeric
  epoch/effect IDs, and three stage ends with the last marking input failure.
  That is a fixture-specific event boundary, not a graph-thread join. The
  neighboring `actual_setup_returned_error_and_early_panic_leave_typed_failure_capture_and_honest_completion`
  supervises intentionally failing children and inspects their retained typed
  error, capture and completion records; a joined server can still have a run
  error, and a killed blocked owner remains `Unknown`, not joined.
- **Capture tests qualify absences.** In [the helper tests][pw-capture-tests],
  `retention_bounds_report_whole_record_loss_and_allow_positive_observations`
  can still read one retained record but rejects a lossless claim. The
  foreign-thread-drop test demonstrates explicit context on future poll/drop;
  no inheritance is assumed. `current_span_and_explicit_parent_list_limitation_is_exposed_not_reinterpreted`
  demonstrates that the JSON `span` and `spans` context can differ for explicit
  parents. Event-time snapshots do not prove silent span enter/exit/close.
- **Custom subscriber callbacks, for lifecycle and progress.** In
  [the graph tracing unit tests][pw-hooks], `canceled_setup_drops_inner_in_original_dispatch_before_abandonment`
  observes cancellation order with a recording Subscriber.
  `gated_all_callback_subscriber_cannot_block_actual_native_publication`
  blocks the sampler in a subscriber callback, then requires a separate OS
  thread with the Dispatch installed to make native progress (exact frames,
  bytes and credits) and perform a passive read before release, without any
  callback on that thread. It also requires one health sample. Unlike silence
  in a log, this has a positive witness that the subscriber was active.
- **Saved trace checks, for partial evidence.** [Work-checker tests][pw-work]
  reverse the three owners' records and still accept observed handoffs;
  enqueue/response log order need not match dequeue/receive order. Duplicate or
  contradictory facts fail even on partial input. Missing prerequisites or an
  unsupported schema give `InsufficientEvidence`, not a demonstrated defect.
  The captured normal/cancel replay passes observed chains but not the stronger
  whole-population claim. Group by direct work identity and check dependencies,
  not the incidental order in which threads wrote records.

**Only evaluated, not wired in the inspected manifests/lockfile:** the
[tool audit][pw-audit] considers external `tracing-capture` 0.1.0 for typed
silent-span trees, updates and close stats (unbounded storage), `tracing-mock`
0.1.0-beta.3 for a narrow ordered callback/field contract (not multithreaded
total order), `tracing-appender` for formatted-byte transport, and
`tracing-chrome` for visualization. The [earlier design][pw-design] also lists
`test-log` as initialization convenience, not an assertion library. None is a
prerequisite to the techniques above.

## Apply it in diff-dirs

`profile-zones` already supplies opt-in static spans in the
[inspector](../../tree/inspect/src/shared.rs) and
[coordinator](../../tree/compare/src/coordinated/mod.rs). The
[comparison replay](../../perf/comparison/src/profile.rs) separates prepare,
operation and verification, validates each repeat against an independent oracle,
checks digest consistency and verifies the Ready fixture before and after.
[Replay tests](../../perf/comparison/tests/profile.rs) assert bounded outcomes,
failure receipts, and fail-closed timing/capture controls. The
[verified Tracy receipt](../performance/profiling-tracy0.sol62xh.md) records 24
successful captures with matching serial/width-four digests; its attached
oracle-mismatch negative wrote a trace but verified zero repeats. Worker overlap
is elapsed overlap, not simultaneous CPU execution. Keep timing references
feature-off; do not use capture durations or spans as a correctness oracle.

**First test: `preserved_root_skips_listing_zone_with_admitted_control`.** Add a
`profile-zones`-gated companion to
[`binding_checks_run_once_in_order_and_preserved_root_is_not_listed`](../../tree/inspect/tests/planning.rs)
(follow-up, not implemented here). Use two tiny owned roots and
`Execution::Sequential`. Keep the typed `PreserveTree`, empty diff and absent
children assertions. Wrap just `inspect_visitor` in a local Dispatch with a
test-only registry layer that records entry into the static `inspect.list`
span, filtered by metadata. Require zero entries for the preserved root; in a
fresh capture, admit the same root on an intact fixture and require that the
expected child and a listing entry both appear. The positive control prevents
disabled/misfiltered tracing from passing the negative assertion. The
[root gate](../../tree/inspect/src/roots.rs#L174) returns before child inspection;
this test checks entry to the instrumented listing path, **not** filesystem
syscall counts (the [source listing span](../../tree/inspect/src/source.rs#L390)
also covers cache hits). No Tracy collector, timers, global subscriber, new
production spans, or JSON-event machinery is needed. Run the eventual test
with `cargo nextest run --locked -p diff-dirs-tree-inspect --features profile-zones --test planning`.

**Parallel follow-up only if a question needs it.** A caller's `with_default`
does not propagate to Rayon workers; even width one can use `pool.install` in
the [replay operation](../../perf/comparison/src/inspect.rs#L330). Follow the
[replay's scoped pool setup](../../perf/comparison/src/profile.rs#L350): install
the same Dispatch around each worker's `thread.run()` and separately on the
caller. This propagates the subscriber, not the caller's entered parent stack.
Assert after the joined operation, and prefer per-owner order or explicit
handoff predicates over global timestamps, exact batch splits, or a required
overlap. The inspector already has
[`per_frame_metadata_jobs_use_the_callers_named_pool`](../../tree/inspect/src/roots.rs#L239)
with a rendezvous for actual concurrency; a worker-zone census alone is not a
replacement. Add explicit correlation IDs only if a later cross-owner contract
cannot be checked otherwise.

[pw-manifest]: file:///home/rektide/src/pipewire-native-rs-node/pipewire/Cargo.toml
[pw-ver-manifest]: file:///home/rektide/src/pipewire-native-rs-node/verification/Cargo.toml
[pw-ci]: file:///home/rektide/src/pipewire-native-rs-node/ci/nextest-recipes.sh
[pw-messages]: file:///home/rektide/src/pipewire-native-rs-node/pipewire/tests/trace_messages.rs
[pw-setup]: file:///home/rektide/src/pipewire-native-rs-node/pipewire/tests/trace_setup.rs
[pw-fixture]: file:///home/rektide/src/pipewire-native-rs-node/pipewire/tests/common/partial_effect.rs
[pw-capture]: file:///home/rektide/src/pipewire-native-rs-node/verification/src/trace/capture.rs
[pw-capture-tests]: file:///home/rektide/src/pipewire-native-rs-node/verification/tests/trace_capture.rs
[pw-hooks]: file:///home/rektide/src/pipewire-native-rs-node/pipewire/src/graph/trace/tests.rs
[pw-work]: file:///home/rektide/src/pipewire-native-rs-node/verification/tests/trace_work.rs
[pw-audit]: file:///home/rektide/src/pipewire-native-rs-node/.design/tooling-consolidation/tracing0.gpt61sx.md
[pw-design]: file:///home/rektide/src/pipewire-native-rs-node/.design/verification/tracing0.gpt6a.md
