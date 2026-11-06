---
type: PerformanceAssessment
title: Learning from fclones — useful work, scheduling and evidence cost
description: Source-grounded comparison of fclones and current diff-dirs, with a measured scheduling crossover, ranked performance experiments and explicit consumer and equality boundaries.
resource: /design/performance/fclones0.gpt6ax.md
status: assessed-with-bounded-scheduling-evidence
generated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e5090f909ffeUTatZnRBEq6byh"
    title: Compares fclones with current source and measures 128 clean paired/coordinated samples to rank scheduling and representation improvements
  - resource: https://github.com/pkolaczk/fclones/tree/a74f90d293e05856d19a4c0ac2b29b46ef16cf23
    title: Exact upstream checkout inspected, including README and walk/group/device/path/file/hasher/cache/rlimit sources
  - resource: /tree/inspect/src/shared.rs
    title: Lane-serial admission and assessment, staged demand and indexed-map threshold
  - resource: /tree/inspect/src/declared.rs
    title: Exact lookup and target-census acquisition preceding parallel demand work
  - resource: /tree/inspect/src/acquire.rs
    title: Shared outcome cells, eager paths, metadata retention and masked facts
  - resource: /tree/inspect/src/source.rs
    title: Generation-local source reuse and separately bounded idle retention
  - resource: /tree/inspect/src/comparison.rs
    title: Actual comparator inputs and implemented stat predicates
  - resource: /tree/compare/src/walk.rs
    title: Whole-directory frontier jobs deliberately select sequential immediate inspection
  - resource: /tree/compare/src/coordinated/mod.rs
    title: Sequential inter-group traversal and within-group parallel execution
  - resource: /tree/observe/src/names.rs
    title: Existing compact native name table
  - resource: /tree/observe/src/resources.rs
    title: Caller-owned raw-buffer reuse and idle bounds
  - resource: /design/observation/returns0.sol61h.md
    title: Current return boundaries and evidence lifetimes, including ordinary and declared schedules
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Human-corrected application-selected equality checks and short-lived layout hashes
  - resource: /design/performance/selection0.sol61x.md
    title: Historical allocator evidence distinguishing shared selections from transient cost
  - resource: /design/performance/reassessment0.sol61x.md
    title: Historical warm real-payload evidence and verification overhead
  - resource: /design/performance/pool-occupancy0-syn0.glm53max.md
    title: Proposed occupancy measurements and precise limits of their interpretation
  - resource: /perf/README.md
    title: Existing read-only topology controls and measurement boundaries
  - resource: /perf/results/fclones/README.md
    title: Exact Rust probe, all 128 samples, result parity, environment and reproducibility limits
  - resource: /doc/consumer/jj-waltz.md
    title: Current consumer adoption, inherited region meaning and historical performance claims
  - resource: file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs
    title: Example consumer's source-qualified ordinary policy and cohort
  - resource: file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs
    title: Example consumer's per-receiver native listed call with shared SourceSession
verification:
  method: Read upstream and local source plus prior investigations; run same-artifact clean paired/coordinated topology probe; check owned Markdown and provenance
  scope: Source assessment and warm synthetic wall-time evidence; no fclones timing, production optimization or current JW benchmark
---

# Finding

**Borrow fclones' discipline of reducing expensive work and keeping useful work
available to workers. The highest-value opportunities here are scheduling shape
and transient representation cost.** Its hash algorithms are primarily lessons
for our optional stronger checks, not an accelerator for existing stat comparison.

Our useful advantage is already knowing the counterpart's relative name and, for
multiple targets, having a canonical source. We can share source acquisition and
discard completed immediate evidence instead of retaining a whole-tree candidate
catalog. Preserve that advantage while borrowing their file-level scheduling,
work ordering and resource accounting.

The bounded probe below confirms a relevant crossover: for four targets,
coordinated P4 wins the flat-directory case (**44.6 ms** median versus **102.7 ms**
for independent frontier walks), while the frontier wins the many-small-directories
case (**61.4 ms** versus **106.2 ms**). This motivates combining source sharing
with directory and entry concurrency; it is not a measurement of that proposed
combination or of fclones.

Inspected baselines: diff-dirs **0.11.0**, commit
`d49e2c0b6012b45deed3df17aa29f8e909fbd07e`; jj-waltz
`7ef915b0cb0b4971fcfb085e89f6c658c9ee7708`; fclones
`a74f90d293e05856d19a4c0ac2b29b46ef16cf23`, cloned to
`~/archive/pkolaczk/fclones`. Local source links below describe these revisions.
JW is an example consumer; the optimization owners are mostly diff-dirs.

## 1. What each system buys with its work

| Concern | fclones | diff-dirs |
| --- | --- | --- |
| Question | Which selected files have matching contents, regardless of name? | What differs at corresponding names, and what selected reconciliation work follows? |
| Candidate discovery | Scan selected trees, collect files, group by size and identity, refine by hashes | Sorted immediate name unions, early policy, kind resolution, requested facts, comparison and selected work |
| Default equality | Size plus full-content hash for surviving distinct objects; optional cache changes evidence freshness | Selected stat heuristic and literal links; current built-ins do not read regular-file contents |
| Traversal output | Unordered scan, global stages, final grouped report | Ordered DFS and lane-specific summaries; consumer mutation/control and continuation boundaries |
| Error behavior | Many unreadable/vanished entries are omitted, sometimes with warnings | Ordered errors and honest partial coverage; failure is not a clean comparison |
| Memory shape | Whole selected file set and intermediate groups, with shared path prefixes | Active listings/plans/frontier plus bounded idle source cache; wide batches still expensive |
| Shared work | Hash once for identical file IDs during a hashing stage | Source observations shared across counterparts; destination observations and decisions remain separate |
| Execution | Main scan pool plus per-device random/sequential hash pools | Caller-owned pool; paired directory frontier or sequential coordinated groups with inner parallelism |

`fclones group --isolate A B` groups matches across roots; it does **not** become
a path-corresponding directory diff. Default fclones also skips hidden/ignored
files and file symlinks. An unqualified CLI stopwatch comparison would therefore
mix coverage, evidence strength, scheduling and output obligations.

For identical copied trees, genuine counterpart matches survive prefix/suffix
filtering. Without a reusable hash or same-object identity, content confirmation
still reads those matching files. Our clean stat-only path deliberately buys a
weaker answer much more cheaply. fclones' staged hashes are especially useful when
many *unequal* candidates can be rejected, not as free acceleration for clean copies.

Their README benchmark tables describe fclones 0.9.1/0.12.1 and cold-cache
duplicate-finding workloads. They establish neither current speed nor a speed
ratio against diff-dirs. This assessment uses the implementation as the lesson.

## 2. The most transferable mechanisms

### A. Cheap rejection before expensive acquisition

The ordinary fclones pipeline is scan → size groups → path/identity filtering →
prefix hash → optional suffix hash → full hash. Candidate sets shrink between
global passes; small files can finish at the prefix stage. The implementation
uses a 4 KiB minimum prefix, a maximum prefix of 4 KiB on SSD / 16 KiB otherwise,
and suffix thresholds of 64 KiB on SSD / 64 MiB otherwise. These are workload
tradeoffs: avoid another seek unless enough full reading can be saved.

Source: [group stages][fc-group-stages], [device parameters][fc-device].
`group_by_size` itself is a serial aggregation loop in this revision, despite
the README's broad description that every processing stage is parallel.

**Our translation:** keep name/policy rejection early; for stronger checks,
request expensive evidence only after the chosen cheap predicate survives.
The [corrected equality-check proposal](/design/observation/equality-checks-pitch0.gpt6ax.md)
already expresses the right adaptation: lazily prepare the source once when
the first eligible counterpart needs it, then consume each counterpart's evidence.

This is an extension of existing staged inspection, not a missing general
policy mechanism. Currently `Demand` contains attributes and literal links;
the comparator's demand is determined from `Shape` before comparison. A future
size-then-FIEMAP recipe needs a further explicit acquisition stage. Adding FIEMAP
to an unconditional union would defeat the filter's purpose. Also, size and mtime
come from the same metadata acquisition: reordering their comparisons does not
usually save a stat syscall.

The correct gates depend on the question. Different mtimes can reject stat-key
equality, but do not establish different bytes or backing layout. Different
physical layouts can contain identical bytes. Keep these predicate meanings
explicit rather than imposing one universal cheap-to-expensive chain.

### B. Expose enough independent work, at the right granularity

fclones [enumerates each directory, then spawns each entry][fc-walk]. On Unix it
sorts dirents by inode, partitions directories/links/files, and submits directories
first and files last. Rayon owners normally pop LIFO: local workers tend to
process leaves while older directory work is available to thieves. This is a
deliberate queue-shape choice, not simply "use Rayon."

Our actual paths have three different bottleneck candidates:

1. **Paired frontier:** [walk.rs](/tree/compare/src/walk.rs) runs each directory
   job with `Execution::Sequential`. Broad directory fanout can scale; one huge
   immediate directory cannot use multiple workers through this path.
2. **Coordinated ordinary inspection:** [shared.rs](/tree/inspect/src/shared.rs)
   lists/admit targets in a loop, then assesses lanes in a loop. `indexed_map`
   parallelizes only at **64 or more** entries, with minimum split length 8.
   [Coordinated](/tree/compare/src/coordinated/mod.rs) processes one directory group
   at a time. Many 16-entry directories do not become a parallel file workload
   merely by selecting `Execution::Parallel`.
3. **Declared inspection:** [declared.rs](/tree/inspect/src/declared.rs) performs
   exact source/target lookups and kind resolution in serial lane/name loops
   before its parallel fact-demand stage. That stage cannot recover parallelism
   for metadata already acquired by the lookup. Target census also resolves kinds
   in its initial loop. This path needs its own measurement.

**Best structural direction:** bounded work units for a source name and its
admitted counterpart set, combined with independent-directory work when available.
Keep results indexed by logical order; physical execution order need not determine
publication/error order. Preserve whole-batch policy/selection barriers, per-lane
demand masking and joined control points. Names, shape and selection callbacks
currently operate on batches: a file worker cannot silently replace those APIs.

Two distinct experiments follow. Within one wide group, transpose eligible work
from lane-major to source-name-major. Across many tiny groups, a bounded ready
directory frontier or batch of independent admitted groups is needed; simply
lowering the 64-entry cutoff could increase scheduling overhead without supplying
enough useful work. Existing paired J/K machinery is precedent, not already the
coordinated scheduler. The [return inventory](/design/observation/returns0.sol61h.md)
explains the evidence lifetimes a new assessment unit must respect.

### C. Bound resources separately from thread count

fclones [rehash][fc-rehash] partitions by device, sorts by location, and limits
submitted hashing tasks to **8 × that device pool's workers**. Its source comment
reports over 20% extra memory without that task cap on one million files; that is
upstream's observation, not our reproduction. It separately gates open files.
This cap applies to hashing, **not** the traversal's per-entry task submissions.

Copy the principle into caller-owned admission controls: active jobs, pending
result bytes, descriptors and large evidence buffers are different budgets.
Our J/K directory counts, native idle-buffer cap, and source idle-cache charge
already express parts of this separation. None is a total active-memory limit.
One wide directory or many active source leases can exceed an idle byte budget.

Keep safe joined scopes and the caller's shared pool. Upstream's hashing code
uses device feeder threads, `spawn_fifo`, blocking semaphores and an unsafe
borrow-to-`'static` extension; its API warns against entry from a Rayon worker.
Those implementation choices do not fit our embedding contract. Admission that
leaves work unsubmitted is preferable to parking all borrowed workers on permits.

### D. Reduce allocation and repeated path materialization

fclones [Path][fc-path] stores a component plus `Arc` parent; scan collection is
thread-local instead of a single locked output vector. Hash reads reuse a
thread-local buffer. Full paths are materialized when needed by filesystem APIs.

We already have [compact native names](/tree/observe/src/names.rs), retained parent
handles, raw-buffer reuse, and one immutable selected body per lane. However,
`AcquisitionCell::listed` immediately constructs a full `PathBuf`; `listed`,
`union`, `admit` and `choice` promote/copy names through several representations.
Comparator dispatch constructs relative and two absolute paths even for stat
predicates. The contextual path allocates temporary zipped vectors between
several indexed passes. Packed enumeration alone does not eliminate this churn.

**Candidate:** retain parent/name coordinates through immediate acquisition,
borrow name-table slots within a batch, and promote owned names only where the
frontier, selected body or caller really needs independent ownership. Avoid
pinning a huge table because one child survives. Public full-path access and
pure policy semantics need deliberate treatment, not arbitrary removal.

This has concrete prior motivation: the [0.2→0.7 allocation receipt](/design/performance/selection0.sol61x.md)
measured zero-allocation decision clones but **2,345→4,699** transient allocation
events in its tiny N2 group. That is historical evidence of the tradeoff, not
a current 0.11 measurement or proof of today's dominant wall-time cost.

### E. Hardware-aware policy, with override and uncertainty

The inspected fclones defaults are SSD **4 × CPUs** for both hash pools, HDD
**1/1**, and unknown **4 × CPUs / 1**. Its README still says HDD 8/1 and unknown
4/1; use [the actual code][fc-device] when learning from it. Scanning uses the
main pool, not these hashing pools. Mount-based classification is a heuristic;
stacked, remote and multi-device filesystems need special care.

On non-SSD classifications it attempts [first-extent location lookup][fc-location]
to improve read ordering. That location is a **scheduling hint**, not full extent
coverage or an equality certificate. It cannot implement our proposed FIEMAP
layout check. On our warm Btrfs/NVMe metadata workload, adding FIEMAP just to order
work would introduce new opens/ioctls with no demonstrated benefit.

Recommendation: measure worker/admission settings by operation and topology;
allow consumers to choose a profile. Do not transplant their pool counts into
our shared-pool library or assume CPU count is the storage queue-depth optimum.

### F. Cache according to reuse value and predicate

The fclones [persistent cache][fc-cache] keys file ID plus chunk offset/length,
with hash algorithm/transform in the database namespace, and validates length
and **millisecond-truncated** mtime. Cache hits still require metadata. This is
a pragmatic way to avoid repeated content reads, with a weaker freshness test
than our exact available stat timestamp. Reusing that cache design for a
metadata-only comparison would mostly cache the cheap calculation after paying
for its expensive inputs.

Our [SourceSession](/tree/inspect/src/source.rs) reuses successful observations
within a caller-promised stable generation. Default idle retention is 32 batches /
8 MiB charged capacity; active leases are separate. For one source and N equal
targets, sharing can reduce symmetric entry acquisition from roughly **2N to
N+1**, before routes and policy work. That approaches a 2× acquisition reduction,
not an N× whole-operation speedup. The win can be outweighed by serial scheduling
or extra representations.

Likewise, fclones' [read advice][fc-advice] suits content scans: `O_NOATIME` with
fallback, random/sequential advice, and conditional cache eviction. Actual
drop-behind is conditional on low free memory and leaves the first 256 KiB.
Our normal comparator does not read payload bytes. Aggressive cache eviction
would undermine repeated warm workspace use; consider advice only when adding
a real large-content-read path and measure subsequent consumer work too.

## 3. Bounded scheduling probe

The [evidence bundle](/perf/results/fclones/README.md) preserves the Rust source,
manifest, lock, all raw samples and conditions. One Standard-backend release
binary compared current APIs on owned trees with 4,096 empty files each:
one flat directory versus 256 child directories of 16 files. There were N1/N4
distinct targets, eight interleaved rounds per control after warmups, one borrowed
P4 pool and J4/K256 for the paired frontier. **128/128 samples passed** full clean
summary parity and expected directory counts. Setup and summary assertions were
outside timing; runtime construction/bind/exhaustion were inside.

Median milliseconds (n=8; ranges and every observation in the bundle):

| Shape / targets | Independent serial pairs | Independent frontier pairs, P4 | Coordinated serial | Coordinated P4 |
| --- | ---: | ---: | ---: | ---: |
| Flat / 1 | 25.6 | 25.1 | 23.4 | 18.1 |
| Flat / 4 | 83.0 | 102.7 | 74.7 | 44.6 |
| Sharded / 1 | 31.2 | 13.9 | 38.1 | 35.1 |
| Sharded / 4 | 133.8 | 61.4 | 106.4 | 106.2 |

Interpretation:

- A directory-only frontier cannot subdivide the flat job. The coordinated inner
  map can, and has source-sharing benefit at N4.
- Small children expose the complementary problem: paired frontier jobs overlap,
  while coordinated leaf batches stay under the 64-name cutoff. The sharded root
  is wide and can still parallelize; there is no claim of zero parallel work.
- Source sharing and parallelism are both valuable; neither current execution
  shape dominates. The proposed hybrid should address both, not throw sharing
  away because a small-directory case prefers independent walks.

This is a warm metadata/API experiment on a nonisolated Ryzen 5800X Btrfs/NVMe
host. Tail variance is material (for example, sharded N4 frontier spans
48.6–179.4 ms). It uses full-visitor compatibility policy, not JW's contextual
policy, and does not measure CPU, RSS, syscalls, occupancy or actual source counts.
It isolates a useful *workload distinction*, not every cost within these APIs.
No fclones executable was run and no production default was changed.

## 4. Ranked next actions

| Rank | Experiment | Expected information / decision |
| --- | --- | --- |
| 1 | Extend the completed paired/coordinated topology probe to actual contextual policy and a representative read-only payload | Verify that the observed crossover remains relevant before selecting consumer defaults |
| 2 | Bounded source-name-major assessment within wide groups; independent admitted groups for narrow trees | Test whether shared source acquisition and good pool occupancy can coexist; retain ordered outputs, errors, callbacks and checkpoint semantics |
| 3 | Measure allocator work at listing→union→selection boundaries; prototype lazy coordinate paths and fewer transient vectors | Determine whether richer representations dominate warm-cache work; preserve the shared persisted selection model |
| 4 | Count declared exact-lookup work and native-dirent routing demand separately | Avoid optimizing a later parallel stage while serial stat/route work dominates; retain no-listing exact lookup |
| 5 | For optional stronger checks, cheap rejection→lazy source evidence→bounded counterpart evidence | Measure survivor fraction, bytes/extents read and source reuse; stat-only execution must pay no new probing cost |
| 6 | Device/locality/advice tuning on workloads that actually perform substantial reads | Adopt only where saved I/O exceeds probe/sort/advice overhead |

The owned metadata fixture has supplied the first scheduling discriminator; next
use a read-only representative payload and actual consumer policy. Fixtures cannot
stand in for current JW timing. The [existing harness](/perf/README.md) already
has topology controls and interleaved backend comparisons. Separate uninstrumented
wall/CPU samples from phase counters, allocator measurement and syscall traces.
Report result parity, first useful publication, source acquisitions, route checks,
worker occupancy and memory with their actual scopes. The
[occupancy proposal](/design/performance/pool-occupancy0-syn0.glm53max.md) is relevant
design, not evidence that those expanded metrics are already available.

## 5. How the example application affects the lesson

JW's ordinary path carries inherited Search/SelectedMirror policy and uses the
coordinated runtime. Its tracked path shares a `SourceSession`, but
`ListedPhase::install` passes one receiver to `reconcile_listed` per call. These
are different sharing/scheduling opportunities. Test both if the goal becomes
full reseed acceleration; do not infer one from the other.

The [consumer account](/doc/consumer/jj-waltz.md) remains the native home for those
obligations. The historical warm payload [reassessment](/design/performance/reassessment0.sol61x.md)
supports preserving checks and sharing a caller pool in its older pair-based
case; it cannot establish current coordinated throughput. It also records
hundreds of seconds spent on full fixture verification around subsecond API
samples. Use small discriminating probes first, then one appropriately scoped
representative test: improve the cost of learning along with the library.

## 6. Assessment boundary

This selects a performance investigation order. It does not make fclones our
comparison contract or authorize a dedupe effect. The most promising transfer
is **bounded scheduling across useful work, plus cheaper temporary data**, built
around source sharing and current ordered/continuable results. Stronger equality
checks have their own active design and should use the same acquisition owners.

[fc-walk]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/walk.rs#L343-L419
[fc-group-stages]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/group.rs#L994-L1256
[fc-rehash]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/group.rs#L553-L742
[fc-device]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/device.rs#L15-L120
[fc-path]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/path.rs#L32-L42
[fc-location]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/file.rs#L427-L438
[fc-cache]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/cache.rs#L18-L165
[fc-advice]: https://github.com/pkolaczk/fclones/blob/a74f90d293e05856d19a4c0ac2b29b46ef16cf23/fclones/src/hasher.rs#L464-L601
