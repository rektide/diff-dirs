---
type: ArchitectureDecisionRecord
title: "OPEN — What must survive a pause, and what binds the next writer?"
description: "A proposed continuation contract after PartsV7, with counterexamples for private publication, relative roots, policy drift, assessment, failure evidence and JSON transport."
resource: /design/performance-safety/adr-continuation0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra#high", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d60633728ffeh6koeNkOwhxdVF"
    title: "Independent source review, disposable public-API and real-process counterexamples, alternatives and recommendation."
  - resource: /design/performance-safety/README.md
    title: "Fast-path budgets and scope of the correctness review."
  - resource: /design/performance-safety/wave1-correctness0.gpt63a.md
    title: "C: assessment, obligations, repeated snapshots and quiescent cuts."
  - resource: /design/performance-safety/wave4-correctness-review0.gem4nh.md
    title: "Row 4 claims and scope of the prior exercises."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    revision: 19e26b6a847ffac56c143878459a82efd98a9fa2
    title: "Proposed forward-only baseline and drift claims."
  - resource: /doc/continuation/README.md
    title: "Current account of quiescence, identity and persisted fields."
  - resource: /transfer/sync/README.md
    title: "Publication, failure and continuation promises."
  - resource: /transfer/sync/src/stream/checkpoint.rs
    revision: 9344c7a3
    title: "V7 encoding, validation, binding and reconstruction."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: 9344c7a3
    title: "Root binding, committed descents, observation and reporting."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: 9344c7a3
    title: "Private placement, naming and publication."
  - resource: /tree/inspect/src/observation.rs
    revision: 9344c7a3
    title: "Observation hooks, structural equality and recipe aggregation."
  - resource: /transfer/sync/tests/streaming_sync.rs
    revision: 9344c7a3
    title: "Cut, failure and drift controls."
  - resource: /examples/reconcile/tests/process.rs
    revision: 9344c7a3
    title: "Fresh-process controls and caller pruning."
verification:
  method: "Linux serial debug public-API probes and separate invocations of the locked reconcile binary on disposable trees."
  scope: "Specific cases below; no workspace suite, cross-platform verification or performance measurement."
---

# OPEN — What must survive a pause, and what binds the next writer?

**Proposed, unresolved.** Keep quiescent cuts. Require a bound job for durable
resume and preserve enough state to make the same decisions without replaying
accepted work. I would **hold acceptance of the broad V7 guarantee**: even
with unchanged trees and identical built-in policies, pausing can turn a
successful private publication into a failed one. Separately, starting the
example in one directory and resuming in another can delete the wrong file.

Review: `8a5ca92c..19e26b6a847ffac56c143878459a82efd98a9fa2`; product code
`9344c7a3`. The [Wave 1 question](wave1-correctness0.gpt63a.md) (C, lines 93–121)
separates preserving evidence from detecting changed inputs. The
[Wave 4 cases](wave4-correctness-review0.gem4nh.md) (row 4, lines 158–175)
support narrower claims than the [joint decision](wave4-decision0.gem4nh.md)
(line 61). Some gaps predate V7: the old checkpoint already dropped stage exclusions and typed
errors, and saved the supplied root spellings. These are findings about the
proposed baseline, not a claim that the build introduced every problem.

## What a pause changed

### 1. A future stage name is already constrained

Use a fresh process per arm, a real empty receiver directory and one donor
directory named `.diff-dirs-stage-<this process's pid>-0` (mode `0700`) with
file `x`. This is a valid data name. Use `ObserveAll::including_one_sided`,
default mirror and `ScopeOptions.publication = RequirePrivate`. Visit the
root once. Take `pause()` in both arms; either keep driving the original or
drop it and `resume` its in-memory parts with the same settings. Inspect the
final path after the child visit, before finish. No external writes or race.

| Receiver parent | Original stream | Resumed stream |
|---|---|---|
| `0700` sibling stage | Final name absent until publication; completed | Final name **and `x`** visible early |
| `0755` wrapper | Final name absent until publication; completed | Wrapper visible **at the final name** early |

Both originals published once with two visible completions. Both resumptions
failed `publish_private_noreplace` with `EEXIST`, zero published/visible,
and no final `x` after cleanup. No pre-existing target file was overwritten.
The chosen name forces a rare collision deterministically.

The [parent collects reserved names](../../transfer/sync/src/stream/mod.rs#L969-L990)
and [shares them across creates](../../transfer/sync/src/stream/mod.rs#L1054-L1070).
[`SavedOpenIntent` drops them and restores `None`](../../transfer/sync/src/stream/checkpoint.rs#L592-L642).
The [allocator](../../transfer/sync/src/stream/scope.rs#L3017-L3041)
then considers an absent final name available for staging. Exclusive creation
alone can't prevent this. The [late-collider test](../../transfer/sync/tests/streaming_sync.rs#L3243-L3296)
introduces another entry *after* staging; here we collide with ourselves.

**Proposed invariant:** never allocate the final basename itself, even with
an empty exclusion set. Also retain the observed reserved names once per
parent/lane with pending private creates, shared on restore. Reconstructing
only pending directory names misses observed non-pending siblings. No relist.

### 2. Same cursor, different receiver

Give `first/` and `second/` each `s/docs/`, `t/docs/` and a distinct
`t/docs/local`. From `first/`, run the example with `start --source s
--target A=t --copy-policy copy --steps 1 --cursor ABS` (`ABS` outside both
trees). From `second/`, `resume --cursor ABS --steps 0`. The stored roots
were `s` and `t`. The command removed **second**'s `local`, left **first**'s,
and exited 0: `Completed`, satisfied, one removal. Absolute start arguments
reversed the result as intended. No cursor edits, symlinks or tree movement.

[Binding checks resolved paths but normally keeps the arguments](../../transfer/sync/src/stream/mod.rs#L340-L406).
[Resume re-admits routes](../../tree/compare/src/walker.rs#L1299-L1345)
with [today's working directory](../../tree/inspect/src/epoch.rs#L31-L43).
An input fingerprint doesn't bind a filesystem location. Fix at **bind**,
not at pause. Preserve native absolute spellings and existing no-follow
checks; don't canonicalize through a forbidden symlink. Reject already
relative saved roots without a trustworthy original base. A late
`from_stream` wrapper needs proven absolute bindings or must refuse export.

### 3. Failure survives; its meaning degrades

I extended the [nested cleanup-failure fixture](../../transfer/sync/tests/streaming_sync.rs#L11687-L11699)
through quiescence and two JSON round trips. Inject wrapper cleanup failure
on `sub` under `0755` after installing `sub/x`. All three reports were failed,
unsatisfied, one publication, two visible completions, `x` readable. But
`primary_effect_error = Some(PublishedCleanupFailed)` became `None`, cleanup
events fell from one to zero and `remove_private_wrapper` became
`resumed_failure`; each resume prepended another stage to the message.

This contradicts the [sync contract](../../transfer/sync/README.md) (lines
222–232) and [guide](../../doc/continuation/README.md) (lines 83–93).
[Lane errors become strings](../../transfer/sync/src/stream/checkpoint.rs#L210-L257);
[restoration explicitly clears both fields](../../transfer/sync/src/stream/checkpoint.rs#L1010-L1019).
Repeated live snapshots are a different test. Preserve machine-readable
[kind, side, disposition and secondary causes](../../transfer/sync/src/stream/policy.rs#L836-L885)
with stable owned stage codes, path, message and available OS code, including
failed peers while other lanes advance. Never infer retirement from counts.

## Which question does the report answer?

**Exhaustion, selected work and assessment are independent.** The
[walker can finish](../../tree/compare/src/walker.rs#L1127-L1130) after
failure. [Satisfaction](../../transfer/sync/src/stream/mod.rs#L1417-L1449)
accepts `Completed` or policy `PrunedAtRoot` with zero caller-abandoned
children. [The process test](../../examples/reconcile/tests/process.rs#L342-L375)
correctly allows `Done`, exit 0, one completed but unsatisfied lane. A
consumer must inspect all required lanes. The optional paired summary is
**pre-write**; [clean](../../tree/compare/src/model.rs#L59-L86) requires
exhaustion, coverage and no known differences. It doesn't require one
uniform recipe or prove post-write equality.

**A false clean already exists before pause.** Physical paired `docs/`,
only receiver has `docs/local`. A reader delegating to `ObserveAll` but
setting `ShapeDecision.default_descent = None` reported `Complete` coverage,
`is_clean() = true`, `stopped_paired = 0`, one directory examined, both
uninterrupted and resumed after root. Restoring default descent examined
two and found one difference. A writer calling `builder.keep(i)` on the
directory also reported clean even with default descent available.
Intentional preservation can satisfy this job; it cannot certify the subtree.

[Directory equality is structural](../../tree/inspect/src/observation.rs#L3889-L3893).
The [summary fold](../../transfer/sync/src/stream/mod.rs#L1526-L1587)
never increments `stopped_paired`. Count admitted paired directories lacking
an actual paired continuation, using [reader choices](../../transfer/sync/src/stream/mod.rs#L779-L815)
or [sealed writer choices](../../transfer/sync/src/stream/mod.rs#L1022-L1053),
not the writer's observation defaults. Fold a scalar gap into coverage and
the requested summary; don't count policy stops as caller abandonment.
This restores the [earlier distinction](../architecture/execution0.sol61x.md) (lines 139–151).
Persisting a wrong zero more faithfully won't fix it.

## Policy identity is about future choices

- **What V7 checks.** [Resume](../../transfer/sync/src/stream/checkpoint.rs#L915-L955)
  compares the supplied input's [native, length-framed fingerprint](../../transfer/sync/src/stream/checkpoint.rs#L1333-L1407)
  and three optional strings before route admission. It does **not** serialize
  the manifest. [ObserveAll](../../tree/inspect/src/observation.rs#L453-L463)
  includes a [versioned recipe identity](../../tree/inspect/src/recipe.rs#L102-L152);
  [Mirror](../../transfer/sync/src/stream/policy.rs#L2932-L2943) covers its
  current knobs. Both depend partly on debug formatting. The
  [existing cut and mismatch tests](../../transfer/sync/tests/streaming_sync.rs#L11873-L12193)
  are useful controls for these policies and explicit caller IDs.
- **What it cannot see.** Both [observation](../../tree/inspect/src/observation.rs#L320-L331)
  and [effect](../../transfer/sync/src/stream/policy.rs#L2500-L2505)
  hooks default to `None`. I wrapped mirror selection with a boolean, queued
  paired `docs` under `remove_target_only=false`, then resumed with no ID
  or summary. `false` kept `docs/local`; `true` deleted it. Both reported
  satisfaction. This deliberately changed caller behavior, outside a frozen-policy
  assumption; `None == None` detected nothing. I also resumed a reader from
  `RevalidateOnChildMutation` to default `ScopeStable`: accepted, new setting
  observable. That's a [validation choice](../../tree/inspect/src/epoch.rs#L15-L29),
  not a worker-count change.
- **Why not compare the saved recipe?** A custom `fixed_recipe()` changing
  from stat-key to size-only with no descriptor was accepted. Before any
  compatible leaf V7 already held `Single(stat-key)` because
  [bind seeds the accumulator](../../transfer/sync/src/stream/mod.rs#L596-L605).
  The single size-only leaf yielded `Mixed`, `comparator=None`, clean.
  A legitimate unchanged dynamic rule (stat-key root file, size-only child
  file) also yielded `Mixed`, clean, matching uninterrupted. Keep **declared
  rule** separate from [observed leaf evidence](../../tree/inspect/src/observation.rs#L3950-L3954).
  Track none/single/mixed for actual evaluations; label any fixed fallback
  as declared. A consumer requiring a particular predicate must check it.
- **Transport is another boundary.** In `PhysicalSubtree` with `docs`
  focused on byte `ff`, switching the endpoint to `fe` was rejected. Matching
  `ff` after a JSON cut before child entry copied the file, preserved `local`
  and reported scoped and satisfied. But a physical paired directory named
  `d-` + `ff` left pending in the example made JSON publication fail with
  `path contains invalid UTF-8 characters`. Starting at step zero then
  resuming one step copied a root file and left the **old cursor byte-for-byte
  intact**. [Native rules](../../examples/reconcile/src/lib.rs#L22-L45) don't
  encode [frame paths](../../transfer/sync/src/stream/checkpoint.rs#L681-L709).
  [The example](../../examples/reconcile/src/main.rs#L187-L207) supersedes
  a stale cursor on a busy pause, but exits early on a serialization error.
  The [writer and reader](../../examples/reconcile/src/transport.rs#L79-L111)
  also enforce the 32 MiB limit only on read (source inspection). Use tagged
  native units throughout, cap before publish and invalidate a consumed
  cursor on publication failure. No tree/cursor atomicity is implied.

## Proposed decision and alternatives

Keep the [stable-tree boundary](../../transfer/sync/README.md#safety-boundary-and-verification)
and trusted, single-lineage checkpoints. Matching declarations are a caller
promise, not proof of arbitrary callback behavior or unchanged file contents.
`validate()` [checks some local invariants](../../transfer/sync/src/stream/checkpoint.rs#L724-L786);
it cannot prove an omitted child was never owed.

| Option | What it buys | Cost and compatibility |
|---|---|---|
| A · Retain V7 and narrow its promise | Trusted same-build callers supply absolute roots, stable IDs and external failure receipts. Fix allocator and stopped-descent logic independently. | Lowest disruption. Refuse ambiguous cuts or drain past them; missing historical evidence cannot be recovered. Repeated pauses rehash the full manifest. |
| **B · Bound quiescent job, forward-only successor** | Freeze a checked job at wrapper bind; persist the semantic state below. Reject mismatches before route I/O. | Breaks old cursors and requires explicit custom identities. One manifest pass per bind/resume, no per-leaf journal. My recommendation. |
| C · Persist an executable declarative job | Store the manifest and a closed, versioned rule language; restore by interpreter rather than accepting callbacks. | Self-contained and inspectable, but duplicates wide input on export, requires interpreter/version maintenance and excludes arbitrary policies or needs an extension registry. |

**B's minimum durable contract:**

1. **Freeze intent before the first step.** Ordered lane IDs, absolute native
   roots, operation and root admission, overlap/symlink choices, route checks,
   fail/copy/publication/metadata/postcheck settings, required capabilities,
   input fingerprint and observation/effect semantics. Use typed versioned
   descriptors for built-ins. For custom code require explicit versioned
   behavior, parameters, context schema and recipe-selection rule, or one
   caller-owned job key covering the missing pieces. Compare independently
   supplied bindings; never accept a missing identity as evidence. A wrapper
   can require these at construction while leaving both policy traits usable
   unmodified by non-resumable callers. Recheck the frozen descriptors on
   export; V7 [first samples them at pause](../../transfer/sync/src/stream/checkpoint.rs#L1318-L1328).
   The [example's ordered rules](../../examples/reconcile/src/lib.rs#L75-L90)
   need a version bump if their [hard-coded comparison](../../examples/reconcile/src/lib.rs#L151-L168)
   changes. Scheduling, pools and telemetry may be rebuilt.
2. **Carry remaining work.** Preserve ordered DFS frames, membership, sides,
   inherited context, visited/return state, unentered actions including
   mode/xattrs and name exclusions. Validate parentage, lane consistency and
   required intents before admission. Reacquire routes. Keep pinned scopes
   and unwinding out; [hard pause refuses, explicit drain may perform writes](../../transfer/sync/src/stream/checkpoint.rs#L877-L895).
3. **Carry the answer exactly once.** Closed totals plus open contributions
   without re-crediting them, focus, exclusions, stopped descent and caller
   abandonment separately, observation flags/recipe evidence, requested
   summary and retained paths, actual progress, sharing, publication, lane
   disposition and failure records. Derive predicates on read. Keep physical
   metrics per invocation; explicitly choose whether cleanup traces are
   cumulative. Keep V7's useful split: [fold open credit at export](../../transfer/sync/src/stream/checkpoint.rs#L1175-L1190),
   [restore fresh accumulators](../../transfer/sync/src/stream/checkpoint.rs#L1110-L1156)
   and keep frame-local focus and prune reasons until return. No live handles,
   speculative results or per-leaf fact replay.

Put binding/cache/codec work in `QuiescentSync`. Normal `SyncStream` needs
no new manifest hashing, path retention, filesystem calls or per-entry
allocations. Use existing group passes for descent counts and the private
allocator for name exclusion. Checkpoint size follows frontier + contexts +
pending payloads + requested history, not just depth. Measure ordinary
clean/pruned counters and allocations separately from wide-manifest pause
bytes and resume cost under the [shared budgets](README.md#performance-rules).

**Strongest case against B:** if only a trusted application resumes and can
own the immutable job and error ledger, A avoids a second format break
and a mandatory identity ceremony that may produce meaningless constant IDs.
I'd choose A given demonstrable external ownership and explicit rejection
of cuts lacking evidence. Neither option should silently upgrade V7.

**Operator decisions still open:** Is durable resume a checked library
contract or an application convention? Is rejecting V7 acceptable, or are
there live jobs needing a pinned old reader to finish? Must cleanup traces
and path history round-trip, or only decision-critical failure data and
explicitly requested reports? My lean: B, forward-only, preserve the latter.

**Discriminators before acceptance:** run every legal cut and two successive
cuts with a failed peer and active sibling. Compare selected names and bytes,
pre-finish visibility, accumulated evidence and outcomes to uninterrupted.
Include both forced stage collisions, changed cwd, unchanged mixed versus
changed custom rules with summaries off, stopped descent versus caller prune,
native pending/error paths, and an oversized cursor. Reject incompatible
jobs before route admission; never report stronger coverage after a cut.

Evidence here: isolated Linux debug builds, Rust `1.102.0-nightly`
(`0d885462f`), serial default features, scratch public-API crate and locked
`examples/reconcile` binary. Reproduction helpers are local and ignored under
`.test-agent/adr-continuation/`. The cases above are targeted witnesses;
the proposed matrix, parallel/Windows behavior and cost estimates remain
unverified.
