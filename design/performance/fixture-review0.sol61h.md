---
type: Review
title: Bounded independent review of the required-reflink fixture stage
description: Source-grounded review of fixture commit 771d23c7, with one reproduced replay-validation overflow and explicit boundaries on logical, physical and scalability evidence.
resource: /design/performance/fixture-review0.sol61h.md
status: reviewed-with-one-nonblocking-correction
generated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e4fe82b13ffe6oVHxFvl9vSl1X"
    title: Independent Sol high read-only fixture review and isolated canonical-replay timestamp-overflow probe
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Approved fixture contract and separation of the later comparison and FIEMAP stages
  - resource: /design/performance/fixture0.sol61xh.md
    title: Implementer-reported checks and real Btrfs evidence, trusted rather than rerun
  - resource: /perf/fixture/README.md
    title: Maintained delivered contracts, resource bounds and explicit physical-layout nonclaims
  - resource: /perf/fixture/src/plan.rs
    title: Canonical replay, source validation, shape placement and checked source-byte totals
  - resource: /perf/fixture/src/mutation.rs
    title: Mutation eligibility, stream separation, conflict checks and reproduced unchecked timestamp arithmetic
  - resource: /perf/fixture/src/materialize.rs
    title: Required reflinks, immutable-source checks, ready publication and read-only verification
  - resource: /perf/fixture/src/oracle.rs
    title: Independent namespace, literal-link, exact-byte and stat reference behavior
  - resource: /perf/fixture/tests/fixture.rs
    title: Reviewed scope and limits of the eight reported fixture tests
verification:
  method: Read all fixture source modules, package manifest and tests; compared current fixture code with the reviewed commit; ran one targeted isolated replay probe
  scope: Commit 771d23c7184d54a4be7c1efeeff31aa8f28d5aec perf/fixture/src, perf/fixture/tests and perf/fixture/Cargo.toml only; no production edits, fixture-suite rerun, physical-fixture mutation or performance measurement
---

# Result

**No blocking finding for the generated fixture stage.** It supplies substantial,
seeded source trees and independently selected heterogeneous destination mutations
with required reflinks, rather than a small flat stand-in. One nonblocking strict
replay-validation correction is reproduced below. Core comparison implementation,
workspace integration, Criterion, campaigns and FIEMAP evidence are not reviewed
or accepted by this document.

This is an independent check of the [fixture implementation receipt](/design/performance/fixture0.sol61xh.md)
and [maintained fixture contract](/perf/fixture/README.md), against the first
checkpoint of the [approved benchmark design](/design/performance/comparison-bench0.gpt6ah.md#core-integration-requests-and-sol-xhigh-handoff).

Reviewed exact commit: `771d23c7184d54a4be7c1efeeff31aa8f28d5aec`.
`jj diff --git --from 771d23c7 -- perf/fixture` was empty during this review.
The implementer's reported eight tests, Btrfs four-destination/93-applied-mutation
run, zero optional skips and tmpfs refusal are **reported evidence**, not tests
rerun by this reviewer. The shared `acceptance-1701` fixture was not mutated.

## P2 — malformed canonical replay can panic during timestamp validation

**Location:** `perf/fixture/src/mutation.rs:390`, reached from
`perf/fixture/src/plan.rs:374,404`; the permissive upper timestamp check is at
`perf/fixture/src/plan.rs:297`.

Source entry validation rejects negative mtimes but admits `i64::MAX`. The
`mtime-only` operation validator then computes
`entry.mtime_seconds + spec.metadata.mtime_delta_seconds` without checked
arithmetic. The spec bounds the generated epoch, not the replayed entry field.

Reproduction against the reviewed code:

1. Generate tiny/1701/N1 with exactly one `mtime-only` operation.
2. Set that operation's source entry mtime to `9223372036854775807` and its planned
   resulting seconds to `-9223372036854775807`; leave the valid spec delta at 2.
3. Serialize with `Plan::bytes()` and read those canonical bytes with `Plan::read()`.

Observed debug-build result: panic at `mutation.rs:390:89`, **attempt to add with
overflow**, rather than the API's validation `Err`. A `catch_unwind` around
`Plan::read()` confirmed this specifically; canonical formatting is not the cause.
The retained private probe is
`.test-agent/comparison-fixture-review/src/main.rs`, its input is
`.test-agent/comparison-fixture-review/overflow-plan.json`, and the command was:

```sh
cargo run --quiet --manifest-path .test-agent/comparison-fixture-review/Cargo.toml
```

This does not invalidate ordinary generated plans: their source epoch is bounded
to 2,000,000,000 and delta to 86,400. Replay validation also precedes root creation.
Release overflow behavior was not tested; do not present debug panic detection as
evidence of release acceptance or an out-of-root write.

**Fix direction:** use `checked_add` in validation and return an explicit invalid
timestamp error. If replayed source mtimes must equal the spec's deterministic
epoch, enforce that separately; do not silently impose such a schema change just
to mask the arithmetic issue. Add a canonical `Plan::read` regression that
requires `Err` without unwinding. The parent/implementer owns the correction.

# Other inspected contracts

- **Determinism:** framed SHA-256 domains, LE SplitMix64 words and rejection
  sampling are explicit. Source shape/sizes/payload classes and destination/class
  streams are separated. Adding destination IDs cannot consume an existing
  destination's RNG. Ordered plan bytes, rather than a fresh random selection,
  drive replay. Destination profiles do not silently identify streams by position.
- **Shape and quotas:** the reserved spine plus deepest leaf establishes the
  requested all-entry depth; eligible parent pools enforce separate directory/leaf
  fanouts. Reserved threshold cases precede largest-remainder allocations. Source
  counts and byte totals are checked rather than truncated. The reported 20k/100k
  plans demonstrate substantial planned topology, **not physical realization**.
- **Mutation semantics:** ancestor/descendant reservations cover structural roots,
  moved destinations and later leaves. Additions use fresh coordinates and are
  checked again against the final namespace. Early/middle/late XOR masks are
  nonzero; late offsets avoid the common header. Normalization restores incidental
  metadata while preserving explicit mode/mtime edits. Source recipes and mutation
  patches remain separate. The exact oracle compares realized source/target bytes,
  so equal-independent/CoW/hole byte-equality is not inferred from class names.
- **Reflinks and ownership:** nonempty preflight and each clone use the existing
  GNU `cp -a --reflink=always` primitive, without copy fallback. Initial regular
  inodes are checked for aliases within and across trees. Independent equal-byte
  replacement is a declared mutation with a live-distinct staging inode, not a
  fallback. Mutation paths target only owned destinations. Source checks bracket
  destination realization, and failures retain roots rather than repairing them.
- **Records and verification:** requested/completed journal pairs, exact per-class
  counts, canonical union coordinates, essential record hashes and inode-bound
  fingerprints are checked. Exact recipe reads and direct byte equality are
  independent of production comparison code. Read-induced atime changes do not
  redefine identity. This is owned/quiescent-input verification, not an adversarial
  filesystem sandbox or an atomic snapshot.
- **Concrete arithmetic/resource checks:** the two-million-source-entry cap and
  maximum parent weight of `1_000_000 * 1_000_000` bound weighted-pool totals by
  `2 * 10^18`, below `u64::MAX`. Source logical/written and aggregate mutation-write
  sums use checked additions. Generated append arithmetic is covered by the
  `i64::MAX - 17` maximum-file bound. Payload generation and exact reads use bounded
  buffers; full plans, inventories, journals and verdicts remain entry-sized
  retained data, not constant-space traversal. No large-N or large physical-tree
  resource result is claimed from the existing tiny realization.

# Acceptance boundary for the next review

The explicit `layout-coverage.json: not-assessed` is correct for this checkpoint.
Successful reflink, rewrite, punching or filling calls do not prove the intended
physical extent relation, fragmentation, compression or supported FIEMAP coverage.
Those require the next-stage independent observations and address-domain checks.
Optional skips must be excluded using the realized journal/histogram, not requested
class labels alone; the fixture guide already makes this obligation explicit.

The subsequent parent-requested review should examine actual core entrypoints,
independent layout evidence, declared/enumerated coverage, benchmark timer scopes,
joined-source reuse and campaign invalidation. This fixture review makes no
comparative-performance claim and does not substitute for that review.
