---
type: ToolGuide
title: Deterministic required-reflink comparison fixtures
description: Versioned pure plans, substantial generated trees, independent destination mutation journals, required reflink realization, and exact read-only logical/stat/link verification.
resource: /perf/fixture/README.md
status: implemented-fixture-stage
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e500f49c7ffewcK3s5SSQuLIUm"
    title: Implemented and tested reusable fixture library and CLI independently of concurrent core comparison work
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Approved fixture, Criterion and native campaign design; this package delivers its first implementation checkpoint
  - resource: /perf/runner/src/fixture.rs
    title: Reused fresh-path checks, required GNU cp reflinks and no-follow inode-bound fingerprints
  - resource: /perf/runner/src/lib.rs
    title: Reused cooperative host lock without changing the historical runner protocol
  - resource: /perf/fixture/src/spec.rs
    title: Exact specification, presets, quotas and limits
  - resource: /perf/fixture/src/plan.rs
    title: Canonical explicit recipes, guaranteed depth and capacity-aware shape planning
  - resource: /perf/fixture/src/materialize.rs
    title: Required cloning, durable journals, ready publication and bound read-only verification
  - resource: /perf/fixture/tests/fixture.rs
    title: Golden replay, substantial pure plans, real reflinks and negative capability tests
verification:
  method: Isolated Cargo harness, nextest, strict Clippy, explicit rustfmt and Markdown/OKF checks
  scope: Fixture generation and logical/stat/link oracle only; no timed comparisons or FIEMAP layout conclusions
---

# Deterministic comparison fixtures

Development-only Linux/Unix library and CLI. A fixture has **one generated source
and multiple independently mutated, required-reflink destinations**. No source
directory is supplied, modified, deduplicated or repaired. All work goes into a
new root on an existing caller-selected filesystem. Failures retain their roots;
there is no cleanup/prune command and no copy fallback.

This is the first checkpoint of the [approved benchmark design](/design/performance/comparison-bench0.gpt6ah.md#deterministic-fixture-contract).
The exact logical/stat/link oracle is implemented. **Raw FIEMAP/address-domain
reference observations and comparison/Criterion campaigns are the next stage**;
`oracle/layout-coverage.json` explicitly says `not-assessed`. Successful CoW or
hole operations never establish physical-layout equality/difference by themselves.

## Build and use

Root workspace membership/lock integration is parent-owned during concurrent core
work: add `perf/fixture` to root `workspace.members`, then resolve the root lock.
No nested workspace shim is shipped. After that integration:

```sh
cargo build --locked -p diff-dirs-perf-fixture
target/debug/diff-dirs-perf-fixture plan --preset tiny --seed 1701 --destinations 4 --output /chosen/reflink/plan-NEW.json
target/debug/diff-dirs-perf-fixture materialize --plan /chosen/reflink/plan-NEW.json --root /chosen/reflink/fixture-NEW
target/debug/diff-dirs-perf-fixture verify /chosen/reflink/fixture-NEW
```

Every output must be new; its parent must exist. Materialization takes the
[native runner's](/perf/runner/README.md#guarantees-and-output) cooperative host
lock. It does not overlap cooperating campaigns; unrelated host I/O is not excluded.
Verification performs full exact recipe reads and direct source/target comparisons,
so it warms inputs and is not a constant-time manifest check.

`plan` performs no filesystem capability test. `materialize --plan-only` creates
only `plan.json` and a `planned-not-realized` report in a new root; it creates no
source, reflinks or ready manifest. Plan stdout is an untimed summary, not the
canonical plan bytes. `plan --report NEW.json` also retains that summary.

For editable configuration:

```sh
target/debug/diff-dirs-perf-fixture spec --preset mixed --seed 1701 --destinations 8 --output /chosen/reflink/spec-NEW.json
target/debug/diff-dirs-perf-fixture plan --spec /chosen/reflink/spec-NEW.json --output /chosen/reflink/plan-NEW.json
```

`--spec` is exclusive with seed/preset/destination flags. Stable destination IDs,
profiles, optional seed overrides and exact/rate quotas live in the spec. For
example, replacing one destination declaration with this yields content-only work:

```json
{
  "id": "d0",
  "profile": "late-only",
  "seed": null,
  "quotas": { "kind": "exact", "counts": { "bytes-late": 3 } },
  "structural_subtrees": false
}
```

For homogeneous N-scaling fixtures, give each stable ID the same quota/profile
definition. The default heterogeneous fixture is a different experiment.

## Shape and deterministic identity

| Preset | Files / directories / literal links | Exact depth | Source logical / written ceilings |
| --- | --- | --- | --- |
| `tiny` | 96 / 24 / 4 | 6 | 16 MiB / 16 MiB |
| `mixed` | 20,000 / 2,000 / 200 | 12 | 4 GiB / 2 GiB |
| `deep-wide` | 100,000 / 8,000 / 1,000 | 32 | 8 GiB / 4 GiB |

Directory counts above exclude each tree's root; plan/realization totals include
it. Depth is the maximum number of relative path components of **any entry**.
The planner reserves `depth - 1` real nested directories and a deepest file,
then fills capacity-eligible parents using integer depth/hot-subtree weights.
Separate directory and leaf fanouts are enforced. Names are bounded generated
ASCII; literal symlink targets may be relative or dangling and are never followed.
Ordinary files have distinct inodes, not within-tree hardlinks.

Twelve file cases are reserved before largest-remainder allocation of the remaining
size/content quotas: empty; 16/32 KiB threshold ±1; a non-block-aligned tail; longer
common-header/repeated files; allocated zeros; sparse ranges; and an all-hole file.
`mixed` uses the design's 5/55/30/9/1 size weights. `deep-wide` uses a smaller
10/60/25/4/1 distribution with a 2 MiB tail to keep its much larger tree budgeted.
Buckets specify inclusive integer bounds. Planned budget excess is an error with
totals, never truncation or substitution with empty payloads.

The [specification](src/spec.rs), [planner](src/plan.rs), [RNG](src/rng.rs) and
[payload recipes](src/payload.rs) are the schema's executable definitions:

- Spec `diff-dirs.fixture-spec/v1`; plan `diff-dirs.fixture-plan/v1`; generator
  `splitmix64-v1`. Unknown versions/fields and unsafe/conflicting plans are refused.
- SplitMix64 uses the specified wrapping increment and multiply/xor rounds.
  Range selection uses rejection sampling. Seed derivation hashes
  `diff-dirs.fixture/v1\0`, master LE u64, then each component's LE u64 byte length
  and UTF-8 bytes; the first eight SHA-256 bytes become an LE u64.
- Shape, sizes, payload classes, individual file/block payloads, destination IDs and
  mutation classes have independent streams. Adding destinations does not alter
  existing source entries or existing destination recipes. A destination seed
  override affects that destination only.
- Every entry, byte length, written range, payload seed, mutation coordinate,
  offset/mask, replacement target and metadata result is explicit in the plan.
  Replay validates and consumes it; it does not rerun random selection.
- Canonical JSON uses struct field declaration order, ASCII path/destination order,
  enum declaration order for typed BTreeMap keys, integer numbers, compact UTF-8
  and exactly one trailing newline. Mutations retain their explicit ordered IDs.
  SHA-256 names those exact bytes; physical output paths are absent.
- Payload rendering is random-access and bounded: a 64 KiB caller buffer and
  4 KiB generated blocks, LE random words, final-block truncation only. Full plans,
  inventories and reference rows are O(entries); full file bodies are never retained.

The golden tiny/1701/four-destination plan is pinned by the tests. Recreating the
same recipe does **not** promise the same physical addresses, extent splits,
compression, inode numbers or allocation decisions.

## Destination mutations

Profiles repeat `clean`, `very-sparse`, `moderate`, `dense` across stable `d0`… IDs.
For substantial presets these mean 0, 10, 1,000 and 4,000 basis points. The exact
root count is `floor(source_regular_files * bp / 10000)`; no minimum of one is
inserted. Named integer class weights resolve that count by largest remainder.
Tiny instead uses exact per-class quotas: 0, 16, 31 and 46 roots, respectively,
to exercise every class without misleading rounded percentages. Resolved records
carry numerator, denominator, eligible population and achieved requested counts.

All classes are implemented in [mutation planning](src/mutation.rs):

- `bytes-early`: guaranteed nonzero XOR at an offset below 16 KiB.
- `bytes-between-prefixes`: offset in `[16 KiB, 32 KiB)`.
- `bytes-late`: offset strictly above 32 KiB, beyond any selected common header.
  These three preserve length/mode/mtime; no early/middle edit hides a late edit.
- `bytes-resize`, `mtime-only`, `mode-only`: distinct size, fixed-second mtime,
  or owner executable-bit changes. No compound predicates are silently introduced.
- `add`, `remove`, `rename`, `type-change`: fresh reserved names; regular-to-link
  kind changes. `structural_subtrees` makes remove/rename reserve disjoint directory
  roots and their descendants. Journals distinguish roots from affected entries.
- `equal-independent`: newly written live-distinct inode with exactly equal logical
  bytes, mode and mtime. It is an explicit mutation, never a failed-reflink fallback.
- `cow-equal`, `cow-changed`: aligned interior 4 KiB rewrites, chosen near EOF;
  sufficiently long cases leave both content prefixes intact. Changed variants
  contain a guaranteed XOR; equal variants must pass exact byte verification.
- `hole-punch`, `hole-fill`: punch an allocated zero block or write zeros into a
  planned sparse hole; logical bytes and mtime stay equal. Actual map effects
  remain observations, especially with compression/zero-write optimization.
- `link-target`: changed literal target, including same-length strings.

Structural roots are reserved first, scarce/long-file classes next, additions last.
Selections are without replacement at the entry/root level; ancestor, fresh-name
and alias conflicts fail before I/O. Quota shortages name destination/class/count.

Hole punching is preflighted. `optional_policy: "strict"` fails on unsupported
requested optional APIs. `"allow-unsupported"` records explicit hole-punch skips
and excludes them from applied coverage; unsupported no-follow symlink mtimes are
recorded explicitly too. Reflink absence **always fails**. Silent losses of files,
bytes, depth or mutations are not permitted.

## Realization, records and verification

```text
fixture.json                  read-only ready manifest (0444), published last
plan.json                     exact canonical logical recipe
source/
destinations/<stable-id>/
realization.json              mount/kernel/fs, inode bindings, observed counts
mutations.jsonl               requested then applied/skipped (or failed) per operation
oracle/<stable-id>.jsonl       exact canonical-union stat/content/link verdicts
oracle/layout-coverage.json   explicit not-assessed until next-stage FIEMAP oracle
preflight/                    retained required-reflink/optional-API probes
staging/                      owned independent-replacement staging (normally empty)
.owned
failure.json                  only for a failed/partial realization
```

Materialization reuses `runner::fixture::{fresh_path, clone_tree, tree}`. It first
requires a real nonempty reflink probe, then clones the fully flushed source with
GNU `cp -a --reflink=always` for every destination. Every clone is exactly checked
before mutation, including distinct regular inode identities across trees. Written
files are synced; `syncfs` precedes verification. No mount/cache setting changes.

Modes and whole-second mtimes are normalized deterministically after mutations,
directories bottom-up, symlinks with no-follow APIs. Requested timestamp resolution
is bound in the plan and observed nanoseconds must be exactly zero. Atime/ctime
are environmental observations only; ctime is never claimed restored. Mountinfo
retains mount options, including compression configuration when present.

The [independent oracle](src/oracle.rs) uses standard no-follow enumeration/stat,
literal link reads and exact bounded file reads. It regenerates expected bytes
from explicit recipes and re-evaluates actual source/target byte equality. Separate
size/mtime/mode/content/link predicates retain every union coordinate; counts
cannot hide two wrong verdicts. SHA-256 fingerprints additionally bind actual
paths, inodes, modes, mtimes and bytes, but are **not the exact equality oracle**.

`Ready::identity()` names the particular realization, including record hashes and
inode/environment bindings. `verify` checks all required record hashes, exact
source/destination recipes, journal totals and requested/applied/skipped class
histograms, canonical union verdicts, and bound fingerprints. Legitimate reads may
change atime without invalidating it. This is tamper detection under owned-input
quiescence, not a security sandbox or atomic snapshot. A changed fixture is an
error, never automatically repaired.

## Library and checks

Public entrypoints: `FixtureSpec::preset`, `generate`, `Plan::{validate,read,bytes,identity}`,
`materialize`, `verify`, `Ready::identity`, `oracle::{source_entries,expected_entries,verify_tree,reference_rows,exact_files}`.
The future comparison package can consume the explicit plans and independent
per-coordinate rows without depending on a production comparator for its oracle.
No core crate depends on these development tools.

After workspace integration:

```sh
cargo nextest run -p diff-dirs-perf-fixture --success-output immediate
cargo clippy -p diff-dirs-perf-fixture --all-targets -- -D warnings
cargo fmt -p diff-dirs-perf-fixture -- --check
```

The real test accepts `DIFF_DIRS_FIXTURE_TEST_ROOT` on a caller-selected existing
reflink filesystem; otherwise it uses checkout `.test-agent/comparison-fixture/`.
Roots are retained, including deliberately tampered and failed cases. Capability
skips print `CAPABILITY SKIP`; they are not claimed as executed reflink coverage.
The implementation receipt records the actual isolated checks and live evidence:
[fixture stage](/design/performance/fixture0.sol61xh.md).

The older [walk harness](/perf/README.md#directory-walk-harness) measures mostly
empty metadata-shape fixtures; these substantial payload recipes are an extension,
not a rewrite of its historical measurements. The native runner's synchronization
`scenario::verify` expects target convergence and is deliberately **not** reused
as this read-only comparison oracle.
