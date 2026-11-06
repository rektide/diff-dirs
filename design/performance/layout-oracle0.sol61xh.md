---
type: ImplementationReceipt
title: Independent raw Btrfs layout oracle and Ready-bound evidence
description: Bounded native FIEMAP/SYNC acquisition, checked live mount/filesystem/subvolume identity, exact reference interval comparisons, separate immutable capture artifacts and real tiny Btrfs evidence.
resource: /design/performance/layout-oracle0.sol61xh.md
status: implemented-core-independent-layout-reference
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e500f49c7ffewcK3s5SSQuLIUm"
    title: Implemented and tested the independent raw layout slice, verified host UAPI and positive GET_SUBVOL_INFO success, and captured actual cross-subvolume and partial-CoW evidence
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Accepted logical-versus-physical realization and independent verification requirements
  - resource: /design/comparison/implementation0.sol61h.md
    title: Accepted Btrfs linear/SYNC/domain/partial-observation contract, not a production implementation dependency
  - resource: /design/performance/fixture0.sol61xh.md
    title: Previous logical fixture stage and timestamp correction; historical evidence remains intact
  - resource: /perf/fixture/src/layout/linux.rs
    title: Independent native no-follow observation and checked fd/name/domain binding
  - resource: /perf/fixture/src/layout/reference.rs
    title: Exact interval reference relation without production normalizer or digest calls
  - resource: /perf/fixture/src/layout/inventory.rs
    title: Read-only Ready-bound captures, coverage inventory and stable-start evidence
  - resource: /perf/fixture/tests/layout.rs
    title: Executed real Btrfs capture, CoW, sparse, limits, failure, cross-subvolume and preserved-source checks
  - resource: /perf/fixture/tests/layout-uapi.c
    title: Host-header native C ABI size/offset/ioctl-number cross-check
  - resource: /perf/fixture/README.md
    title: Maintained commands, resource bounds, evidence ownership and non-claims
  - resource: https://github.com/torvalds/linux/blob/v7.1/fs/btrfs/ioctl.c
    title: Actual upstream GET_SUBVOL_INFO/FS_INFO implementation and regular-fd dispatch; positive search return can survive successful copying
  - resource: https://github.com/torvalds/linux/blob/v7.1/fs/btrfs/fiemap.c
    title: Btrfs disk-bytenr mapping, encoded/inline flags, LAST semantics and whole-file SYNC waiting
  - resource: https://github.com/torvalds/linux/blob/v7.1/fs/ioctl.c
    title: Generic FIEMAP argument copying, SYNC preparation and returned flags
  - resource: https://github.com/torvalds/linux/blob/v7.1/fs/stat.c
    title: Unique mount-ID mask and descriptor-associated statx behavior
  - resource: https://github.com/torvalds/linux/blob/v7.1/include/uapi/linux/btrfs.h
    title: Actual Btrfs fixed-size ioctl layouts and request definitions
  - resource: https://github.com/torvalds/linux/blob/v7.1/Documentation/filesystems/fiemap.rst
    title: Straddling returned extents, holes, unsupported representations and no mounted block-device access
verification:
  method: Kernel-source and installed-header inspection, independent C ABI/control probe, isolated nextest/strict Clippy/rustfmt, actual tiny Btrfs capture and Markdown/OKF checks
  scope: Independent test/performance reference evidence only; no core code/dependencies, production adapters, Criterion, timed campaign or large physical workload
---

# Delivered checkpoint

Implementation commit **`f6878830`** supplies the core-independent reference slice
requested after the [fixture checkpoint](/design/performance/fixture0.sol61xh.md).
Code lives entirely in `perf/fixture`; the existing root Cargo manifest/lock,
`tree/`, `measure/`, runner, design index and `.beads` remain untouched.

The [maintained guide](/perf/fixture/README.md#independent-layout-evidence) owns
commands and full contracts. Public acquisition, relation and inventory APIs are
ready for later native adapters, without guessing or depending on live core APIs:

| Entrypoint | Meaning |
| --- | --- |
| `layout::acquire(path, Scope, Limits)` | Independent bounded raw FIEMAP pages or typed capability/stability outcomes; actual I/O errors retain their source and partial observation. |
| `layout::relation(source, target, Scope)` | Exact interval sweep over holes and supported address functions; full equality, prefix match needing follow-up, difference, unsupported or unresolved. |
| `layout::inventory::inventory(root, &Ready, Options)` | Caller-preverified runtime baseline, source-first acquisition, explicit resource limits and per-coordinate/per-destination references. |
| `layout::inventory::{capture,read_capture}` | NEW external immutable evidence artifact, full logical verification before/after, content hash and Ready identity binding. |
| `layout::inventory::{coverage,stable}` | Real denominators/flags/domains and pre/post supported mapping/domain/object stability, not byte fingerprints alone. |

Schemas: `diff-dirs.raw-layout-observation/v1`, `diff-dirs.layout-inventory/v1`,
`diff-dirs.layout-capture/v1`. Selected reference profile:
`diff-dirs.reference-layout/btrfs-linear-sync/v1`. No production normalizer,
direct comparator, content/layout hash or production observer is called.
SHA-256 names evidence artifacts/domain inventory labels only, not map equality.

## Kernel and UAPI verification

Checked upstream **Linux v7.1** source listed above, host installed C headers,
and actual kernel `7.1.0-debplus.1`. This does not claim byte-for-byte provenance
of the customized running kernel from the upstream tag. No local archived Linux
checkout was present, so upstream source retrieval was used.

The C/Rust ABI cross-check passed: FIEMAP header **32 bytes**, raw extent **56**,
FS_INFO **1024**, GET_SUBVOL_INFO **504**, plus corresponding ioctl numbers and
sector-size/UUID offsets. Native backend is explicitly 64-bit Linux; it does not
pretend the potentially different 32-bit structure ABI is covered.

### Important return-value finding for the core parent

**GET_SUBVOL_INFO returned positive `1` on success**, on both a directory and its
regular-file fd. The first private capture mistakenly tested `!= 0` and produced
stale `ENOENT` diagnostics. An independent C control showed:

```text
left directory: GET_SUBVOL_INFO rc=1, root=377; INO_LOOKUP rc=0, root=377
left/file:      GET_SUBVOL_INFO rc=1, root=377; INO_LOOKUP rc=0, root=377
```

The inspected kernel handler can retain `btrfs_search_slot()`'s positive return
for a non-exact ROOT_BACKREF lookup even after filling and copying valid output.
The implemented ioctl checks therefore use **`< 0`**, never `!= 0`. The scratch
control is `.test-agent/comparison-fixture/probe-root.c`; the initial all-I/O-error
capture remains as diagnostic history and is not positive coverage evidence.
Parent should inspect any production ioctl wrapper for this same assumption.

The fd/domain premise itself held: FS_INFO and GET_SUBVOL_INFO work on opened
regular files; GET_SUBVOL_INFO uses their containing Btrfs root, without requiring
the fd to name the subvolume's root directory. No ioctl substitution/fallback or
weaker bare-address domain was necessary.

Domain identity includes boot ID, descriptor `STATX_MNT_ID_UNIQUE`, FS_INFO UUID
and sector size. Subvolume ID/UUID and inode belong to object binding; `st_dev`
is observed there but deliberately excluded from address-domain equality. Fresh
descriptor stamps and final no-follow name/mount checks surround mapping. There
is no atomic snapshot claim: owned-input quiescence remains a condition.

Btrfs emits `disk_bytenr + extent_offset` for ordinary linear extents, not a
physical device LBA. Compression/inline representations set flags that exclude
them from this profile. A different supported address/hole function establishes
**layout difference only**, never byte inequality. The implementation performs
no block-device access, dedupe, repair or source/destination content write.

## Reference and evidence contracts

Raw requests use explicit FIEMAP SYNC and bounded positive extent arrays. Requests
advance by checked returned logical ends, preserve straddling raw extents and stop
only with proof of requested coverage or an explicit bound/error. Empty replies
prove remaining holes; absent evidence never becomes a hole. Ranges, order,
progress, header counts, logical/address overflow and exact EOF are checked.

Only LAST and SHARED are incidental accepted flags. UNKNOWN/DELALLOC are unresolved;
encoded/compressed, inline, unwritten, encrypted, unaligned, merged and unrecognized
flags are unsupported. The interval sweep aligns both sides' logical boundaries
and ignores equivalent segmentation. Supported early inequality may precede an
unsupported suffix. Matching any proper prefix demands full follow-up; a prefix
capture cannot certify the remainder. SYNC can wait for whole-file writeback even
for a prefix query, so logical request lengths are not physical-I/O denominators.

Default limits are 256 extents/page, 4096 pages and 65,536 raw extents/file; capture
limits add 100,000 entries, 10,000 regular files and 262,144 aggregate raw extents.
All are explicit, validated and retained. Exhausted aggregate extent budget marks
later coordinates not-acquired; entry/file budget excess fails before mapping.
Full logical pre/post checks are additional untimed entry-sized work. Raw bodies,
inventories and outcomes are bounded by these limits, not claimed constant-space.

`capture` creates NEW output **outside** the fixture. `layout.json`/`capture.json`
are read-only 0444; failed post-checks retain raw evidence and `failure.json`, not
a successful completion record. Existing fixture manifests and historical
`oracle/layout-coverage.json: not-assessed` are not rewritten or migrated.

`stable(before, after)` requires identical Ready/plan/root/coordinate bindings,
then compares actual object/domain stamps and supported full mapping evidence.
Detected changes are separate from uncertified coverage. Unsupported, I/O-failed,
unacquired or merely matching prefix evidence cannot certify a full stable start.
Tests deliberately preserve the same logical Ready identity while changing
synthetic mapping addresses: stability still rejects the start.

## Executed checks and actual coverage

```sh
cargo nextest run --manifest-path .test-agent/comparison-fixture/harness/Cargo.toml -E 'test(layout)' --test-threads 1 --failure-output immediate --success-output immediate
cargo clippy --manifest-path .test-agent/comparison-fixture/harness/Cargo.toml --all-targets -- -D warnings
rustfmt --check --edition 2024 perf/fixture/src/lib.rs perf/fixture/src/main.rs perf/fixture/src/layout/mod.rs perf/fixture/src/layout/linux.rs perf/fixture/src/layout/reference.rs perf/fixture/src/layout/inventory.rs perf/fixture/src/layout/tests.rs perf/fixture/tests/layout.rs
```

**10 focused tests passed**: six synthetic relation/stability tests, one C ABI test,
three real tests. Nine existing fixture tests were intentionally filtered out,
not capability-skipped. No full-suite rerun or timed comparison campaign is claimed.
Synthetic cases include split/coalesced/page boundaries, clipped straddlers,
holes/empty/EOF, unsupported suffixes, unresolved allocation, malformed/overflowed
ranges, no progress, page limits, detected object changes and domain mismatch.

Actual new tiny fixture/capture:
`.test-agent/comparison-fixture/layout-tests/fixture-356566-1793958639236875652/`.
The ready source and four destination trees contain **474 regular files** after
the declared namespace edits. Captured **469 returned pages / 584 raw extents**:

| Full-file self-coverage | Files |
| --- | --- |
| Supported complete maps | **337** |
| Explicit unsupported representation flags | **137** |
| Unresolved / I/O failures / not-acquired | **0 / 0 / 0** |

Observed flags include `0`, LAST, SHARED, ENCODED and their combinations; all were
retained, not inferred from mount configuration. There are **68 supported clean
source→d0 pairs**. Actual full-map differences in content-preserving/CoW cohorts:

| Mutation class | Supported different maps | Unsupported/unresolved pairs |
| --- | --- | --- |
| equal-independent | 2 | 4 |
| cow-equal | 5 | 1 |
| cow-changed | 5 | 1 |
| hole-fill | 6 | 0 |
| hole-punch | **0** | **6** |

The six hole-punch intentions were applied by fixture setup, but their encoded
representations are **not supported layout-effect coverage**; this named exclusion
was printed explicitly. Equal-independent/equal-CoW/hole-fill differing-map cases
were rechecked for exact equal logical bytes. Longer CoW cases retained matching
32 KiB layout prefixes yet differed after full follow-up. All-hole EOF coverage,
actual one-extent pagination, page-limit unresolved results and real prefix-only
acquisition also executed.

A second read-only runtime inventory had zero changed coordinates and explicit
stable-supported versus uncertified sets; unsupported files prevent a global full
stability claim. The real CLI executed a four-extent aggregate cap and retained
not-acquired coordinates. A deliberately insufficient entry budget retained failure
without a completion marker. Existing-output and inside-fixture output refusals,
0444 record modes, unchanged Ready identity and unchanged historical not-assessed
record were checked.

Cross-subvolume test executed under one mounted instance: unique mount ID
`2147483683`, subvolumes **381 / 382**, observed devices **184 / 187**, and inode
**257 / 257**. The reflink maps compared equal despite different `st_dev` values;
subvolume IDs correctly distinguished the objects despite inode-number reuse.
An equal-byte partial-CoW target rewrite then differed by observed address while
the source's descriptor binding remained unchanged. Owned subvolumes and logs are
retained under the corresponding `layout-tests/subvolumes-*` scratch root.

The wrong-filesystem tmpfs test and genuine missing-path errno/source preservation
also executed. Capability exclusions are reported as such, not fabricated equal
maps. Test/fixture setup elapsed times are not performance conclusions.

## Concrete next adapter step

Wait for the parent's reviewed production API checkpoint. Then construct native
`perf/comparison` recipe adapters against actual ordinary/declared/coordinated
entrypoints. Bind the frozen recipe's layout sample end to `Scope::Prefix`, and
match compact production outcomes to independent per-coordinate relations and
coverage. The stored 16/32 KiB rows are conveniences, not guesses about final core
prefix enums. Cheap stat/shape gates still use the independent logical oracle.

Use `Ready::identity` plus before/after runtime inventories to reject changed
object/domain/supported-map starts even if logical bytes remain identical. Retain
global errors and explicit unsupported denominators; do not win a ratio by silently
dropping unsupported or changed entries. Source reuse/work counters remain owned
by core acquisition boundaries and later campaign diagnostics, not inferred here
from sizes or number of raw reference requests.

Root membership/lock integration remains parent-owned. This package adds no new
dependency for the layout slice. Native campaign/archived build/report, Criterion,
broader physical fixtures and N-scaling measurements remain unimplemented in this
slice, as commissioned.
