---
type: ArchitectureDecisionRecord
title: "Who should pay for manifest authority?"
description: "Open decision on binding manifest queries to live groups, preserving preview and execution agreement, and bounding work on unrelated paths."
resource: /design/performance-safety/adr-manifest0.gpt63a.md
status: open
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-22" }
sources:
  - resource: "opencode://ses_d605f88f2ffeExK2yPAblYjQq7"
    title: "Commissioned manifest review, coordinator's equal-pairs witness, code analysis and standalone differential experiment."
  - resource: /design/performance-safety/README.md
    title: "Unrelated-work budgets and authority requirements."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    revision: 19e26b6a
    title: "G-N1 correction and the scope of the physical-input result."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Shared focus and the cost model for focused queries."
  - resource: /tree/inspect/src/observation.rs
    revision: 9344c7a3afdbdbd526b48c3cc7df7470a881332b
    title: "Predicate oracle, admission, masked kinds and live views."
  - resource: /tree/compare/src/walker.rs
    revision: 9344c7a3
    title: "Owned configuration and live lending boundary."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: 9344c7a3
    title: "Preview lowering, collapse selection and route obligations."
  - resource: /transfer/sync/src/listed/walker.rs
    revision: 9344c7a3
    title: "Exact union and separate owned target census."
  - resource: "https://github.com/rust-lang/rust/blob/0d885462f476c44cfe99dc52f7f32d10210c6d97/library/std/src/path.rs"
    title: "Read via installed rustdoc source: compare_components, Path and PathBuf Ord, and Path::starts_with."
verification:
  method: "Code review at 9344c7a3; standalone Rust predicate comparison and row counts on x86_64 Linux, rustc 1.102.0-nightly (0d885462f)."
  scope: "No product change, workspace suite or independent timing. Ownership design unimplemented."
---

# Who should pay for manifest authority?

**Open · recommend revising the implementation before accepting its focused-path cost.**
Keep the [G-N1 guarantee](../../transfer/sync/README.md#read-only-dry-run-lowering-selectionbuilderpreview):
preview must refuse the same narrowed directory replacement as execution.
Let the live group retain the question; answer it when a caller asks.
An equal-file reader should pay for finding its directory's input, **zero
subtree queries per entry**. A writer proposing to destroy a directory
should pay to prove authority over that directory.

## Where the work went

The [Wave 4 review](wave4-perf-review0.gem4nh.md) priced `2b44690e`.
The [later correction](wave4-decision0.gem4nh.md#post-review-correction-receipts)
skips plain `Physical`, but a physically listed directory **inside a manifest**
still takes the new pass. In the coordinator's `payload/` example, 2,048
equal pairs under an inherited open root with 2,048 unrelated overrides
require **4,196,352 map-row inspections** (2,048 × 2,049), before kind
evaluation. No new syscall or larger slot is needed to incur that cost.

At `9344c7a3`, count admitted **union slots**, not raw names or receiver
pairs. [Observation](../../tree/inspect/src/observation.rs) allocates slots
after admission. Lines 2787, 2923 and 3107 loop over an empty vector in
alternative branches; delete all three. The actual sweep at 3498 and the
route query at 4294 have different multipliers:

| Input / caller | Additional authority work today |
|---|---|
| `Manifest`, `M` directory rows, `U` slots | Nearest-map probes for every slot; up to `M` rows **per open slot** looking for a narrowing. Source-only adds, target-only, peers, omitted entries and speculative groups pay too. |
| `Focused` with `R` admitted `RouteOnly` names | Another scan from the beginning per route. Root plus `R` sorted children each declaring one endpoint costs `R(R+3)/2` row visits even if every route is paired. [Correspondence](../../examples/correspondence/src/lib.rs) builds this shape for read-only queries. This cost predates G-N1. |
| [`reconcile_listed`](../../transfer/sync/src/listed/walker.rs) | `build_manifest` emits **only Exact** rows. A child directory hits itself; an unmapped leaf misses then hits its parent. No open-subtree scan or route query. Still up to two unnecessary tree lookups per slot across the union. Listed `CollapseToLeaf` uses its own ownership checks and separate `TargetCensus` walks. |
| `DeclaredExact` / `TargetCensus` / plain `Physical` | First two pay a sweep to write a constant denial; last skips it. The k-way merge currently initializes `true` even for census, so simply deleting the sweep is unsafe. |

The sweep is serial ahead of within-group parallelism. Warm metadata
doesn't remove map work. [Prefetch](../../tree/compare/src/walker_prefetch.rs)
can pay on discarded groups. Conversely, a successful
[`SelectionBuilder::collapse`](../../transfer/sync/src/stream/policy.rs)
reads the slot bit, then [execution](../../transfer/sync/src/stream/mod.rs)
at 943–961 queries the map again per sealed collapse. A failed selection
never gets that far.

## Recommendation: bind once, query locally

1. **Inspect owns the input facts.** Move the manifest map into an immutable
   shared handle at construction (e.g. `Manifest(Arc<BTreeMap<…>>)` with a
   map-taking constructor). Give `ObservedGroup` one private source of
   answers: unrestricted, restricted, or that handle plus whether unmapped
   immediate children inherit `PhysicalSubtree`. Derive the latter during
   `for_directory`; today's `ResolvedDirectoryInput::Physical` erases the
   difference between shallow and inheritable. Use constants for non-manifest
   slot answers. Drop both eager bits and passes. For listed, consider
   building `DeclaredExact` directly from the same union to avoid even the
   handle; verify the listed contract separately.
2. **Keep the public lane predicates exact for every slot**, including
   `validate_lane` and custom readers. Resolve the lane index through
   `LiveLaneEntry.slot_idx` to the original `slot.rel`, not a rebased display
   path. Apply the route-role guard. No per-slot lock, allocation, cache
   fill or filesystem lookup. One allocation to wrap the moved map, then
   one reference-count increment/decrement per manifest group; detached observations can extend
   its lifetime. Count that retention and contention under fan-out.
3. **Sync owns the decisions.** Ask at `collapse` in the common preview/live
   builder, before enrichment, recording an operation or mutating. Preserve
   bounds, role and refusal ordering. Keep the execution backstop initially:
   a second *local* query per authorized collapse is defensible while
   `BoundAction` and sealed fields are crate-constructible. Remove only with
   an enforced single checked construction path. Retain the separate
   [physical preflight](../../transfer/sync/src/stream/scope.rs) for preserved
   descendants and policy checks; preview makes no such prediction.
4. **Use the existing route demand sites.** Mirror asks only for a missing
   or unrequested donor facing a target directory, or a donor directory
   facing an unrequested target. A requested child there requires refusal,
   not silent satisfaction. An absent target can instead mean lazy creation.
   Keep those distinctions lane-local: neither a warm donor cell nor another
   lane's target proves this lane requested either side.

Why own a handle? [`observe_group`](../../tree/inspect/src/observation.rs)
borrows input but returns an **owned** group. `group.lane_mut()` can feed
preview after the original input drops. [`Walker`](../../tree/compare/src/walker.rs)
owns both config and buffered results; storing a borrow into itself fails
that lifetime boundary. A split borrow at `GroupVisit` alone misses detached
preview and worker validation. Passing a second, freely selectable map to
preview would let a narrowed observation be paired with `Physical`. Bind
the original once. Keep [checkpoint identity](../../transfer/sync/src/stream/checkpoint.rs)
over the same ordered input values and masks; rebuild derived state on
resume. No handle identity or cache belongs in `PartsV7`.

### The query and its limit

For child `q`, start at `map.range::<Path, _>((Included(q), Unbounded))`
and stop at the first key failing `starts_with(q)`. Component-wise
[ordering](https://github.com/rust-lang/rust/blob/0d885462f476c44cfe99dc52f7f32d10210c6d97/library/std/src/path.rs#L1072-L1102)
makes this a contiguous interval, self first. Never use string prefix,
lossy conversion, a synthesized maximum suffix, or the preceding map row
as the nearest ancestor. Check this ordering assumption on supported
toolchains: a missed narrowing could authorize deletion.

| Row | Recursive authority | Requested descendants |
|---|---|---|
| Initial value | Parent's inheritance bit | Same bit |
| Explicit self | **Replace** with `mode == PhysicalSubtree` | **Replace** with `asks(mode)` |
| Each strict descendant | AND with `mode == PhysicalSubtree` | OR with `asks(mode)` |

`asks` means a nonempty `Exact`/`Focused` vector or any enumeration.
An empty override blocks collapse and cancels inherited request **at
self**, but a deeper request still counts. Stop each query independently
as soon as settled after checking for self. Standalone `DirectoryInput`
helpers lack the parent bit: retain nearest-ancestor resolution where
needed, and range-limit `DeclaredExact`'s public request helper too.

For `Q` actual child queries the added work is
`O(Q log(M+1) + Σ rows visited in their intervals)` plus path comparison
cost, with at most one outside stop per seek. Disjoint siblings share at
most `M` matching rows in one pass; repeated previews, lanes and nested
queries can revisit them. A range alone still buys `U` seeks and can be
quadratic across depth. In a standalone check, 256 nested explicit
`PhysicalSubtree` children took **32,896** matching rows for eager range
proofs; a paired directory walk needs **zero** collapse proofs.

I compared the table with both original predicates extracted from
`9344c7a3`: **2,621,440 answer pairs matched**. Eight states (absent,
empty/nonempty exact and focused, three enumerations) at each of `""`,
`a`, `a/x`, `a/x/y`, `a-`, `ab`; alternating extra non-UTF-8 child;
ten queries per map including `a/./x` and an unmapped descendant. This
checks the rule on Linux, not the proposed ownership change or wall time.

## Strongest contrary case and owner decision

**Keep the by-value API and eager exact answers.** A range repair plus
one parent-resolution step can skip whole uniform groups (no strict
descendant mapping), and computes once across many receivers. Detached
groups stay small even if their input was enormous. This is the strongest
low-risk patch if construction compatibility or retained bytes dominate.
It still prices exceptions on readers: add one override under a wide
directory to defeat the uniform shortcut. The simple range repair is
worth landing independently if the ownership decision waits.

- **After-kind filter:** cheap if only donor file/symlink × target directory
  candidates need an answer. Evaluate masked kinds on the *same* lane,
  never union presence or early hints. But returning false elsewhere changes
  the documented public predicate, invalid-choice errors can change, and
  parallel evaluation cannot casually mutate shared slots. It still charges
  readers with collisions. Choose only with an explicit narrower API.
- **Compile an index:** sorted subsets of narrowing keys and requesting
  keys each need only one lower-bound witness, plus inherited/self mode.
  Prefer this over a trie if repeated dense queries dominate. Budget the
  full build, retained keys or row IDs, invalidation and cold one-group
  latency. Don't build it per walk by default to answer zero questions.

**Owner choice:** authorize the manifest payload source change and measured
group retention, or require the compatible range repair first. I favor
the handle if these discriminators hold:

1. Sweep unrelated rows and admitted width independently, then put one
   exception under the observed directory. Count seeks and rows separately
   from directory resolution. Equal, peer, source-only, paired routes and
   listed runs should issue zero implicit subtree queries, including warm,
   parallel and discarded prefetch. Compare tiny-group CPU, peak live bytes,
   last-detached-group retention, and many lanes repeatedly querying one
   prefix. Switch to an index only if its build amortizes on actual demand.
2. Extend the [predicate controls](../../tree/inspect/src/observation_tests.rs)
   and [G-N1 and missing-route tests](../../transfer/sync/tests/streaming_sync.rs)
   with distinct lane admission masks, both preview entry points, detached
   input drop, resume, symlink donors, shallow vs inherited, and an empty
   override above a deeper request. Require preserved bytes and no planned
   collapse on denial, successful unrestricted replacement, no false route
   satisfaction, and zero extra side probes. Compare listed owned/obsolete
   and guarded census outcomes independently.
