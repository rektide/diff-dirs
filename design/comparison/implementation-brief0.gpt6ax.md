---
type: ImplementationBrief
title: Application-selected comparisons — implementation decisions and code map
description: Source-grounded commission for early comparison selection, statically ordered demand-driven layout and content checks, and bounded shared-source evidence.
resource: /design/comparison/implementation-brief0.gpt6ax.md
status: commissioned
generated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e5021d885ffeDzmu0E0iJllvDi"
    title: Human commissions Sol high implementation and review, early selection with static ordering, and short XXH64 samples followed by full XXH3-128 layout/content checks
  - resource: /tree/inspect/src/comparison.rs
    title: Pure Comparator, shape-only demand, semantic identity and stat short circuits
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary staged acquisition, lane-local results and shared source cells
  - resource: /tree/inspect/src/declared.rs
    title: Exact lookup and target census, guarded comparison and execution enrichment
  - resource: /tree/inspect/src/acquire.rs
    title: Masked concrete facts, call-local acquisition outcomes and separate retained successes
  - resource: /tree/inspect/src/policy.rs
    title: Early shape choices, inherited context, assessment omission and final selection
  - resource: /tree/inspect/src/source.rs
    title: Source lease and cross-call metadata cache lifetimes
  - resource: /transfer/sync/src/listed/manifest.rs
    title: Existing BLAKE3 declaration identity, explicitly not file-content hashing
  - resource: /transfer/sync/src/listed/selection.rs
    title: Current stat-specific refresh selection and independent ownership authority
  - resource: /design/observation/returns0.sol61h.md
    title: Checked return, masking, lifetime and schedule map
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Corrected application-selected comparison scope
  - resource: /design/observation/extent-hashes0.gpt6am.md
    title: XXH3-128 recommendation and canonical linear-layout encoding
  - resource: /design/comparison/fail-fast0.gpt61t.md
    title: Prefix filters and complete follow-up semantics
  - resource: /design/comparison/reflink0.gpt6a.md
    title: FIEMAP flag, pagination, compression, scope and synchronization research
  - resource: /design/performance/fclones0.gpt6ax.md
    title: Candidate filtering lessons and the actual local scheduling boundaries
  - resource: /design/comparison/implementation0.sol61h.md
    title: Parent-reviewed concrete core API, stages, transient evidence and continuation checkpoint
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Parent-reviewed Criterion, native campaign and deterministic multi-destination fixture design
---

# Commission and problem

Implement `diffdir-tree-comparison-opt` and its three comparison children using
Sol high; review the implementation with a fresh Sol high. The human explicitly
selects **early decisions about which comparisons run, with a static execution
order in code**. The parent owns interface review and integration.

At inspected parent `533bb88a`, production has no content hash or FIEMAP reader.
`Comparator::demand(Shape)` requests metadata/link facts before `compare` runs.
That supports today's stat predicate, but cannot express **size rejection before
expensive acquisition**, or **prefix rejection before a full read**. Putting every
new fact into its first demand union would miss the intended optimization.

The desired capability is explicit optional comparison recipes, selected before
expensive work, evaluated over acquired facts with short circuits and shared source
work. It must work through both existing inspection schedules and remain useful
to applications, rather than only to an internal test provider.

## Reviewed implementation checkpoints

Parent review selects Sol high's [concrete core checkpoint](implementation0.sol61h.md)
at `4b92ad1a`: early per-entry recipes, finite static stages, shared ordinary/declared
assessment, compact reached evidence, bounded call-local source scratch, and explicit
recipe meaning in saved selections. Prefer validated configurable prefix byte counts
with convenient presets over closed size enums. Verify the proposed descriptor-bound
Btrfs subvolume/mount capability on actual UAPI and fixtures before advertising it.
The implementation must update real selection transports alongside `SyncParts` v5.

The human additionally commissioned Criterion and complex seeded multi-destination
fixtures. Parent review selects Astra high's [benchmark design](../performance/comparison-bench0.gpt6ah.md)
at `ba3f71f3`: Criterion plus native read-only campaigns, with hyperfine optional.
Sol xhigh owns the fixture and benchmark implementation. The reusable generator
creates deep, skewed source trees, required-reflinks destinations and applies
disjoint seeded mutation classes/rates. Read-only candidates reuse one realization
so physical layouts remain comparable. Predicate-specific oracles and coverage
qualify timing comparisons; unsupported layout results are not successful equality.

Core and benchmark agents own separate paths. Core owns observation/inspection,
diagnostics and provider versioning; benchmark work starts with the independent
fixture package, then adopts the reviewed core interfaces. Parent joins those
checkpoints, integrates receiving pins and commissions the independent Sol-high
review. These are implementation decisions, not completed verification claims.

## Existing hashing: what applies

- `transfer/sync/src/listed/manifest.rs::digest` uses BLAKE3 for declarations:
  native path components, expected kind/executable state, platform and version.
  It does not open files. Its `ManifestId` cannot establish equal contents or
  equal layouts. Reuse the library/dependency knowledge, not this digest value
  or its semantic namespace.
- `extent-hashes0.gpt6am.md` is design, not implemented code. Adopt its
  **XXH3-128 seed-zero** layout-hash choice and explicit canonical input profile
  as the implementation starting point. Use `digest128`, not the 64-bit `Hasher`
  projection. Layout hash equality is an opt-in probabilistic predicate; direct
  normalized-map comparison is another choice, not mandatory hash verification.
- The human explicitly clarifies **short/long hashing for both layouts and file
  contents**: use **XXH64 seed-zero for the sample and XXH3-128 seed-zero for the
  full comparison**. Contents use a configurable **16 KiB or 32 KiB prefix**;
  choose 16 KiB as the initial opt-in recipe default and measure both. Layouts
  sample a bounded initial logical range of normalized mapping data, then check
  the full normalized layout only on a matching sample. These recipes should be
  the normal convenience constructors for their selected hash-based comparisons.
- The short algorithm's state cannot become a different long algorithm's state.
  Feed both states during the single prefix read/normalization, compare the short
  digests, then continue the long state on a match. The full digest covers prefix
  **and** remainder. Do not combine a 64-bit prefix digest with a suffix digest
  and call it XXH3-128 of the full file. A failed sample discards the long state;
  short files can finalize both from their already-complete input. Bound the
  retained source prefix state and descriptors explicitly. Exact byte comparison
  remains a separate collision-free alternative/control; both xxHash matches
  carry their named probabilistic, noncryptographic contract.
- The fclones assessment contributes staged rejection and small-file completion,
  not a new whole-tree size-grouping traversal or device-pool project.

## Decisions for the build

### Early choice, finite stages

Represent an immutable selected comparison recipe before costly observations.
Choose it from the existing contextual policy/comparator surfaces, with a usable
per-entry/region selection seam. A comparator fixed for a whole run remains a
convenient case. Resolve the precise API before implementing the backend.

Use a finite static ordering, for example:

1. Existing admission and kind/shape resolution.
2. Selected cheap stat expressions (size, then optional mtime/mode).
3. Selected normalized-layout prefix, then full-layout check on a match.
4. Selected logical-content prefix, then full digest or exact-byte check on a match.

Only selected stages run. Selecting both layout and content checks means a
documented conjunction, not that layout difference proves different bytes.
Content-only recipes never acquire FIEMAP. An optional mtime gate means the
application selected that compound predicate: mtime is not necessary for pure
byte or layout equality. Preserve the existing size-plus-mtime default and
literal symlink semantics. Empty and short files can finish when full requested
coverage has actually been obtained. Prefix equality alone never implies equality
of an unread suffix.

Policy/comparison accessors stay pure. Observation belongs in `tree/observe`;
inspection schedules I/O explicitly. Prefer concrete typed requests and a finite
stage sequence over a fact registry or an arbitrary request-more loop. Include
algorithm, profile, selected predicates and relevant sample parameters in semantic
bindings so continuation cannot silently change meaning.

### Both actual paths

- Ordinary: `shared.rs::assess_admitted` resolves shapes, calls `Policy::shape`,
  unions policy/comparator demands, acquires, compares, calls `Policy::select`,
  validates, then enriches selected execution inputs. Extend this staged path.
- Declared: `declared.rs::inspect_using` performs exact lookups or target census,
  acquires guard/expectation/comparator facts, then checks expectations and guards
  before comparison/selection. Preserve that guard-before-expensive-work boundary.
  An exact-name request must not enumerate a directory for hints.
- `LegacyFull` deliberately permits only StatKey and preserves its per-name
  source/target/error schedule. It is not the new recipe execution path.
- `SourceObservation::NotRequested`, omission, terminal preservation, structural
  differences and incompatible kinds must continue suppressing unnecessary work.
- Use actual acquisition-cell paths for new I/O: logical target coordinates can
  differ from physical staging directories. Existing comparator paths currently
  label errors; following them for new I/O without checking the binding is wrong.

### Facts, return boundaries and short-lived ownership

`AcquisitionCell` shares each fact outcome across the current joined lanes;
`SuccessfulCell` separately retains successful metadata/link facts across calls.
Use the former lifetime for new transient observations. Do not put live layouts,
open descriptors or partially consumed hashers into the cross-call source cache.

Prepare the source lazily on the first eligible counterpart. Reuse compatible
source digests/maps within the joined group, including ordinary and declared paths.
Keep counterparts bounded and release their heavy scratch promptly. Do not retain
whole file bodies to make content checks fit a per-side fact field. Exact byte
comparison can require a bounded paired observation; make its result meaning and
source reread cost explicit.

Decide explicitly what later views expose: masked requested facts/compact results
can survive into selection/preparation where useful, while readers and temporary
buffers end with acquisition. Existing `Comparison`, `PreparedDirectory`, immutable
`DirectorySelection`, generic coordinated lowering and data-only continuation have
different roles. Extend them only where needed; avoid an unrelated universal result
replacement. Remember that a clean coordinated group can still return retained
payloads; “clean” does not itself release facts.

### Layout and content contracts

Use bounded FIEMAP pagination and checked arithmetic; normalize logical ranges,
holes and EOF, coalescing across page/extent boundaries. A layout sample is a
specified logical range, not a raw count of records. Direct and hashed layouts
must agree about normalization. Unsupported compressed/inline/unknown mappings
yield explicit unsupported/unresolved results, never a partial successful digest.
Compare addresses only inside a checked live filesystem address domain; preserve
the intended Btrfs cross-subvolume opportunity when establishing that domain.
Choose/document the precise backend scope rather than comparing bare physical
numbers. SHARED is neither counterpart identity nor a required digest byte.

Bind observations to opened regular objects and report detected instability.
No-follow opening, fresh descriptor checks, bounded reads and real I/O causes
matter. Caller-owned quiescence still governs observations across files and lanes;
pre/post timestamps are not an atomic snapshot. Explicitly account for FIEMAP
SYNC/writeback in the selected profile and counters. Coordinate filesystem checksum
ideas with `diffdir-tree-observe-btrfs-csums`; it remains research, not an existing
portable content-hash provider.

## Verification and delivery

First return a small committed API/ownership checkpoint for parent review, grounded
in these actual call sites; then implement coherent committed stages. A fresh Sol
reviews correctness and the intended optimization before final integration.

Meaningful regression coverage must demonstrate:

- Selected stat-only, omitted, preserved and cheap-rejected entries issue zero
  content/FIEMAP acquisitions, including mixed lanes and declared inputs.
- Prefix mismatch suppresses full work; prefix match with a late difference reaches
  full work and rejects; full equal, empty, short, sparse and common-header cases.
- Lazy source-to-many reuse, profile isolation, no cross-call live-evidence reuse,
  actual physical target path use, original error causes and lane-local failures.
- Layout segmentation/pagination equivalence, holes, EOF, bounds, unsupported flags,
  scope mismatch, cross-subvolume behavior where available, and race detection.
- Enabled diagnostics record actual reached work and after-cache acquisitions.

Run appropriate default/all-feature and feature-disabled checks, strict Clippy,
formatting, documentation checks and a bounded reproducible measurement comparing
stat-only, full checks and sampled checks. Record bytes read, FIEMAP pages/calls,
source reuse, rejection fraction, memory bounds and end-to-end costs; include
all-match and early/late mismatch cases. Report capability skips honestly.

Keep the provider's coordinated version and exact internal pins coherent for the
public-interface change. Parent integrates receiving pins after review. Update
maintained documentation and the design index with actual delivered boundaries.
Use each author's actual session provenance. Existing `.beads/issues.jsonl`
changes are unrelated starting work; parent manages ticket updates separately.
