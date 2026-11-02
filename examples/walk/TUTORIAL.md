---
type: Tutorial
title: Imagining semantic continuation from architecture draft 0
description: A tutorial interpretation of draft 0's proposed semantic continuation and runtime composition, illustrated by the bounded walking specimen rather than presented as a description of current production APIs.
resource: /examples/walk/TUTORIAL.md
status: maintained
generated: { by: "model:openai/gpt-6.1-terra#high", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61d98bcaffeiaFqKs1lWbNlhq"
    title: Requests a tutorial on semantic continuation and clarifies that it presents the author's hypothetical interpretation of draft 0
  - resource: /design/architecture/draft0.gpt6a.md
    title: Original design for typed work, continuation, component construction and resource ownership
  - resource: /examples/walk/README.md
    title: Implemented specimen, runnable gates and explicit boundaries
  - resource: /examples/walk/src/state.rs
    title: Saved state, frames, phases, work and validation
  - resource: /examples/walk/src/driver.rs
    title: Supplied components, requests, dispatch and acceptance
  - resource: /examples/walk/src/program.rs
    title: Desired-copy lowering and saved manifest configuration and state
  - resource: /examples/walk/examples/builder.rs
    title: Actual builder, restoration and manual request loop
  - resource: /doc/architecture/README.md
    title: Current architecture and delivered production continuation standing
---

# Imagining semantic continuation from architecture draft 0

How can a tree operation stop, be saved, and continue in another process without
serializing a file handle or a suspended Rust call stack? This tutorial presents
**my imagined interpretation of the hypothetical architecture in
[draft 0](/design/architecture/draft0.gpt6a.md)**, using the component-built
[walking specimen](/examples/walk/README.md) to make that interpretation concrete.
It is a teaching account of the draft, not a specification of current `diff-dirs`.

**Scope and standing.** The specimen is a real, bounded Unix byte-copy and
manifest example, not the production sync API. The original draft predates later
delivery: production coordinated reconciliation and continuation also exist;
see the [current architecture](/doc/architecture/README.md) and
[production reconciliation example](/examples/reconcile/README.md). The
specimen makes the underlying ideas easy to see, but its types should not be
mistaken for a universal production protocol. Statements about actual specimen
types or code concern that bounded example; the broader architecture and future
composition described here are imagined from the draft, not claims about the
production implementation.

## 1. Separate meaning from machinery

Imagine a program that copies selected source files into a target tree and, after
finishing each directory, writes a report about its accepted children. It must
be able to stop after a limited amount of work and resume later.

The key distinction is:

> **Semantic continuation** is owned data describing the meaning of the run,
> its remaining obligations, and the accepted results needed to continue.
> **Runtime machinery** is the executable machinery supplied to observe and
> attempt those obligations.

```text
  Program meaning and bindings: what should happen, and where?
                         |
                         v
  Semantic continuation: where are we, and what remains?
                         |
                         v
  Driver: request -> execute or inspect -> acknowledge -> advance
                         |
                         v
  Runtime: inspector, executor, resources, optional codec and host
```

This is not a guarantee that any runtime can execute any saved state. The
reconstructed components must understand and honor the saved semantics.

In the specimen, [`Running<I, E>`](/examples/walk/src/driver.rs) contains a
`SavedWalk` alongside supplied inspector, executor, program and manifest objects.
`into_saved()` returns the validated data. A new builder accepts that data and
new executable objects. Construction and data validation do not perform tree
I/O; the caller explicitly binds the filesystem before dispatching work.

## 2. Follow one small tree

Start with a source containing two files in a directory:

```text
source/                 target/                reports/
  d/                      (empty)               (empty)
    a
    b
```

The program wants to create `target/d`, settle the two files, and then install
reports for `d` and the root in the separate reports directory. A simplified
progression is:

1. Inspect the root and select `d`.
2. Ensure `target/d` exists, then inspect `d`.
3. Settle `d/a` and accept its result.
4. Pause with `d/b` and the directory finishes still outstanding.
5. Resume, settle `d/b`, and install the report for `d`.
6. Fold `d` into the root, then install the root report.

The [four-process walkthrough](/examples/walk/README.md#run-the-four-gates)
provides runnable commands and exact budgets. The example uses actual byte
copying and generated reports, not just simulated calls.

## 3. What does the continuation carry?

The actual [`SavedWalk`](/examples/walk/src/state.rs) contains version and
platform, bindings, a program descriptor, manifest configuration and mutable
manifest state, an active frame stack, an optional pending unit, the next ticket,
and an optional terminal outcome. These are ordinary owned values.

### Interpretation and coordinates

The bindings hold the source, target and reports roots as native Unix path
bytes. The program descriptor and manifest configuration say how to interpret
the run. For example, the report label affects output; restoring with a
different label is refused. A new run with another label is fine.

The draft generalizes this frozen meaning to include policies, mappings,
satisfaction rules and any other inputs that change the result. Merely changing
an execution buffer is different from silently changing deletion authority or a
generator's output.

### Frames, phases and remaining children

Each active frame contains a node, a phase, remaining children, a local
assessment, an aggregate and an incomplete flag. The specimen's phases are
`Before`, `Assess`, `Children`, `Finish` and `Leaf`.

For a directory the conceptual sequence is:

```text
before obligations -> assess -> ordered children -> finish -> close
```

For example, a missing target directory may need a `Before` effect before its
assessment. A file is a leaf and does not need a fabricated directory assessment.
The active child stays at the front of its parent's remaining list until it
closes; only then is its result folded into the parent and the edge retired.
The driver therefore owns the recursive progression. An executor must not also
secretly recurse over those same expanded edges.

### Pending work

`Pending` contains a ticket, a unit and an optional block reason. A unit is an
inspection or an effect. In this specimen, effects are typed as:

```rust,ignore
enum Work {
    EnsureDirectory(Node),
    SettleSourceFile(Node),
    InstallReport(Recipe),
}
```

The report recipe carries the relative directory, label, ordinal, leaf count and
incomplete flag needed to render it. If a request was issued but not accepted,
the saved unit remains unresolved. The ticket identifies it within this advancing
state; it is not a global deduplication key.

### Accepted results and component state

Each frame's aggregate holds accepted leaf and directory counts, physical
difference counts and retained-entry counts. The manifest state separately holds
the next ordinal. These values are kept because later work or results need them.
They are not a history of every effect.

This is **sufficient aggregation**, and sufficiency depends on the program. A
count is enough to print a count; it is not enough to later print every child's
name and hash. A program needing those details must retain them, or retain an
appropriately durable reference to them, as part of its own future state.

The incomplete flag says that a skipped obligation prevents a complete claim.
The broader draft proposes richer scoped coverage, including preserved versus
traversed versus abandoned regions. Preservation does not prove equality.

### A snapshot of the example

After accepting `d/a`, a conceptual view might look like this:

```text
root frame: Children, remaining [d]    # d is still active
d frame:    Children, remaining [b], accepted leaves 1
manifest:   next ordinal 1
pending:    none, or the issued request for b
```

This is an illustration, not a literal encoded dump: the pending field depends
on whether the host has already asked for the next request. After `b` closes,
the finish recipe can use the accepted count of two. After `d`'s finish closes,
its result folds into the root.

## 4. Requests and acknowledgments join the layers

The actual specimen exposes owned requests:

```rust,ignore
enum Request {
    Inspect { ticket: u64, node: Node },
    Effect { ticket: u64, work: Work },
    Done(Outcome),
}
```

The interaction is:

```text
driver.next_request()       -> Inspect or Effect
host/driver.dispatch(...)   -> acknowledgment
driver.acknowledge(...)     -> accepted transition, or blocked state
```

`next_request()` performs no I/O. Polling an unresolved request returns the
same ticket. The supplied `Inspector` acquires an immediate `DirectoryPlan`;
the program lowers that plan into local results and selected children. The
complete transient plan is consumed rather than saved. The supplied `Executor`
attempts the selected effect and reports its outcome and observed writes.

Acknowledgment checks the pending identity and expected kind before accepting a
transition. Wrong, duplicate or blocked acknowledgments do not advance it. The
host can provide an external acknowledgment instead of using the convenience
dispatcher, but that is **trusted caller evidence**, not proof that the reported
filesystem effect happened.

The specimen validates and clones candidate state before committing changes;
the draft recommends preparing only affected updates in a production driver to
avoid cloning a wide frontier after every leaf.

## 5. Reconstruct a run

The runnable [builder example](/examples/walk/examples/builder.rs) shows the
actual API. In abbreviated form:

```rust,ignore
let mut run = cursor()
    .parts(StartParts::Fresh(Bindings::new(source, target, reports)?))
    .inspector(FullInspector)
    .executor(ByteExecutor)
    .program(DesiredCopy::v1())
    .manifest(Manifest::builder().label("A".to_owned()).build())
    .build()?;
run.bind_filesystem()?;
run.drive(Limits { assessments: 2, effects: 2 })?;
let saved = run.into_saved()?;

// Reconstruct executable components around the owned state.
let manifest = Manifest::from_config(saved.manifest_config().clone())?;
let mut resumed = cursor()
    .parts(StartParts::Restored(saved))
    .inspector(FullInspector)
    .executor(ByteExecutor)
    .program(DesiredCopy::v1())
    .manifest(manifest)
    .build()?;
resumed.bind_filesystem()?;
```

The example then drives the request/ack loop explicitly. This particular code
passes `saved` in memory; the CLI's optional Snapshot codec also demonstrates
transport through fresh processes. The codec translates owned saved data, not
open descriptors, executable closures or a thread pool. Cursor publication,
filesystem effects and output are separate operations.

## 6. Why the runtime is replaceable

### Alternate inspectors and executors

An inspector supplies observations; an executor attempts typed effects. The
caller supplies both rather than selecting hidden global defaults. Tests use
wrappers such as counting inspectors and failing executors, then reconstruct
fresh wrappers around the saved state.

Replaceability is **contractual**, not just structural. A replacement executor
must implement the specimen's three work meanings, including satisfaction and
failure behavior. A replacement inspector must honor full-inspection semantics.
In this specimen, neither may hide behaviorally necessary cross-pause state;
invocation-local diagnostics and fault injection are fine. The broader draft
envisions explicitly owned saved component state when a component needs it.

### Resource tuning

Runtime buffers and caches accelerate observation; they do not define the
desired result. The draft proposes a caller-owned shareable resource handle,
runtime-configurable native dirent read sizes and a lazily populated idle buffer
pool. A resumed run could use different settings without changing its saved
program meaning, **provided** the new observer still supplies the facts and
semantics the program requires. Tuning can still change costs and resource
failures.

Those particular controls are a design in the original draft, not an API of the
walking specimen. Consult the [current architecture](/doc/architecture/README.md)
and [observation documentation](/tree/observe/README.md) for current production
resource ownership and implementation standing.

### Budgets and pause granularity

The specimen separately budgets attempted immediate assessments and attempted
effects. Zero is allowed. It stops at the next exhausted required class; it does
not jump over a dependency. Pure phase transitions may drain without consuming an
effect budget. A single effect can still be a large file copy, so an attempt
count is not a latency, byte or memory bound.

Voluntary pause requires represented future work and closed or joined runtime
scopes. A saved continuation does not capture a running thread, open staging
guard or live buffer lease.

## 7. Goals, claims, coverage and aggregation

The broader draft uses these concepts to make programs composable:

| Concept | Question | Example |
| --- | --- | --- |
| Goal | What should be settled? | Make `d/a` have the desired bytes. |
| Claim | What region may this work affect, and can it conflict? | One producer owns a report destination. |
| Phase | What dependency comes next? | All children closed; finish remains. |
| Coverage | What was traversed, preserved or left incomplete? | A skipped child makes ancestors incomplete. |
| Aggregate | What accepted information will later work need? | The report needs two settled leaves. |
| Pending unit | What particular request awaits resolution? | Install a frozen report recipe. |

These are not all general-purpose features of the specimen. It has concrete
work variants, phases, aggregates and an incomplete flag; its separate reports
root and injective naming provide a bounded ownership scheme. A general typed
claims engine and richer coverage are design proposals in draft 0. The program
defines semantics and selects work; the driver represents and advances the
resulting obligations rather than requiring a caller to hand-code every transition.

## 8. Failure is not rollback

An effect can become visible and then fail before its acknowledgment or cursor
publication. The failed goal remains unresolved; retry checks current
satisfaction and may succeed without another write. Skip abandons the relevant
scope, marks active ancestors incomplete and leaves visible effects alone.

An old or forked saved state can repeat work. There is no general effects ledger,
rollback, cross-process deduplication or exactly-once guarantee. Some native
operations are not safe to repeat blindly and need native-specific examination
or explicit disposition.

Nor is the saved continuation a filesystem snapshot. The walking specimen
assumes a stable, nonhostile source and topology, and rechecks relevant routes
and satisfaction during attempts. A different production use case needs its
own source-validity and concurrent-mutation contract.

## Continue reading

- [Walking guide](/examples/walk/README.md): runnable gates, domain, error and
  codec boundaries.
- [Builder example](/examples/walk/examples/builder.rs): executable component
  construction, restoration and manual stepping.
- [Architecture draft 0](/design/architecture/draft0.gpt6a.md): the broader
  proposals for typed work, target claims, continuation and resources.
- [Current architecture](/doc/architecture/README.md): delivered production
  capabilities and later work, distinguished from the historical draft.
- [Reconciliation example](/examples/reconcile/README.md): the delivered
  production sync consumer and its fresh-process continuation boundaries.
