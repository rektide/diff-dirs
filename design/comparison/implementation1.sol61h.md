---
type: ImplementationReceipt
title: Selected comparison recipes — core implementation and verification
description: Completed finite ordinary/declared comparison stages, bounded call-local source evidence, real Btrfs capability checks, diagnostics and v5 continuation transport.
resource: /design/comparison/implementation1.sol61h.md
status: implemented-pending-independent-review
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e5009bd83ffehhoGoyVjYkbBmu"
    title: Replacement Sol high completes the cancelled implementer's preserved scaffold, verifies real and instrumented observations, and prepares the independent review handoff
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Commissioned behavior, accepted refinements and ownership boundaries
  - resource: /design/comparison/implementation0.sol61h.md
    title: Predecessor's approved concrete design, retained with its original authorship
  - resource: /tree/inspect/comparison.md
    title: Maintained public recipe, capability, lifetime and diagnostic contract
  - resource: /tree/inspect/src/recipe_acquire.rs
    title: Implemented finite acquisition and bounded call-local source scratch
  - resource: /tree/inspect/src/recipe_tests.rs
    title: Production-path content/layout, source sharing, masking, stability and capability regressions
  - resource: /tree/inspect/src/declared.rs
    title: Guard-before-heavy exact inspection and disabled-backend tests
  - resource: /tree/observe/src/layout.rs
    title: Linux UAPI binding and pure normalization/encoding tests
  - resource: /transfer/sync/src/coordinated/tests.rs
    title: Actual resumed refresh rejects changed per-entry recipe with unchanged comparison result and identities
  - resource: /examples/reconcile/src/transport.rs
    title: Actual v5 recipe transport, strict required nullable field and profile decoding tests
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Separately owned benchmark/fixture commission, not implemented or measured by this core session
verification:
  method: Counted/faulted real-file acquisition, canonical pure layout cases, live same-mount cross-subvolume Btrfs fixtures, nextest, strict Clippy, Rustdoc, doctests and explicit owned-file formatting/document checks
  scope: Core and standalone receiving examples; no performance campaign, separate-mount live test, cross-platform runtime validation or independent-review claim
---

# Outcome and checkpoints

The core implementation is ready for the parent's commissioned **fresh Sol high
review**, not self-certified acceptance. No additional agent was delegated by this
session. Parent Astra owns the design index, ticket notes, final integration and
the receiving jj-waltz adoption. The concurrent Sol xhigh owns fixture/benchmark
implementation; its files were neither edited nor committed here.

- `9e702d6e` preserves the cancelled predecessor's intentional partial production
  scaffold before this session's substantive integration.
- `ef8c5bc3` implements recipe/semantic integration, physical readers, fixed ordinary
  and declared stages, bounded source scratch, coordinated 0.12 pins and v5 transport.
- The following verification/refinement checkpoint adds real Btrfs binding evidence,
  terminal-preservation hardening, exact transport/refresh regressions, diagnostic
  work counters and maintained documentation. History is not squashed.

The predecessor's [implementation0](implementation0.sol61h.md) remains its own
authored decision record. This receipt reports the replacement session's work.

## Implemented behavior

`ComparisonRecipe` is immutable data. `RecipeComparator` supplies a whole-run
default; ordinary `ShapeChoice::set_comparison` and declared
`comparison_recipe(context, candidate)` select contextual per-entry recipes early.
Sample coverage is a validated nonzero `u64`, with convenience presets. The static
order is cheap size/selected mtime/mode, layout sample/full, content sample/full.
No registry, request-more loop, tree-wide grouping, dedupe or content effect exists.

Both sampled modes use XXH64 seed zero followed by complete XXH3-128 seed zero.
Both states receive the prefix. Target continuation never rereads that prefix;
source continuation survives a mismatch within the fixed idle budget and can be
resumed by a full-only peer. Eviction explicitly causes a complete reread; digest
acceptance never hashes just the suffix. Full content digests share across sample
profiles, while distinct source sample coverage may require a new sample pass.

The layout short encoder finishes at a logical sample EOF; the full encoder's
pending canonical run and raw cursor tail remain unfinalized until actual EOF.
Direct maps and hash encoding share clipping, holes and coalescing rules. Unknown
or unsupported mapping evidence never produces successful partial equality.

Omitted, preserved, incompatible and cheap-rejected entries do no new content or
FIEMAP work. Terminal preservation also blocks subsequent shape-time setters and
requests; a names-preserved leaf root cannot reopen comparison. Declared guards
and expectations precede heavy work, and exact names remain lookup-only.
LegacyFull still requires StatKey and rejects recipe overrides without enabling
the new staged backend or changing its old per-name error schedule.

All new I/O uses actual `AcquisitionCell` paths. Source digests/errors and bounded
idle readers/maps/hashers end with the joined call, never entering SuccessfulCell
or SourceSession retention. Prepared facts retain only lane-local compact reached
observations through enrichment. Saved selections contain recipe meaning and
Comparison, not live objects, digest witnesses or physical extent maps.

## Real backend verification

On this Linux 7.1.0-debplus.1 Btrfs host, the explicit live test passed with source
and target in different subvolumes of one live mount. Retained LayoutBindings
asserted different subvolume IDs and equal checked address domains. Sampled/full
hashes and direct maps agreed: reflinks and all-hole files were equal, independent
allocations differed, and actual inline and zstd-compressed mappings were unsupported.
This verifies GET_SUBVOL_INFO on opened regular descriptors, not just its existence
in a header. Full sampled and unsampled source layout digests matched.

A bounded C probe against installed Linux headers independently reported:

```text
fs_info=1024 subvol_info=504 timespec=16 fiemap=32 extent=56
FS_INFO=8400941f SUBVOL_INFO=81f8943c FIEMAP=c020660b UNIQUE=4000
```

The Rust ABI assertions agree. The backend checks unique mount ID, Btrfs type,
filesystem identity and subvolume/inode binding before comparing addresses. It
uses explicit FIEMAP SYNC, 256-record pages and a 4096-page bound. Direct maps cap
normalized runs at 4096. Separate-mount rejection, unsupported flags, overflow,
no-progress and limit exhaustion have instrumented/pure tests; a privileged live
separate-mount fixture was **not** run.

The first live fixture exposed a teardown asymmetry: subvolume creation succeeded
but the deletion ioctl was denied. All test assertions had completed before that
cleanup failure. The test now creates only ordinary children beneath explicitly
supplied existing roots. The initial owned files and empty subvolumes were removed
successfully with ordinary unlink/rmdir, with no escalation or leftover subvolumes.

## Regression and verification results

Focused coverage includes 16/32 KiB early/late/equal/short/empty/sparse contents,
one-shot complete XXH3 agreement, short-read handling, exact controls, compact
fact masking/enrichment, physical staging paths, source-to-many mixed recipes,
bounded eviction rereads, full-only continuation reuse, no cross-call evidence,
source error sharing and stat-lane isolation. Parallel wide lanes preserve their
own contextual stat/content choices. Pure layouts cover segmentation, artificial
sample boundaries, holes/EOF, flags, overflow, pagination/progress and limits.

Continuation tests change a saved 16 KiB recipe to 32 KiB while keeping the same
policy/comparator IDs and final comparison. Actual resumed refresh refuses it
before effects. The actual standalone codec preserves recipe identity, rejects
unknown profile tags and requires the nullable per-entry field. SyncParts and
the reconcile transport are v5; comparison Parts remains v3.

Recorded successful checks:

- Workspace all features: **389 passed**, excluding the pre-existing retirement
  test described below. Its live Btrfs test normally reports an opt-in skip;
  the separate explicit live run above is the positive backend evidence.
- Standalone reconcile: **21 passed**; cursor: **12 passed**; walk: **11 passed**.
- Default workspace: **343 passed**, with the same retirement-only exclusion.
- Six provider crates with `--no-default-features`: **280 passed**, including
  both ordinary and declared disabled-backend recipes.
- Strict all-feature and no-default-feature workspace Clippy,
  `RUSTDOCFLAGS='-D warnings'` Rustdoc and **16** all-feature doctests passed.
- Explicit owned-source Rustfmt checks and eight Markdown/OKF documents passed
  link, anchor, structure and session-provenance checks.

Two out-of-scope broad-harness limitations were observed without deleting or
changing unrelated work:

1. An unfiltered workspace run fails
   `perf/runner/tests/retirement.rs` because tracked
   `perf/extent-same-bench/summarize.py` already exists. The passing workspace
   command excludes only binary `retirement`; it is not claimed as a full green
   unfiltered run.
2. `--workspace --no-default-features` also disables the operation instrument's
   `checks` feature, while its existing scenarios test still requests checked
   controls. Feature-disabled backend verification therefore targets the six
   core provider crates directly, rather than claiming that instrument supports
   its deliberately unavailable controls.

One parallel invocation also encountered the existing runner's cooperative-host-lock
timeout while separate workspace test suites overlapped. A subsequent isolated
all-feature run with four test threads passed all 389 selected tests.

No speedup is claimed, and no new comparison performance campaign was run (existing
performance-harness routine regression tests did execute). Source/target bytes
and stage suppression have exact counter assertions; those are correctness and
work-accounting results, not timing comparisons.

## Benchmark and receiving handoff

Production entrypoints are the existing `inspect_group` and
`inspect_declared_group` with RecipeComparator/per-entry callbacks. Public recipe
constructors and accessors are always available; enable `file-comparison` to run
the heavy backend. The natural pure layout seams are observation's `LayoutCursor`,
`LayoutEncoder`, `LayoutRun`, `RawExtent` and `LayoutPage`. Do not duplicate these
algorithms in a benchmark candidate. A raw-byte oracle can remain independent.

`measure/phases` publishes `CLASS_TABLE = diff-dirs.phases-v2`, `WORK_COUNTERS`,
`WorkCounter` and `PhaseSnapshot::work_count`; inspection/facade also re-export
PhaseWorkCounter and PHASE_WORK_COUNTERS. Counters include actual content bytes,
read attempts, FIEMAP pages/SYNC attempts, source hits/rereads, exact/map passes,
sample rejections/full reaches and charged idle scratch/descriptor peaks. Pure
comparison spans do not include all hash-update CPU work. Whole-API timing and
Criterion kernels must retain that distinction. Idle peaks are not total RSS/FD
high-water measurements.

Provider packages and exact internal/standalone pins are coordinated at 0.12.0,
with workspace and three standalone locks updated. After independent review the
parent can adopt the provider revision in jj-waltz and join benchmark workspace membership.
No push, squash, ticket edit, design-index edit or receiving-repository change
was made by this session.
