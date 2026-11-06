---
type: Design
title: Comparison benchmarks and deterministic reflink fixture campaigns
description: Implementation-ready design for Criterion kernels, a reusable seeded source-to-many fixture generator, and native predicate-aware inspection campaigns using existing performance machinery.
resource: /design/performance/comparison-bench0.gpt6ah.md
status: proposed-for-parent-review
generated: { by: "model:openai/gpt-6-astra#high", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e501c241fffes1CcMugCBKqyV5"
    title: Astra high source-grounded benchmark and fixture design for subsequent Sol xhigh implementation
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Committed parent commission for early-selected static comparison recipes and transient source reuse
  - resource: /perf/runner/README.md
    title: Existing campaign guarantees, archive builds and retained evidence
  - resource: /perf/runner/src/fixture.rs
    title: Required-reflink cloning, fresh-path checks and sorted independent fingerprints
  - resource: /perf/runner/src/scenario.rs
    title: Existing synchronization scenarios, private resets and payload verification
  - resource: /perf/runner/src/scheduling.rs
    title: Specified SplitMix64 mirrored ordering and two-control restriction
  - resource: /perf/runner/src/execution.rs
    title: Workload lifecycle, balanced engine, sample records and operation-specific validation
  - resource: /perf/runner/src/process.rs
    title: Retained child output, process-group timeout and wait4 CPU/RSS accounting
  - resource: /perf/runner/src/artifacts.rs
    title: Preserved control binaries, hashes and historical mode parsing
  - resource: /perf/runner/src/build_operation.rs
    title: Exact archived sources, compiler/lock provenance and historical instrument build assumptions
  - resource: /perf/runner/src/diagnostics.rs
    title: Separate resource measurement and metadata-only syscall audit
  - resource: /perf/runner/src/main.rs
    title: Existing CLI owns synchronization controls rather than selected comparison recipes
  - resource: /perf/runner/src/report.rs
    title: Existing pairing checks timing scopes but not predicate equivalence
  - resource: /perf/runner/src/lib.rs
    title: Cooperative host lock and explicit source fingerprint inventory
  - resource: /perf/operation/src/main.rs
    title: Sequential mirror calls, child API timer, feature-separated diagnostics and counter validation
  - resource: /measure/phases/README.md
    title: Explicit recorder ownership and summed service-span meaning
  - resource: /measure/phases/src/lib.rs
    title: Active stat classes and currently reserved FIEMAP/layout classes
  - resource: /support/filesystem/README.md
    title: Privilege-dependent bounded loop correctness rig and honest skips
  - resource: /support/filesystem/src/lib.rs
    title: 256 MiB loop-rig boundary and tiny payload helper, not a campaign generator
  - resource: /tree/inspect/src/shared.rs
    title: Joined immediate inspection and transient per-entry sharing seam
  - resource: /tree/inspect/src/declared.rs
    title: Exact-name inspection, guard ordering and source omission
  - resource: /tree/compare/src/coordinated/mod.rs
    title: Existing coordinated source-to-many traversal and caller-owned lowering
  - resource: /perf/README.md
    title: Existing metadata-shape walk fixture, timing distinctions and separate diagnostics
  - resource: /design/performance/comparison0.gpt6a.md
    title: Earlier donor-reuse experiment and separation of source sharing from target concurrency
  - resource: /design/performance/phase-counters0.sol61h.md
    title: Counter ownership, validity and overhead interpretation precedent
verification:
  method: Source inspection and explicit Markdown/OKF checking before commit
  scope: Design only; no new implementation, fixture execution or performance measurements
---

# Decision

Implement **Criterion benchmarks, a reusable fixture generator, and a native
comparison campaign**. Criterion alone is insufficient: calibrated in-process
work answers kernel-cost questions, while real inspection also pays for opens,
directory traversal, exact lookups, FIEMAP pagination, source-to-many sharing,
result handling and memory pressure. The existing native runner already supplies
the process orchestration normally sought from hyperfine. **Hyperfine is optional**
for informal command repetitions, not an additional acceptance dependency.

The parent reviews this design, then commissions Sol xhigh to implement it. Core
comparison implementation belongs to the concurrently commissioned Sol high.
This document does not supply new production comparison algorithms. Its reference
point is parent commit `23dffaa2`, especially the
[implementation brief](/design/comparison/implementation-brief0.gpt6ax.md).

The deliverable is useful immediately for comparing algorithms within one build,
and preserves exact builds for later reruns. It must measure real core entrypoints;
an independently implemented benchmark comparator is an oracle, not the candidate.

## What exists and what to reuse

| Existing owner | Actual useful mechanism | Boundary for this work |
| --- | --- | --- |
| `perf/runner/src/fixture.rs` | `fresh_path`, `clone_tree` using GNU `cp -a --reflink=always`, no-follow sorted fingerprints | Current generated source is four 4 KiB files and two links. It is not the requested complex generator. Fingerprints include metadata; they are not a universal comparison oracle. |
| `scenario.rs` | Private source/target resets, exact start equivalence, immutable-source and independent result checks | `Init/Clean/Sparse/Subtree` are synchronization scenarios. `verify` expects targets to become equal to source. A read-only comparison campaign must not call it as its result verifier. |
| `execution.rs` | Public `Workload`, `balanced`, chronological flushed attempts, host lock, failure retention | Add a separate comparison `Workload`; do not extend historical `Task` or `validate_operation_row` to mean hashing. |
| `scheduling.rs` | Seeded permutation followed by reversal | Reuse unchanged for multi-control campaigns; current API requires at least two controls and positive even blocks. |
| `process.rs`, `artifacts.rs` | Process-group timeout, stdout/stderr, `wait4` CPU/peak RSS, preserved binary SHA-256 | Reuse directly. Construct `Control` from a new typed comparison descriptor; historical `controls()` only accepts `none/noop/admin`. |
| `build_operation.rs` | Immutable archive/build recipe and detailed input/compiler/lock provenance | Its synthetic manifest, baseline/checks gate and four control labels are operation-specific. Use the provenance pattern, not that protocol. |
| `report.rs` | Descriptive paired spreads and chronology validation | Existing `pairs` only checks API versus process scope. Comparison caller must segregate semantic/coverage cells before using it. |
| `perf/operation` | Untimed preparation, timed API, untimed verification and serialization; separate diagnostic features | It invokes `mirror` sequentially for N targets. That is not evidence of joined source-to-many comparison reuse. |
| `measure/phases` | Explicit run recorder, bounded shards, outcome domains, service-span durations | FIEMAP/layout classes are reserved at this reference point. Byte amounts, page counts and reuse are not furnished by existing phase counts. Coordinate new counters with core. |
| `support/filesystem` | Tiny real Btrfs correctness tests with guardian and capability skips | Its privileged 256 MiB image and 26-file helper remain a correctness resource. Benchmark fixtures use an explicitly supplied existing reflink filesystem. |

The older [walk instrument](/perf/README.md) mainly generates empty files for
metadata-shape measurements. It supplies timing precedent, not representative
content acquisition or mutation distributions. Existing manifest BLAKE3 identities
name declarations; they never substitute for file-content equality.

# Ownership and implementation shape

Add two unpublished development packages, with ordinary workspace membership:

| Path / package | Responsibilities |
| --- | --- |
| `perf/fixture` / `diff-dirs-perf-fixture` | Reusable library and CLI: versioned specification, pure plan generation, canonical plan I/O, materialization, mutation journal, fixture verification and independent oracles. |
| `perf/comparison` / `diff-dirs-perf-comparison` | Library adapters over core; native `sample`, `campaign`, `build`, `report`; Criterion bench target; typed recipe/matrix configuration. |

Suggested modules are `fixture::{spec, plan, rng, materialize, mutation, oracle}`
and `comparison::{recipes, inspect, campaign, build, report}`. These are coherent
owners, not a generic arbitrary-command plugin framework. Both may depend on
`diff-dirs-perf-runner`; fixture uses its existing fresh-path, clone, fingerprint
and lock helpers. The runner does not depend back on either package. Core crates
never depend on these tools.

Keep runner edits small and mechanical: factor its campaign loop enough to add
a **single-control observation** entrypoint using repeated `[0]` schedules and no
ratios. Keep the mirrored scheduler's existing contract. This supports isolated
stat predicates and one-artifact diagnostics without inventing a duplicate control.
If shared runner source changes, extend its explicit `source_identity` inventory.
Do not add comparison parsing to the historical CLI or old operation-row schema.

For exact archived builds, a new comparison `build` command archives one full
committed repository revision containing the new tool, then builds that package
with `--locked` in the archive. It records all source inputs, actual lock, toolchain,
features, profile, flags, commands and executable hash. It supports this current
package layout only; revisions preceding the new instrument are explicitly
unsupported. Within-build algorithm comparisons use exactly the same executable.
Cross-revision paired claims additionally require the same instrument sources,
compiler/configuration and schema; differing instrument sources are a separately
labeled experiment. No old-source compatibility adaptation is required now.

# Deterministic fixture contract

## Specification, canonical plan and realization

Use schema `diff-dirs.fixture-plan/v1` and generator `splitmix64-v1`. The generator
uses the wrapping increment and two multiply/xor rounds already specified in
`scheduling.rs`. Specify golden output vectors in generator tests. This names the
algorithm, not `StdRng` or a dependency's unspecified default.

Derive independent stream seeds as the first eight SHA-256 bytes interpreted
little-endian over `diff-dirs.fixture/v1\0`, the master seed as LE u64, and
length-prefixed UTF-8 domain/identity components. Domains include `shape`, `sizes`,
`payload`, `destination/<id>` and `mutation/<class>`. Lengths use LE u64. Integer
range selection uses rejection sampling, not floating-point distributions. File
payload blocks derive by file ID and block index, permitting bounded generation
and deterministic seeking without holding a large file or consuming a shared RNG.
Emit random u64 values as little-endian bytes, truncate only the final block.

The configuration includes:

- Seed, exact regular-file/directory/link counts; maximum depth and directory/leaf
  fanout; integer depth weights and hot-subtree skew; bounded name lengths.
- Integer-weighted size buckets and content kinds, common-header length/fraction,
  sparse logical lengths and written ranges; explicit maximum file size.
- Source logical-byte and written-byte budgets; maximum total entries, maximum
  path bytes and depth; destination count and total mutation-write budget.
- Stable destination IDs with independent mutation specifications, quotas and
  destination seed overrides where wanted; exact names, never positional identity.
- Timestamp epoch/resolution, modes, requested optional features and strictness.

Plan before writing. The pure planner reserves a spine to the requested depth,
then distributes remaining directories among capacity-eligible parents with
integer depth/locality weights. It distributes leaves among eligible directories
with the requested skew. Stable IDs and raw generated-name byte ordering break
ties. Reject impossible count/depth/fanout combinations rather than retrying until
one happens to fit. Assign size/content classes by exact bucket quotas, using
largest remainder with schema-defined class-order tie breaks. Choose bounded
integer sizes within each bucket. If the resulting sum exceeds a budget, reject
and show the planned totals; do not silently truncate the last files or replace
them with empty payloads. Presets must be valid under their default budgets.

The canonical plan is compact UTF-8 JSON, fixed struct field order, sorted path/ID
arrays, BTreeMap order where maps are necessary, integer numbers only, and exactly
one trailing newline. The schema defines this serialization and rejects unknown
versions. Hash the exact canonical bytes with SHA-256. Retain a pretty rendering
separately if desired; it is not the plan identity. Paths are relative, generated
ASCII components, with no `.`/`..`, admin names or symlink traversal. Physical
output paths, creation times and machine IDs are outside the canonical plan.

Include every path, size, payload recipe, range and mutation operation explicitly
in the plan. Replay consumes this plan without rerunning random selection. A seed
with a future generator version is not the same recipe. Destination stream
derivation means adding destination `d8` does not change `d0` through `d7`.

## Materialization and required reflinks

The CLI takes a **new output root on an existing caller-selected filesystem**.
Canonicalize its parent and refuse an existing entry. Preflight a tiny reflink
inside the owned new root, retain the diagnostic if it fails, and never fall back
to copying. Use the existing `clone_tree` for source-to-destination cloning.

Create `source/`, stream the planned payloads, close/flush written files and apply
fixed metadata. Then required-reflink the source to each
`destinations/<stable-id>/`, checking distinct inode identity for corresponding
regular files. Apply that destination's journal only after its clone succeeds.
The source is never a mutation target. No deduplication step is allowed.

All data, seed files and fixture records live under the owned root:

```text
fixture.json                  # ready state, plan identity, realized capabilities
plan.json                     # canonical logical recipe
source/
destinations/d0/ ...
realization.json              # host/fs, inode bindings, exact observed counts
mutations.jsonl               # ordered requested/applied/skipped operations
oracle/                       # reference results and layout-coverage inventory
```

Publish ready `fixture.json` only after successful complete verification. Preserve
failed or partial roots with a failure record; replay requires a new root. No
automatic cleanup/pruning. `--plan-only` writes only the plan/report, without
pretending to exercise reflinks. Run materialization under the cooperative host
lock so it does not compete with cooperating benchmarks.

Set file and directory mtimes deterministically after creation/mutations, with
directories normalized bottom-up. Use a fixed representable epoch and integer
whole-second defaults; bind requested precision in the plan and verify observed
mtime exactly. Atime and ctime are recorded only as environmental observations,
not reproducible identity fields. Never pretend ctime can be restored. Literal
symlinks are not followed; set their metadata with no-follow APIs where supported,
and record unsupported metadata operations explicitly. Requested optional link
classes can skip only under an explicit `allow-unsupported` policy. Silent loss of
requested regular files, bytes, depth or mutation counts is an error.

## Payloads and presets

Provide `tiny`, `mixed`, and `deep-wide` presets plus a serialized spec override.
The following are proposed preset sizes, not measured workloads:

| Preset | Shape and budget | Purpose |
| --- | --- | --- |
| `tiny` | 96 files, 24 directories, 4 literal links, depth 6; under 16 MiB written source bytes | Fast real reflink integration tests; exact quotas exercise all required mutation classes. |
| `mixed` | 20,000 files, 2,000 directories, 200 links; depth 12, directory fanout 32, leaf fanout 512; 4 GiB logical / 2 GiB written source ceilings | Package-like skew, common headers, many small files and a long tail. |
| `deep-wide` | 100,000 files, 8,000 directories, 1,000 links; depth 32, directory fanout 128, leaf fanout 4,096; 8 GiB logical / 4 GiB written ceilings | Combined traversal depth, hot wide directories and meaningful content work. |

For `mixed`, a useful file-count distribution is 5% empty, 55% 1–4 KiB,
30% 4–64 KiB, 9% 64 KiB–1 MiB and 1% 1–8 MiB. Assign a separate content-kind
distribution including compressible repeated blocks, pseudorandom effectively
incompressible bytes, structured common-prefix headers, partially sparse files
and all-hole files. Preserve explicit threshold cases at 16 KiB and 32 KiB,
one byte below/above each, non-block-aligned tails, and files larger than both.
Reserve these edge cases before distributing the remaining quotas. For small
presets, explicit reserved quotas replace percentage rounding.

Include relative/dangling/changed symlink targets as literal strings. Hardlinks
inside a tree may be an explicit optional subcase; the ordinary preset uses
distinct regular inodes so accidental inode aliasing cannot spread a mutation.
Reflinks across destinations never mean hardlinks.

## Mutation levels, independent dimensions and collision control

Default destination profiles are `clean`, `very-sparse` (10 basis points = 0.1%),
`moderate` (1,000 bp = 10%), and `dense` (4,000 bp = 40%). A rate is converted to
an exact count using floor against its explicitly named eligible population;
emit numerator, denominator and achieved count. Tiny tests request exact counts
instead, since sparse percentages may round to zero. No hidden minimum of one.

Overall mutation rate is a useful preset shorthand. The plan resolves it into
**separate exact class quotas**, so users can request content-only or metadata-only
experiments without changing the tree. Use deterministic without-replacement
selection from sorted eligible IDs, domain-separated by destination and class.
Record both mutation roots and affected descendant counts for structural edits.

| Mutation class | Operation and metadata rule | Distinction it exposes |
| --- | --- | --- |
| `bytes-early` | XOR a guaranteed nonzero byte mask within the first 16 KiB; preserve length and mtime | Stat can match; both prefix sizes should reject before full acquisition. |
| `bytes-between-prefixes` | Edit strictly between 16 KiB and 32 KiB in an eligible longer file | 16 KiB must continue; 32 KiB can reject early. |
| `bytes-late` | Edit after 32 KiB, preferably near EOF, in a file longer than the common header | Prefix agreement requires full follow-up; no sampled-equal shortcut. |
| `bytes-resize` | Explicit append/truncate by a planned amount; separate from preserved-length classes | Cheap size rejection should suppress content/FIEMAP. |
| `mtime-only` | Change only mtime by a fixed representable delta | Byte/layout equality can hold while size+mtime differs. |
| `mode-only` | Toggle one planned executable bit while retaining read access; preserve mtime | Selected mode predicate matters; content-only need not differ. |
| `add/remove/rename` | Fresh reserved names, leaf edits or selected subtree roots; normalize incidental parent mtimes | Namespace/structural work, not byte-comparison disagreement; rename has old/new coordinates. |
| `type-change` | Regular↔link or empty-directory↔regular at disjoint roots | Kind rejection and opaque structural traversal. |
| `equal-independent` | Replace a cloned file with a newly written inode containing exactly the same logical bytes; restore size/mode/mtime | Content equal; nonempty mapped storage generally different, established by observation. This explicit mutation is not a reflink fallback. |
| `cow-range` | Rewrite only planned aligned/interior ranges, either equal bytes or changed bytes in separate subclasses | Partial-CoW layouts, retained prefix sharing and late layout divergence. |
| `hole-layout` | Punch a planned allocated zero range, or write zeros into a planned hole; preserve logical bytes and mtime | Hole/map differences with equal bytes, subject to real filesystem capability. |
| `link-target` | Replace a literal symlink target, including same-length strings | Literal-link semantics independent of file hashing. |

Every content-preserving claim is checked by the exact oracle. A write may be
optimized or compressed by the filesystem: record the physical realization rather
than asserting that a requested rewrite necessarily changed a mapping.

Allocate structural roots first and reserve their entire subtrees and rename
destinations. Allocate byte/metadata/layout classes to remaining disjoint leaves.
Check ancestor conflicts, shared hardlink aliases and fresh-name conflicts before
any I/O. Mixed predicates on one file are permitted only as an explicitly named
compound class with an ordered journal and its own expectation. Quota shortages
are planning errors. The result must not accidentally turn a late-only edit into
an early mismatch or conceal a byte edit with a removal. A common-header case
requires an intact prefix of at least 32 KiB.

For `hole-layout`, preflight required punching/allocation APIs. If a requested
representation cannot be realized, strict mode fails; `allow-unsupported` records
requested/applied/skipped counts and excludes that class from claimed coverage.
Reflink absence always fails, even in permissive optional-feature mode.

## Logical replay versus physical realization

The plan guarantees logical paths, bytes, metadata and operation selection.
It does **not** guarantee physical addresses, fragmentation, sharing boundaries,
compression decisions or FIEMAP pagination across recreations. Record filesystem
type, mount options (including Zstd policy), kernel, filesystem/address-domain
identity, flush/sync policy and observed extent flags. No mount setting alone
proves that an individual file is compressed or linearly mapped.

After mutations, close and sync written files, then capture actual layout coverage
outside timing using the chosen FIEMAP synchronization profile. Preserve per-class
counts for complete supported maps, unsupported compressed/encoded/inline/unknown
representations, scope mismatch, instability and I/O failure. Sparse holes need
explicit logical coverage through EOF. Actual Zstd Btrfs workloads may have many
unsupported layouts; these are meaningful coverage results, never equal results
or cheap successful comparisons. Content campaigns can still cover those files.

# Comparison instrument and semantic matrix

Select an immutable core recipe before acquisition. Recipe IDs must include stat
checks, algorithm/seed, layout normalization/profile, FIEMAP sync policy, content
prefix length and layout logical sample end. Names below are CLI proposal names,
not invented existing Rust constructors.

| Family | Controls to implement now | Interpretation |
| --- | --- | --- |
| `stat` | Existing size+mtime; size-only; explicit size+mtime+mode | Separate weaker predicates. They can legitimately match a byte-mutated file. |
| `layout` | Direct complete normalized-layout comparison; XXH3-128 full normalized layout; XXH64 prefix → XXH3-128 full layout | Same selected layout relation/profile; hash equality is probabilistic. The prefix is an initial logical range, not a raw extent-record count. |
| `content` | Exact bytes; XXH3-128 full logical bytes; XXH64 first 16 KiB → XXH3-128 full bytes; same with 32 KiB | Same logical-byte target relation, with exact versus probabilistic guarantees explicitly labeled. |
| `compound` | Explicit stat gates plus one of the above, or layout AND content | Separate named predicates; never pooled with pure content or layout. |

Use seed-zero xxHash recipes and the full 128-bit XXH3 result. Feed both selected
hash states during the prefix. Full digest covers prefix **and remainder**. The
benchmark must exercise the core implementation of this behavior, including
short/empty completion, not build a second fast path in the instrument.

Start layout samples with configurable logical ends of 16 KiB and 32 KiB for
controlled early/late cases; retain the actual selected end in every row. These
are not promises to read that many bytes or to fetch only one FIEMAP page. Record
raw returned extents and normalized ranges separately.

The executable supports these distinct measured scopes:

1. **Immediate inspector:** one planned directory through `inspect_group`, with
   joined lanes; declared counterpart through `inspect_declared_group`.
2. **Enumerated full walk:** normal read-only coordinated traversal with one
   source and N targets. Use `Coordinated` with contextual policies and the new
   recipes, not `TargetPolicy::full`/`LegacyFull` which permits StatKey only.
   Follow normal structural/opaque traversal; report what was actually visited.
3. **Declared exact-name traversal:** a prebuilt directory/name plan drives
   `DeclaredNames::Exact`, with no directory listing for hints. Plan parsing and
   declaration construction are outside this scope's timer. Report declaration
   setup cost separately. Core route validation and exact lookups stay inside.

For comparable namespace coverage, declared plans explicitly name the canonical
union of source and all destination coordinates, including added/removed names;
do not compare a source-only declared list to a complete enumeration without
labeling its narrower coverage. Respect `NotRequested` source semantics and
guards. Structural opaque subtrees must use the same leaf-versus-root reporting
policy as the ordinary walk. Also offer deliberately sparse exact-name selection
as its own cell; it answers another application question.

Timing begins before fresh source-session/root binding and ends after exhaustion,
final reductions and consumption of every result. Selected recipe parsing and
caller pool construction are outside. No sync/apply/dedupe operations run.
Collect compact per-coordinate/lane verdict records with explicit entry/byte
bounds; count their allocation and collection in the named scope. Compare them
to the independent oracle after the timer. Release prepared data per group;
retaining all maps or file bodies just to verify outcomes would change the
measurement. Record instrument outcome-buffer bytes separately from core scratch.

Start serial. An explicit thread count may select the existing inner execution
mode; record its precise scope. Do not claim N independent destinations or the
existing operation loop measures reuse: run joined groups, and add a
`separate-sessions` control that performs N independent inspections for the same
recipe, inputs and coverage. It isolates source reuse from algorithm changes.

Matrix axes are fixture plan/realization, mutation class and rate, recipe,
inspection scope, N, execution/resources, cache regime and measurement kind.
Use N=1,2,8 initially; arbitrary positive N remains configurable. Reuse scaling
uses homogeneous per-lane mutation profiles and stable IDs, so changing N does
not accidentally change from clean-only to dense-only work. A mixed four/eight
destination campaign is an additional realistic case, not the scaling control.

# Independent verification and stable starts

The fixture package's oracle is independent of production comparison code:

- Enumerate canonical names and actual kinds with standard no-follow filesystem
  operations. Compute selected stat fields directly; evaluate size/mtime/mode
  separately, including literal-link strings.
- Compare actual logical file bytes exactly in bounded chunks, including sparse
  zeros. Regenerate planned payload segments to verify source/mutations. SHA-256
  fixture fingerprints are useful tamper identities, not the sole exact oracle.
- Obtain raw FIEMAP pages independently of the production normalizer/digest and
  compare supported mappings using a small reference interval sweep: align logical
  boundaries, represent holes, compare address functions within the same checked
  domain and enforce EOF. Preserve raw-page evidence for failures. Do not call the
  production direct comparator as the oracle for the hashed comparator.
- Model profile exclusions and incomplete observation explicitly. A valid prefix
  difference may establish inequality before an unsupported suffix is inspected;
  a matching prefix can never establish full equality. Match the core's accepted
  partial-observation contract in the reference predicate and expose coverage
  differences. Prefer fully supported cohorts for matched layout speed ratios.

Recipe expectations are per path/lane and predicate, not a universal `changed`
bit. Verify counts **and coordinates**, so two incorrect verdicts cannot cancel
in an aggregate. Hash controls must agree with the exact/reference oracle on
these fixtures; this is bounded test evidence, not a claim that collisions cannot
occur. Unsupported, unresolved, not-assessed and structural results stay distinct.

Because this instrument is read-only, use the **same materialized source and
destinations for every candidate and repeat in a campaign**. Recreating them per
candidate would perturb exactly the physical-layout relation being measured.
Fresh fixtures are a separate repetition/realization axis. Compare independent
metadata/inode signatures and selected reference evidence before and after each
attempt; full byte verification at campaign boundaries plus per-attempt exact
verification under the default preverified regime detects preserved-stat edits.
If a candidate alters data, retain the failure and stop using that fixture for
subsequent performance samples; mark the remaining scheduled slots invalid.
Do not silently repair it and mix starts.

Implement this invalidation as a poisoned-fixture state in the comparison
`Workload`: later slots retain explicit errors without launching another child.
The shared engine can still preserve its complete planned chronology.

Preserve a source before/after exact recipe check and a no-mutation check for all
destinations. Atime may change from legitimate reads and is excluded. Stable
physical evidence is required when reporting layout comparisons: if pre/post
normalized maps change, invalidate the sample even when logical bytes do not.
Quiescent owned inputs are a condition, not an atomic-snapshot guarantee.

## Cache and timing honesty

Default regime is `preverified`: untimed verification reads the fixture before
each attempt. This warms data/metadata, but residency is unmeasured and a large
fixture may exceed RAM. Report that exact preparation policy, not “cold disk” or
guaranteed hot cache. Optional `warm-repeat` runs one untimed identical operation
immediately before the timed operation, using a fresh transient source session
for the measured call; distinguish OS caching from cross-call core retention.

No global `/proc/sys/vm/drop_caches`, automatic mount changes or uncontrolled
eviction. A future dedicated-host cold-cache protocol needs its own preparation
and validation; it is not needed for this deliverable. Optional local fadvise is
only a named best-effort hint and cannot certify cold metadata/content.

Setup, reflinks, mutation, flushing, oracle acquisition, warming and verification
have separate recorded durations outside operation time. A core-requested FIEMAP
SYNC inside the operation remains inside its timer. Process wall/CPU/RSS include
startup and child setup; API nanoseconds have the narrower scope above. Do not
subtract estimated diagnostics overhead from either measurement.

# Criterion scope

Add `perf/comparison/benches/comparison.rs`, `harness = false`, Criterion as a
dev-dependency, and named groups with stable IDs/configuration:

- Pure acquired-stat predicate evaluation through production functions.
- Production normalization/direct comparison/hash ingestion over prebuilt layout
  pages/maps, with equal, early-different, late-different, split/coalesced and
  hole cases. Mark synthetic in-memory scope; it excludes FIEMAP syscalls.
- Production full and sampled content algorithms through a supported bounded
  buffer/reader seam, with empty/short/threshold/common-prefix/early/late cases.
  If core exposes only opened-file observation, benchmark that real path as
  `warm-file-observation`, not as a pure CPU kernel. Do not expose private internals
  or copy algorithms solely to satisfy a microbenchmark label.
- A tiny precreated-fixture inspector group using fresh transient sessions each
  iteration, covering one versus multiple destinations. No reflink/mutation in
  the timed closure. Whole-walk scale belongs primarily to native campaigns.

Use `black_box` on inputs and consumed outputs; construct immutable cases outside
the loop. Use batched setup only for state that must be recreated each iteration,
and document whether teardown is timed. Retained hash/cache state must not turn
later iterations into a different algorithm. Validate expected results before
measurement. Criterion warmup/calibration necessarily influences cache state.
Keep buffers bounded and do not infer physical I/O throughput from logical
bytes-per-iteration. Set throughput denominators to actual intended input scope;
early rejection reports attempted input sizes separately from bytes consumed.

Kernel groups run without any mounted special fixture. Real-file groups require
an explicit fixture path and emit a clear capability skip/error when unavailable;
they never silently replace real files with buffers. Criterion baselines/estimates
remain in its normal output, accompanied by build/recipe/fixture identities. The
native campaign is the authoritative cross-approach tree comparison.

# Campaign records and work counters

Use a new observation schema, `diff-dirs.comparison-observation/v1`, in the child.
Validate exactly one row, its artifact and recipe identities, plan/realization,
selected destination IDs, timer scope and measurement kind. Retain malformed rows
before rejecting them, following the existing runner's failure behavior.

Required records:

- `campaign.json`: canonical matrix/recipe descriptors and hashes; immutable
  controls, compiler/lock/build flags, tool sources; host CPU/kernel/memory,
  filesystem/mount/address-domain data; exact seeded order, cache protocol and
  bounded resource configuration. Environment capture includes relevant flags,
  not arbitrary secrets.
- `samples.jsonl` and child stdout/stderr: every scheduled attempt, chronology,
  setup/verification/API/process durations, outcome validation, rusage and errors.
- `summary.json`: successful descriptive samples and valid same-cell pairs;
  failed/skipped/incomplete counts; per-predicate confusion against the oracle;
  layout coverage denominators and memory/descriptor data.
- Fixture identity and realized mutation histogram, by destination and class,
  including requested/applied/skipped counts and affected paths/bytes.

Separate timing artifacts from `phase-diagnostics` artifacts. Diagnostic API times
are not timing samples. Class durations from `measure/phases` are sums of elapsed
service spans, not an exclusive partition or CPU cost. New comparison diagnostics
need explicit quantities beyond its existing count/duration table:

| Work quantity | Required attribution |
| --- | --- |
| Bytes actually returned by reads and bytes fed to each hash | Source versus destination; prefix versus continuation; distinguish dual-hasher CPU input from physical read volume. |
| FIEMAP calls/pages, requested logical span, raw extents, normalized ranges | Source versus destination; prefix/full stages; sync policy and unsupported flags. A cached map lookup is not a new ioctl. |
| Eligible dispatches, cheap rejections, sample rejects/matches, full completions | Separate content/layout, per destination and mutation cohort; full digest completions may reuse prefix bytes. |
| Source observations/hash finalizations/map acquisitions and reuse hits | Unique after-cache work plus number of lanes served. Do not multiply source work by destination count or sum it once per lane. |
| Open/close counts, peak simultaneously live comparison FDs, peak retained scratch/map/prefix bytes | Bound by actual core resource configuration; separate instrument outcome storage and whole-process peak RSS. |
| Unsupported/unresolved/errors/structural/omitted/equal/different | Exact denominators and coordinates; feature disabled is absent capability, not supported zero work. |

A source result reused by seven lanes is one acquisition and seven reuse hits,
with the per-lane predicates still assessed. Counters must sit at real acquisition
boundaries; deriving bytes from file size or using number of demand requests is
not adequate. Attribute shared-source work once at group/run level, with separate
target totals. Instrument outcome collection can attach fixture class labels
after timing; core must not know the fixture vocabulary.

Validate cheap structural invariants: content-only has zero FIEMAP, stat-only
has zero content/layout work, no lane-local full continuation after sample rejection,
observed bytes within declared read bounds, active descriptors return to baseline,
and compatible joined lanes reuse source evidence. Exact-byte control may reread
source data per lane; report that cost instead of claiming digest-like reuse.
Another matching lane may legitimately cause shared-source continuation after an
earlier lane rejected; do not mistake that shared work for a failed short circuit.

Use fully supported, identical coordinate/coverage cells for algorithm ratios.
Compare full versus sampled content directly; compare direct/full/sampled layouts
within the same normalized profile. Exact versus probabilistic guarantees remain
visible even when their answers agree. Stat timings are a weaker-predicate baseline
table, never “faster content equality.” Unsupported-heavy layout campaigns show
overall cost **and coverage**; they cannot win a complete-content speed ranking.
When coverage differs between two layout algorithms, retain raw times and
conclusion counts, suppress the equivalent-work ratio. Never pair timing with
diagnostic rows or different N/regimes/scopes.

# Proposed commands

These are implementation targets, not commands already present. `ROOT` must have
an existing parent on the chosen reflink filesystem; each fixture/campaign/build
output below is new. The implementation should ship the referenced matrix JSON
files under `perf/comparison/matrices/`.

```sh
cargo build --locked --release -p diff-dirs-perf-fixture -p diff-dirs-perf-comparison

target/release/diff-dirs-perf-fixture plan --preset mixed --seed 1701 --destinations 8 --output /chosen/reflink/plan-1701.json
target/release/diff-dirs-perf-fixture materialize --plan /chosen/reflink/plan-1701.json --root /chosen/reflink/fixture-1701
target/release/diff-dirs-perf-fixture verify /chosen/reflink/fixture-1701

cargo bench -p diff-dirs-perf-comparison --bench comparison -- kernels
DIFF_DIRS_BENCH_FIXTURE=/chosen/reflink/fixture-1701 cargo bench -p diff-dirs-perf-comparison --bench comparison -- inspector

# REV is the full immutable commit containing core and these new tools.
target/release/diff-dirs-perf-comparison build . "$REV" .test-agent/comparison-build-timing --measurement timing
target/release/diff-dirs-perf-comparison build . "$REV" .test-agent/comparison-build-diagnostic --measurement diagnostic

target/release/diff-dirs-perf-comparison campaign /chosen/reflink/fixture-1701 .test-agent/comparison-content --build .test-agent/comparison-build-timing --matrix perf/comparison/matrices/content.json --blocks 8 --seed 1701 --regime preverified
target/release/diff-dirs-perf-comparison campaign /chosen/reflink/fixture-1701 .test-agent/comparison-layout --build .test-agent/comparison-build-timing --matrix perf/comparison/matrices/layout.json --blocks 8 --seed 1701 --regime preverified
target/release/diff-dirs-perf-comparison campaign /chosen/reflink/fixture-1701 .test-agent/comparison-work --build .test-agent/comparison-build-diagnostic --matrix perf/comparison/matrices/work.json --blocks 2 --seed 1701 --regime preverified
target/release/diff-dirs-perf-comparison report .test-agent/comparison-content
```

`plan` also accepts `--spec FILE`; explicit destination IDs/profiles and exact
class counts live there. `--destinations 8` expands stable preset IDs/profiles and
prints their realized quotas. Matrix rows select explicit destination IDs; they
do not secretly regenerate the fixture. A homogeneous scaling fixture is made
with a separate spec. Matrices expand into independent semantic cells, each using
balanced multi-control or single-control observations as appropriate.

Use a finite typed matrix schema rather than shell command templates. For
example, one cell of `content.json` is:

```json
{
  "schema": "diff-dirs.comparison-matrix/v1",
  "cells": [{
    "id": "content-enumerated-n1",
    "predicate_family": "content",
    "inspection": "enumerated",
    "destination_ids": ["d0"],
    "source_mode": "joined",
    "threads": 0,
    "baseline": "content-full",
    "recipes": ["content-full", "content-sampled-16k", "content-sampled-32k", "content-exact"]
  }]
}
```

Resolve recipe aliases to their complete versioned descriptors before hashing
the campaign configuration. The schema also accepts parameterized descriptors
for layout logical sample ends and selected stat gates. Ship a homogeneous
destination fixture spec beside the matrices for N=1/2/8 scaling; matrix validation
checks the selected IDs and mutation strata against the realized fixture.

`sample FIXTURE --recipe content-full --inspection enumerated --destinations d0`
is the simple read-only child/standalone boundary, returning the validated schema.
It also makes optional hyperfine straightforward:

```sh
hyperfine --warmup 1 --runs 8 --export-json .test-agent/comparison-hyperfine.json \
  'target/release/diff-dirs-perf-comparison sample /chosen/reflink/fixture-1701 --recipe content-full --inspection enumerated --destinations d0' \
  'target/release/diff-dirs-perf-comparison sample /chosen/reflink/fixture-1701 --recipe content-sampled-16k --inspection enumerated --destinations d0'
```

This hyperfine result is whole-command cost, including the standalone command's
setup/verification. It lacks native matched-block/coverage validation unless the
caller separately preserves and inspects the rows. It cannot replace the native
campaign or be mixed with its API timings. No hyperfine installation is necessary
for the commissioned implementation.

# Core integration requests and Sol xhigh handoff

Before writing adapters, obtain the reviewed core API checkpoint from the parent.
The benchmark requires these capabilities, with final names owned by core:

1. Serializable-by-description immutable recipe construction for all controls
   above; access to semantic IDs/profile/parameters without executing I/O.
2. Both ordinary joined inspection and declared exact-name comparison entrypoints,
   with contextual selection, `NoExecutionDemand`, and new transient source reuse.
   `Coordinated` lowering or an equivalent existing return seam must let the
   instrument consume compact comparison outcomes including clean results.
3. Explicit unsupported/unresolved outcomes and profile/scope information adequate
   to verify coverage. No automatic stat/content fallback on layout failure.
4. Fresh observation/session lifetimes and declared descriptor/memory bounds.
   Bench iterations cannot inherit live layouts/hashers from previous calls.
5. Diagnostic snapshots for actual bytes, FIEMAP pages/calls, staged rejection,
   source reuse and peak resources, feature-separated from timing. Existing phase
   counts alone do not satisfy this. Coordinate ownership/table version changes
   with the core agent rather than editing its modules concurrently.
6. Public production kernel/observation seams where naturally available for
   Criterion. If a seam is not suitable, use the real higher-level path and name
   that scope; do not delay the useful end-to-end campaign for a test-only API.

Build in coherent checkpoints:

1. **Fixture library/CLI:** pure deterministic plan, tiny/mixed/deep-wide presets,
   required-reflink materialization, independent destination journals, exact
   logical verification and capability inventory. This can proceed before core
   lands. Commit the schema and meaningful tiny integration coverage.
2. **Core adapter plus native observation:** all comparison recipe controls, both
   inspection schedules, predicate-specific oracles, read-only source-to-many and
   stable-fixture validation. Commit the explicit scope/output schema.
3. **Criterion and campaigns:** calibrated production-path bench groups, exact
   archived builds, `Workload` adapter, semantic-cell matrices, separate timing/
   diagnostic runs, retained failure and report commands. Commit their tests and
   maintained usage guide with actual command evidence.
4. **Bounded acceptance campaign:** tiny real reflink evidence plus one explicitly
   budgeted richer fixture on the available filesystem; full/sampled content and
   layout controls, exact controls, stat baselines, N=1/2/8 and early/late classes.
   Record skips and resource bounds. A large default preset need not run in CI.

Acceptance tests must verify golden seed/plan/replay identity, stream independence
when N grows, exact quota/eligibility failures, mutation conflict prevention,
preserved size/mtime byte edits, exact equal-byte replacements, source immutability,
private target inodes, reflink refusal, early/late semantics and complete-prefix
hash inclusion. Exercise required-reflink tests on a caller-chosen capable root;
capability skips must be visible as skips, not summarized as executed coverage.

Also verify no content/FIEMAP on stat or cheap-rejected entries, source reuse only
within the joined lifetime, no exact-name enumeration, layout unsupported coverage,
semantic/measurement mismatches rejected before pairing, malformed/failing child
rows retained, changed fixture invalidation, and no success claim for incomplete
campaigns. Kernel normalization oracle tests should deliberately vary raw page and
extent segmentation without changing the interval relation.

Run focused nextest coverage, strict Clippy, formatting, Criterion smoke execution
and explicit Markdown checks for changed owners. Test the shared runner after its
small loop refactor. Coordinate Cargo manifest/lock changes with the parent/core
agent. Acceptance gates concern correctness, bounded work, provenance and runnable
tools; **no arbitrary elapsed-time threshold** and no invented performance win.

## Connections and parent-owned index integration

This design operationalizes the selected recipes in the
[core implementation brief](/design/comparison/implementation-brief0.gpt6ax.md),
extends the [native runner](/perf/runner/README.md) through its existing workload
boundary, and preserves the [loop rig](/support/filesystem/README.md) as separately
bounded correctness infrastructure. It turns the earlier
[donor-reuse experiment](/design/performance/comparison0.gpt6a.md#first-wave-crosswalk)
into an N-scaling control without conflating reuse with concurrency. Diagnostic
interpretation follows the
[phase-counter design](/design/performance/phase-counters0.sol61h.md#recommendation-and-interpretation).

Parent owns the concurrently edited [design index](/design/index.md). Add one
entry under measurement/performance linking this document as the proposed fixture,
Criterion and comparison-campaign design; also cross-reference it beside the
comparison implementation commission. This author intentionally commits only
this model-suffixed document to avoid shared-index ownership collisions.
