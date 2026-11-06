---
type: CrateGuide
title: Selected file comparisons
description: Opt-in finite comparison recipes, hash coverage, checked Btrfs layout scope, call-local source reuse and retained evidence.
resource: /tree/inspect/comparison.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
updated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e4fd67586ffefIQWzjxsGHil6v"
    title: Independent review and correction of actual EOF coverage and terminal-evidence parity
  - resource: "opencode://ses_e5009bd83ffehhoGoyVjYkbBmu"
    title: Completes and verifies the inherited comparison scaffold, finite scheduling, bounded evidence, live Btrfs backend and v5 transport
  - resource: /tree/inspect/src/recipe.rs
    title: Public immutable recipes, strict semantic identity and pure evaluation
  - resource: /tree/inspect/src/recipe_acquire.rs
    title: Actual fixed stage order, compact source outcomes and bounded scratch
  - resource: /tree/observe/src/file.rs
    title: No-follow opened regular objects, positioned reads and stability checks
  - resource: /tree/observe/src/layout.rs
    title: Descriptor-bound Btrfs address domains, paginated FIEMAP and canonical encoding
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Commission and accepted short/full hash and ownership requirements
---

# Selected file comparisons

The default remains `StatKey`: file size plus exact mtime, literal symlink
targets, and structural directory traversal. Nothing implicitly enables file
reads or FIEMAP. `file-comparison` enables the optional observation/hash backend
through `tree/inspect`, `tree/compare`, `tree/api` and `transfer/sync`.

## Select before observing

```rust
use diff_dirs_tree_inspect::{ComparisonRecipe, RecipeComparator, ContentCheck, SampleBytes};
let standard = RecipeComparator::new(ComparisonRecipe::content_hash()); // 16 KiB
let larger = RecipeComparator::new(ComparisonRecipe::content_hash()
    .with_content(ContentCheck::SampledHash(SampleBytes::KIB32)));
let exact = RecipeComparator::new(ComparisonRecipe::exact_bytes());
```

Supply a comparator to the existing `TargetInspection`, policy walker or sync
applier. `Policy::shape` may set an entry-specific recipe with `set_comparison`;
`DeclaredSelection::comparison_recipe` offers the contextual exact-name seam.
`SampleBytes::new(nonzero_bytes)` validates arbitrary logical coverage; the
16/32/64 KiB and 1 MiB constants are conveniences, not a closed size enum.

`ComparisonRecipe::layout_hash()` defaults to a 64 KiB logical layout prefix.
`with_content(FullHash)` and `with_layout(FullHash)` select complete hashes without
sample filters. `exact_bytes()` and `direct_layout()` are collision-free controls
under the same observation/quiescence assumptions. `with_stat` adds selected
metadata predicates. Layout/content recipes always require equal logical lengths;
mtime is **not** an implicit content/layout requirement. A selected conjunction
of layout and content predicates is not an inference that different layout means
different bytes. Literal links retain their literal-target comparison in every recipe.

The execution order is static:

1. Admission, resolved kinds and structural conclusions.
2. Size, selected mtime, selected mode, or literal symlink target.
3. Selected layout sample; complete layout only if it matches.
4. Selected content sample; complete contents only if it matches.

The first terminal difference, unsupported or unresolved result stops later
stages. Omission, terminal preservation, incompatible kinds and cheap rejection
do not acquire expensive evidence. Declared expectation and ownership guards run
before expensive acquisition; exact declarations never enumerate for hints.
`LegacyFull` remains StatKey-only and refuses shape-time recipe overrides.

`Comparator::recipe(shape) == None` preserves the existing custom `demand`/`compare`
protocol. `Some(recipe)` delegates the compatible leaf's **complete** meaning to
the built-in recipe; it does not append an arbitrary custom callback after I/O.
Policy/comparator accessors are pure. All I/O uses physical acquisition-cell paths,
not the logical comparison coordinates used to label policy refusals.

## Short and complete hashes

Both sampled modes use **XXH64 seed zero** for the prefix filter and **XXH3-128
seed zero** for complete acceptance. These are probabilistic, noncryptographic
predicates, unsuitable for hostile-input collision resistance. Sample equality
alone never accepts an unread suffix.

Content sampling reads `[0, min(length, sample_bytes))` in bounded chunks, feeding
both hash states. On a sample match, the existing XXH3 state continues through the
rest of the file. Complete hashes include **prefix plus suffix**, with `digest128`,
not a 64-bit projection. Empty/short inputs complete without a second prefix read;
sparse contents are logical zeros. Exact comparison uses paired bounded buffers
and rereads source bytes for each eligible counterpart; no file body is cached.
Before publishing or reusing a complete content digest, or accepting exact byte
equality, a one-byte positioned probe must confirm actual EOF at the admitted
length. This includes empty and short files: regular-file metadata alone is not
an EOF certificate (for example, procfs can report zero size for nonempty text).
Unexpected bytes are unresolved, read errors retain their causes, and no
unbounded read-to-end repair is attempted. Prefix rejection does not probe EOF or
scan the suffix. Diagnostics count these real additional read attempts/bytes.

Layout sampling covers a logical range, never an arbitrary raw-extent count.
The canonical `layout-linear-v1` byte stream includes its version/profile, EOF,
coalesced logical/physical runs, explicit holes and a record-count trailer.
Only the short encoder finishes at the artificial prefix EOF. The full encoder
retains its pending run and cursor tail across that boundary, producing the same
complete digest as unsampled normalization. Segmentation, page boundaries and
the SHARED flag do not change equality. Addresses beyond EOF are excluded.

## Checked layout capability

The initial backend supports **Linux Btrfs linear mappings on the same checked
live mount**, including files in different subvolumes. It obtains a descriptor's
unique statx mount ID, Btrfs filesystem identity and GET_SUBVOL_INFO subvolume ID.
The address domain is unique live mount plus filesystem identity; object binding
also records subvolume and inode. Different mounts, even with matching UUIDs,
are unsupported. Missing unique-mount capability never falls back to bare addresses.

Every FIEMAP query explicitly uses `FIEMAP_FLAG_SYNC`: it can initiate writeback
and block. It is not a pair snapshot or a dedupe operation. Queries contain at
most 256 extents, with a 4096-page per-cursor bound and checked range/progress
validation. UNKNOWN/DELALLOC are unresolved. Compressed/encoded, inline, tail,
unwritten, unaligned, merged and unrecognized mapping flags are unsupported.
No unsupported mapping becomes partial positive equality. Direct maps are capped
at 4096 normalized runs per side; limit exhaustion is unresolved.

No-follow, close-on-exec, nonblocking opens bind observations to fresh regular
descriptors. Identity, size, mtime/ctime, mode and link count are checked against
admitted metadata. Descriptor and final-name checks detect replacement/truncation
or changed stamps. Detected changes are unresolved, not retried. Real permission,
read and ioctl errors retain the original I/O cause and physical path. Callers
still own ancestor confinement and cross-file/lane quiescence: these checks are
not an atomic snapshot and cannot certify relocation-free concurrent mutation.

## Evidence and memory ownership

Source work starts lazily at the first eligible peer. Compact profile-specific
sample/full outcomes belong to call-local `AcquisitionCell`s, never the retained
successful-source cache. Full digests can be reused across sample sizes. A
same-profile prefix continuation can resume on a later matching peer; full-only
requests can also resume an available compatible prefix continuation. A different
prefix size may require a new sample read. An evicted prefix is reread explicitly;
a short digest cannot seed the other algorithm.

Idle continuation/map scratch has at most eight entries and 1 MiB charged Rust
payload capacity, plus fixed cache bookkeeping. Cached maps/readers/hashers end
with the joined call. The cache lock never spans I/O. Active work is separately
bounded per worker: 64 KiB byte chunks, two paired buffers for exact bytes, bounded
FIEMAP pages and at most two 4096-run direct maps. Comparison descriptors are
bounded by eight idle plus a conservative three per active leaf task; listing
descriptors are separate. These are ownership bounds, not RSS measurements.

`SelectionChoice::facts()` retains policy masking. `comparison_facts()` exposes
only this entry's reached compact evidence, never another lane's cached facts.
`PreparedDirectory::facts()` retains its own acquired-union/compact evidence,
including after execution enrichment. Readers, maps and hashers never enter a
prepared result. `DirectorySelection` and saved continuation keep the selected
recipe and final `Comparison`, **not digest witnesses or observed addresses**.

`EntryFacts::terminal_comparison` exposes an opaque `RecipeTerminal` for a
reached unsupported/unresolved recipe outcome, including unavailable backend,
failed object/domain binding and detected instability. It records the exact
selected recipe and reason without inventing stamps, digests or target
observations for skipped work. It is lane-local, hidden by policy-only masks and
retained through execution enrichment. The pure `RecipeComparator::compare`
replays it after cheap checks; mismatched recipes or contradictory cheap facts
are errors, not equality. Missing required evidence is likewise an error. This
runtime evidence is not part of saved selections or the v5 transport.

Recipe identity binds the fixed algorithms/seeds, layout profile, domain/SYNC
contract, stat predicates and prefix sizes. The per-entry recipe participates in
selection equality during refresh. SyncParts and the reconcile example codec are
v5; comparison Parts remains v3. Applications must still bind their contextual
selection configuration into policy identity/context. The listed reconciliation
executor remains stat-specific; its declaration BLAKE3 IDs are not content hashes.

## Diagnostics and verification

The optional phase recorder uses `diff-dirs.phases-v2`. Physical operations count
actual after-cache open/read/verification/binding/FIEMAP attempts. Comparison
classes time reached pure predicate expressions, **not all hash-update CPU work**;
whole-API timing still includes that work. Count-only `WORK_COUNTERS` report actual
bytes/reads, pages/SYNC attempts, source sample/full hits, prefix rereads, exact
source passes, map hits/rereads, sample rejections and full-stage reaches. Idle
scratch/descriptor peaks are maxima, not counts or total-process high-water marks.
Feature-disabled recording is compiled out. With the backend disabled, selected
heavy recipes return explicit unsupported results after their cheap checks.

Focused regressions live in [recipe tests](src/recipe_tests.rs),
[declared tests](src/declared.rs) and [layout tests](../observe/src/layout.rs).
The live test requires an explicit `DIFF_DIRS_BTRFS_TEST_ROOT`; optionally supply
`DIFF_DIRS_BTRFS_TARGET_ROOT` in a different **existing** subvolume. Tests create
ordinary owned children, never subvolumes or mounts. Missing opt-in is an explicit
capability skip, not positive backend verification. The
[implementation receipt](/design/comparison/implementation1.sol61h.md) records
actual checks and limits; benchmark tools are a separately owned effort.
