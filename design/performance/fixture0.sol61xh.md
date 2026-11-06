---
type: ImplementationReceipt
title: Required-reflink fixture library — first implementation checkpoint
description: Delivered canonical seeded plans, substantial tree presets, independent mutation profiles, required-reflink realization and exact logical/stat/link oracles while leaving core and Cargo integration parent-owned.
resource: /design/performance/fixture0.sol61xh.md
status: implemented-fixture-stage-awaiting-workspace-integration
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: "2026-11-06" }
updated: { by: "model:openai/gpt-6.1-sol#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e500f49c7ffewcK3s5SSQuLIUm"
    title: Implemented and tested the fixture stage, then reproduced and corrected the independently reviewed canonical-replay timestamp overflow with checked arithmetic and a focused regression
  - resource: /design/performance/fixture-review0.sol61h.md
    title: Independent Sol high review at 008d62c6 identified the malformed canonical-replay timestamp addition overflow
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Parent-approved first-stage fixture requirements and subsequent comparison/Criterion campaign boundaries
  - resource: /design/comparison/implementation0.sol61h.md
    title: Concurrent core API/acquisition checkpoint read with explicit permission; no production edits made by this stage
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Parent's core comparison commission and architectural boundary
  - resource: /perf/fixture/README.md
    title: Maintained schema, CLI, contracts and integration guide
  - resource: /perf/fixture/src/plan.rs
    title: Pure capacity-aware exact shape, explicit recipes, budgets and canonical replay
  - resource: /perf/fixture/src/mutation.rs
    title: Disjoint structural/leaf journals and exact independent destination quotas
  - resource: /perf/fixture/src/materialize.rs
    title: Required clones, capability preflights, source immutability, failure retention and ready bindings
  - resource: /perf/fixture/src/oracle.rs
    title: Independent no-follow namespace/stat/link enumeration and exact bounded byte checks
  - resource: /perf/fixture/tests/fixture.rs
    title: Executed deterministic, substantial-plan, CLI and real-filesystem regression coverage
  - resource: /perf/runner/src/fixture.rs
    title: Existing actual fresh-path, clone and fingerprint primitives reused rather than copied
verification:
  method: Isolated scratch Cargo harness; nextest, strict Clippy, explicit rustfmt and rkt Markdown/OKF checks; standalone CLI plan/materialize/verify
  scope: Core-independent fixture stage only; large presets planned, tiny fixture physically realized; no comparative timed campaign or FIEMAP verdict
---

# Delivered

`perf/fixture` is an unpublished reusable library and CLI, **not another design
proposal**. It implements the first checkpoint of the
[approved benchmark design](/design/performance/comparison-bench0.gpt6ah.md#core-integration-requests-and-sol-xhigh-handoff).
Maintained usage and schema details live in the
[fixture guide](/perf/fixture/README.md). No core, runner, root manifest/lock,
`perf/operation`, design index or `.beads` changes belong to this checkpoint.

## Code and contracts

| Owner | Delivered contract |
| --- | --- |
| [`spec.rs`](/perf/fixture/src/spec.rs) | Versioned strict schema; exact counts/depth/fanouts, depth and hot-subtree weights, bounded names, size/content classes, timestamp/mode policy, byte/entry/path budgets, stable destination IDs, exact/rate quotas and optional strictness. |
| [`rng.rs`](/perf/fixture/src/rng.rs) | Specified SplitMix64 vectors; SHA-256 length-framed domain seeds; unbiased integer selection; logarithmic capacity-weighted tree placement. |
| [`plan.rs`](/perf/fixture/src/plan.rs) | Explicit source paths/IDs/payloads/ranges and destination operations; a reserved real deepest spine; exact largest-remainder quotas; sorted canonical JSON and SHA-256 identity; strict replay validation without reselection. |
| [`payload.rs`](/perf/fixture/src/payload.rs) | Random-access bounded payload rendering, LE words, random/repeated/common-header/zero/sparse/all-hole kinds and explicit written ranges. |
| [`mutation.rs`](/perf/fixture/src/mutation.rs) | Structural roots before disjoint leaf classes; exact per-class quotas and eligibility failures; early/middle/late guaranteed XORs, resize, metadata, namespace, regular-to-link, independent equal bytes, equal/changed partial-CoW, hole intents and literal-link targets. |
| [`materialize.rs`](/perf/fixture/src/materialize.rs) | New-root semantics; cooperative lock; nonempty required-reflink preflight and per-destination cloning; distinct inode checks; source immutability; flushing/fixed metadata; requested/completed journals and realized histograms; failure retention and read-only ready publication. |
| [`oracle.rs`](/perf/fixture/src/oracle.rs) | Standard no-follow enumeration/stat/link reads; exact regeneration and bounded byte equality; canonical union coordinates including structural changes; inode/environment inventories separate from logical recipes. |
| [`main.rs`](/perf/fixture/src/main.rs) | `spec`, `plan`, `materialize`, `verify`; pure `--plan-only`; no automatic cleanup, repair, fallback or mount/cache changes. |

The shape is not a flat small payload masquerading as a large tree. Maximum depth
counts all relative entry components; reserved directories reach `depth - 1`, with
a file at the final depth. Source counts are exact. Directory totals include each
tree's root, while the spec's requested directory count excludes it.

All mutation classes are disjoint per destination. Content edits preserve length
and mtime unless resize/mtime is the explicit selected class. Interior CoW writes
choose a late aligned range when the file is long enough, leaving initial prefixes
intact. Independent equal replacements allocate a new inode while the old inode
is still live, then rename over the clone; this is never a failed-reflink fallback.
Structural mutations can select whole disjoint remove/rename subtrees and record
both selected roots and affected descendant counts. Additions have fresh names
and obey remaining per-directory leaf capacity.

## Executed evidence

The scratch manifest at `.test-agent/comparison-fixture/harness/Cargo.toml` points
directly to the authored lib/bin/test paths and depends on the actual runner.
It has a private workspace/lock/target directory and is ignored; no shim is shipped
inside `perf/fixture` and no root Cargo resolution was changed.

```sh
cargo nextest run --manifest-path .test-agent/comparison-fixture/harness/Cargo.toml --failure-output immediate --success-output immediate
cargo clippy --manifest-path .test-agent/comparison-fixture/harness/Cargo.toml --all-targets -- -D warnings
rustfmt --check --edition 2024 perf/fixture/src/lib.rs perf/fixture/src/main.rs perf/fixture/src/spec.rs perf/fixture/src/rng.rs perf/fixture/src/plan.rs perf/fixture/src/payload.rs perf/fixture/src/mutation.rs perf/fixture/src/oracle.rs perf/fixture/src/materialize.rs perf/fixture/tests/fixture.rs
```

**Eight tests passed**, including golden RNG/domain/plan vectors; seed replay and
N4→N8 stream independence; destination seed isolation; exact floor-to-zero rates;
subtree conflicts/affected counts; invalid counts/fanouts/budgets/quotas/paths;
bounded non-aligned payload seeks; canonical CLI replay and plan-only non-readiness;
and real reflinks/mutations/tamper detection. This is correctness evidence, not a
performance comparison. Early/middle/late real-file checks assert preserved
size/mtime, unchanged preceding 16/32 KiB prefixes where applicable, and the exact
nonzero edited byte. Equal-independent/CoW/hole classes are checked by exact bytes.

The real test **executed on this checkout's Btrfs filesystem**, rather than taking
its explicit capability-skip path: four private destinations, **93 applied
mutations, zero optional skips**. The required-reflink refusal test also executed
on `/tmp/opencode` tmpfs, leaving `failure.json` and no ready manifest even under
`allow-unsupported`. Test roots are retained, including deliberately tampered ones.

A separate clean CLI materialization remains at
`.test-agent/comparison-fixture/acceptance-1701/`; standalone `verify` returned the
same ready record, with manifest mode `0444`. Its source is 96 files, 25 directories
including root, 4 links, depth 6, **7,247,836 logical / 5,881,026 planned written
bytes**. Four destinations apply 0, 16, 31 and 46 mutation roots. The canonical plan
SHA-256 is:

```text
d6db4828f8dd0733e4a936413eb9b2feae764a3b46705339bd90132c8963816e
```

Large presets were **pure-planned and fully validated, not physically materialized**:

| Preset, seed 1701, N4 | Source entries (files / directories incl. root / links) | Exact depth | Logical / planned written bytes |
| --- | --- | --- | --- |
| `mixed` | 20,000 / 2,001 / 200 | 12 | 2,171,239,583 / 1,734,292,632 |
| `deep-wide` | 100,000 / 8,001 / 1,000 | 32 | 2,363,701,848 / 1,978,014,348 |

The deep-wide distribution deliberately uses a smaller long tail than mixed so
the much larger exact tree stays within its defaults. Budget overflows still fail,
never silently truncate. The retained scratch plans/reports are
`{mixed,deep-wide}-1701.json` and `{mixed,deep-wide}-report.json` in that scratch
directory. No timed comparative campaign or production comparison algorithm ran.

## Exact parent integration

When root Cargo ownership is released:

1. Add `"perf/fixture"` to root `workspace.members`.
2. Run `cargo check -p diff-dirs-perf-fixture --all-targets` to incorporate the new
   package into the root lock while retaining existing compatible resolutions.
3. Run the package nextest/strict-Clippy/fmt commands in its guide using root
   membership; verify locked builds. No production dependency or coordinated core
   version bump is needed for this unpublished development package.
4. If retaining the staged wording in the guide, update its workspace-integration
   paragraph once the ordinary root build is verified. The parent owns the design
   index link to this receipt beside the approved benchmark design.

Own manifest dependencies are `diff-dirs-perf-runner` via `../runner`, Clap derive,
Serde derive, serde_json, SHA-256 (`sha2` 0.10), libc; dev-only tempfile. All are
ordinary explicit package dependencies; edition is explicitly 2024 to support the
isolated check. No core feature/version pin is introduced yet.

## Next-stage handoff and non-claims

Wait for the parent's reviewed core API checkpoint before adapters. The next
commissioned slice still owns:

- `perf/comparison`: immutable recipe descriptors, immediate/enumerated/declared
  adapters, joined versus separate source sessions and compact per-coordinate
  results through actual production APIs.
- An **independent raw FIEMAP/address-domain interval oracle**, using core's agreed
  profile/partial-observation contract but not its direct normalizer/comparator.
  Current `oracle/layout-coverage.json` is explicitly `not-assessed`; operations
  record physical intent, never pretend observed map inequality/sharing. Statfs
  type, mountinfo, inode bindings and allocated-block observations are retained,
  but bare address comparison is not implemented or authorized as evidence.
- Ready-schema extension/versioning for captured layout bindings and coverage if
  needed. Preserve the existing logical plan and distinguish realization identity.
  Newly recorded physical observations must not masquerade as deterministic seeds.
- Native `sample/campaign/build/report`, a small parent-reviewed runner
  single-control entrypoint if required, poisoned-fixture invalidation, matched
  predicate/coverage cells and separate timing/diagnostic provenance.
- Criterion production-path kernels/observations and tiny inspector groups; no
  benchmark-only algorithm copies. Final bounded acceptance includes richer real
  fixtures, N1/N2/N8 and source reuse/work counters after core verification.

The current [oracle interface](/perf/fixture/src/oracle.rs) already supplies exact
source/destination recipes and all logical/stat/link reference coordinates;
`Plan::read`, `verify` and `Ready::identity` supply stable input bindings. A campaign
must consume `mutations.jsonl`/realization histograms to exclude optional skips;
requested class labels alone are not applied physical coverage.

The [older walk harness](/perf/README.md#directory-walk-harness) remains its own
mostly-empty metadata-shape experiment. The [native runner](/perf/runner/README.md)
is reused for real primitives, not copied into a generic command framework; its
synchronization verifier is intentionally not this fixture's equality oracle.
These connections preserve the approved ownership boundaries rather than replacing
historical measurement claims.

## Review correction — canonical replay timestamp overflow

The [independent review](/design/performance/fixture-review0.sol61h.md#p2--malformed-canonical-replay-can-panic-during-timestamp-validation)
of predecessor `771d23c7`, committed at `008d62c6`, identified one P2: source entry
mtimes may reach `i64::MAX` under the existing replay schema, but `mtime-only`
validation added the positive delta without checking overflow. The new actual
`Plan::read` regression reproduced the debug panic at the reported addition before
the correction; canonical input formatting was not the problem.

Both timestamp additions in `mutation.rs` now share `mutation_mtime`, which uses
`checked_add` and returns `invalid mtime-only timestamp at <path>: source mtime plus
delta overflows i64`. This covers the replay validator and the neighboring public
`plan_destination` entrypoint. Ordinary `generate` inputs have a bounded epoch and
delta, but direct planner callers can supply entries outside that generated range.
Other neighboring timestamp handling assigns or compares values rather than
adding them; no unrelated timestamp/schema policy was changed.

The regression writes canonical plan bytes, calls actual `Plan::read`, and checks
`i64::MAX` and `i64::MAX - 1` source mtimes with explicitly wrapped requested
results: both return the timestamp validation error without unwinding. It also
checks direct destination planning rejects these additions. A normal plan still
replays, and the exact non-overflowing boundary `i64::MAX - delta → i64::MAX`
remains accepted by pure validation. This preserves the existing replay timestamp
range; it does not claim OS/filesystem representability of that extreme value.

Focused post-correction checks passed:

```sh
cargo nextest run --manifest-path .test-agent/comparison-fixture/harness/Cargo.toml -E 'test(canonical_replay_rejects_mtime_overflow_without_panicking) | test(canonical_seed_replay_stream_independence_and_exact_depth)' --success-output immediate
cargo clippy --manifest-path .test-agent/comparison-fixture/harness/Cargo.toml --all-targets -- -D warnings
rustfmt --check --edition 2024 perf/fixture/src/mutation.rs perf/fixture/tests/fixture.rs
cargo run --quiet --manifest-path /home/rektide/src/rekon/tool/rust/Cargo.toml -- check --okf design/performance/fixture0.sol61xh.md
```

Two focused tests passed, with the other seven deliberately filtered out; the
golden plan identity is unchanged. The complete original fixture suite, real
fixture materialization and release-mode overflow behavior were not rerun for
this bounded correction. Original stage evidence above remains historical, not
relabelled as new execution. Root Cargo ownership, `.beads` and the design index
remain untouched, and no timed campaign ran.
