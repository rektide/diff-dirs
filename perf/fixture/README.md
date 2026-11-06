---
type: ToolGuide
title: Deterministic required-reflink comparison fixtures
description: Versioned seeded reflink fixtures, exact logical/stat/link verification, and separately bound independent raw Btrfs FIEMAP reference evidence.
resource: /perf/fixture/README.md
status: implemented-fixture-and-layout-reference
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: "2026-11-06" }
updated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e4f756365ffezqRQBSV8YBoKjQ"
    title: Corrected global final-name/domain proof failure certification while preserving ordered mapping-prefix evidence
  - resource: "opencode://ses_e4fb24f5fffesL3DEo58vuBJx4"
    title: Integrated fixture and comparison packages into the root workspace and connected the implemented Criterion/native tool
  - resource: "opencode://ses_e500f49c7ffewcK3s5SSQuLIUm"
    title: Implemented seeded fixtures, corrected replay timestamp validation, and added independent raw FIEMAP/domain evidence with real cross-subvolume and partial-CoW tests
  - resource: /perf/fixture/src/layout/linux.rs
    title: Independent native UAPI acquisition with checked live domain and object bindings
  - resource: /perf/fixture/src/layout/reference.rs
    title: Exact reference interval sweep, clipped prefix semantics and explicit unsupported coverage
  - resource: /perf/fixture/src/layout/inventory.rs
    title: Separate immutable Ready-bound capture artifacts and supported-map stable-start checks
  - resource: /design/performance/layout-oracle0.sol61xh.md
    title: Kernel-source/UAPI verification, positive ioctl success finding and actual bounded layout evidence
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
  method: Initial isolated Cargo harness plus integrated workspace nextest, strict Clippy, explicit rustfmt and Markdown/OKF checks
  scope: Fixture and independent raw-layout reference evidence; comparison observations and campaigns have their own guide and receipt
---

# Deterministic comparison fixtures

Development-only Linux/Unix library and CLI. A fixture has **one generated source
and multiple independently mutated, required-reflink destinations**. No source
directory is supplied, modified, deduplicated or repaired. All work goes into a
new root on an existing caller-selected filesystem. Failures retain their roots;
there is no cleanup/prune command and no copy fallback.

This is the first checkpoint of the [approved benchmark design](/design/performance/comparison-bench0.gpt6ah.md#deterministic-fixture-contract).
The logical/stat/link oracle and a separate independent raw FIEMAP reference are
implemented and consumed by the [production comparison tool](../comparison/README.md).
Existing fixtures' `oracle/layout-coverage.json` stays
`not-assessed`; new layout captures are separate evidence, never an in-place
upgrade. Successful CoW or hole operations alone still establish no layout result.

## Build and use

The fixture and comparison packages are ordinary root-workspace members with
the root lock integrated. No nested workspace shim is shipped:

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

## Independent layout evidence

```sh
target/debug/diff-dirs-perf-fixture layout-capture /chosen/reflink/fixture-EXISTING --output /chosen/reflink/layout-NEW
# A deliberately narrower observation, never complete-file equality by itself:
target/debug/diff-dirs-perf-fixture layout-capture /chosen/reflink/fixture-EXISTING --output /chosen/reflink/layout-prefix-NEW --prefix-end 16384
```

The output must be new and **outside the fixture**. It contains read-only `0444`
`layout.json` and `capture.json`. The latter binds the exact inventory bytes and
`Ready::identity()`. Capture takes the cooperative host lock and exactly verifies
the logical fixture before/after; it does not write source/destination contents,
plan, journals or ready manifests. A failed capture retains `failure.json`, and
raw `layout.json` remains if failure occurred after acquisition. `captured` means
the observation protocol completed, **not** that every file has supported maps.

Native backend: 64-bit Linux Btrfs, profile
`diff-dirs.reference-layout/btrfs-linear-sync/v1`. It checks descriptor `fstatfs`,
`STATX_MNT_ID_UNIQUE`, `BTRFS_IOC_FS_INFO` UUID/sector size, and the descriptor's
containing `BTRFS_IOC_GET_SUBVOL_INFO` root/UUID. Boot ID makes serialized unique
mount numbers incomparable across boots. Address domains exclude `st_dev` and
subvolume ID; object bindings include subvolume/inode and observed `st_dev`.
This permits cross-subvolume reflinks under one live mount, not arbitrary bind or
separate mounts with coincident addresses. No bare-device-address fallback exists.

**Kernel/UAPI detail:** GET_SUBVOL_INFO can return positive **1** on success. Only
a negative libc ioctl result is an error; `!= 0` would misreport stale errno.
The native C ABI test checks structure sizes, offsets and ioctl numbers against
host headers. Source/actual-kernel verification is recorded in the
[layout receipt](/design/performance/layout-oracle0.sol61xh.md#kernel-and-uapi-verification).

FIEMAP requests explicitly use SYNC, with at most 256 returned extents per page,
4,096 pages and a configurable raw-extent bound per file. Defaults are 65,536 raw
extents per file, 100,000 inventory entries, 10,000 regular files and 262,144 raw
extents across the capture. CLI `--page-extents`, `--max-pages`, `--max-extents`,
`--max-entries`, `--max-files`, `--max-total-extents` retain the selected bounds.
Exhausted aggregate extent budget records `not-acquired` coordinates, never empty
successful maps. Entry/file budget excess fails before FIEMAP acquisition.
Full logical verification is additional untimed, entry-sized work, not covered by
the narrower retained raw-map budgets.

Only LAST/SHARED are incidental supported flags. UNKNOWN/DELALLOC are unresolved;
encoded/compressed, inline, encrypted, unwritten, unaligned, merged or unknown
representations are unsupported. Raw returned flags/pages and capability/I/O
reasons remain in the inventory. Real I/O failures preserve operation, path,
errno/message and partial evidence; permission/I/O errors are not capability skips.
Only supported linear mappings compare address functions. Btrfs `fe_physical`
comes from its filesystem disk-bytenr domain, **not a device LBA or byte-equality
witness**. No block-device I/O or deduplication is performed.

The reference sweeps aligned logical interval boundaries, represents holes through
exact EOF, and tolerates equivalent extent/page segmentation. It clips straddling
raw extents to the requested coverage. Matching a proper prefix returns
`PrefixMatch { full_follow_up_required: true }`, never full equality. A supported
early difference may establish inequality before an unsupported suffix; unsupported
evidence inside the requested prefix cannot become equal. SYNC may flush/wait for
the whole file even for a prefix query: requested logical coverage is not physical
I/O volume, and none of these setup times are comparative performance results.

Public APIs:

- `layout::acquire`, `Limits`, `Scope`, `Observation`, `AcquireError`: bounded raw
  acquisition; before/after descriptor stamps and final no-follow name/mount checks.
- `layout::relation`: independent full or arbitrary clipped-prefix reference result.
  Global admission, descriptor/domain and final-name proof failures invalidate every
  interval, even after complete pages. Existing reason codes distinguish these from
  ordered mapping stops: an independently supported early difference can still
  precede a later unsupported mapping suffix. Failed binding evidence is never
  upgraded to equal, prefix-match or supported/stable certification.
- `layout::inventory::{inventory,coverage,capture,read_capture}`: runtime baselines,
  exact union coordinates, explicit denominators and separate immutable artifacts.
  The lower-level `inventory` requires a caller-verified Ready and caller-owned
  quiescence/locking; standalone `capture` performs that preparation itself.
- `layout::inventory::stable`: compares pre/post object/domain stamps and supported
  full maps, not merely logical byte fingerprints. It returns separate changed,
  stable-supported and uncertified coordinates; `complete_and_stable()` is false
  if any selected file is unsupported, unacquired or prefix-only. An actual detected
  change must not be discarded merely to manufacture a stable cohort.

Native campaign adapters must still bind their exact recipe parameters, retain
global fixture-change checks and compare matched supported/coverage cohorts.
Stored 16/32 KiB reference rows are conveniences; `Scope::Prefix` accepts the
actual selected recipe bound. Mutation class labels remain **requested** annotations;
use the existing applied/skipped journal/histogram for realized class coverage.

## Library and checks

Public entrypoints: `FixtureSpec::preset`, `generate`, `Plan::{validate,read,bytes,identity}`,
`materialize`, `verify`, `Ready::identity`, `oracle::{source_entries,expected_entries,verify_tree,reference_rows,exact_files}`.
The comparison package consumes the explicit plans and independent
per-coordinate rows without depending on a production comparator for its oracle.
No core crate depends on these development tools.

From the root workspace:

```sh
cargo nextest run -p diff-dirs-perf-fixture --success-output immediate
cargo clippy -p diff-dirs-perf-fixture --all-targets -- -D warnings
cargo fmt -p diff-dirs-perf-fixture -- --check
# Keep real fixture tests serial because they share the cooperative host lock:
cargo nextest run -p diff-dirs-perf-fixture -E 'test(layout)' --test-threads 1 --success-output immediate
```

The real test accepts `DIFF_DIRS_FIXTURE_TEST_ROOT` on a caller-selected existing
reflink filesystem; otherwise it uses checkout `.test-agent/comparison-fixture/`.
Roots are retained, including deliberately tampered and failed cases. Capability
skips print `CAPABILITY SKIP`; they are not claimed as executed reflink coverage.
The implementation receipt records the actual isolated checks and live evidence:
[fixture stage](/design/performance/fixture0.sol61xh.md).
The independent raw-layout slice has its own
[receipt](/design/performance/layout-oracle0.sol61xh.md); encoded/hole-punch exclusions
there are coverage results, not fabricated complete layout comparisons.

The older [walk harness](/perf/README.md#directory-walk-harness) measures mostly
empty metadata-shape fixtures; these substantial payload recipes are an extension,
not a rewrite of its historical measurements. The native runner's synchronization
`scenario::verify` expects target convergence and is deliberately **not** reused
as this read-only comparison oracle.
