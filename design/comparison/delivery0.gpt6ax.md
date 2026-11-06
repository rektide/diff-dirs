---
type: DeliveryAccount
title: Selected short/full comparisons and reproducible benchmark delivery
description: Parent acceptance of the implemented comparison epic, independently reviewed core and benchmark corrections, seeded reflink fixtures and measured tradeoffs.
resource: /design/comparison/delivery0.gpt6ax.md
status: accepted-provider-and-benchmarks
generated: { by: "model:openai/gpt-6-astra#xhigh", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e5021d885ffeDzmu0E0iJllvDi"
    title: Human commissions early static comparison selection, short/full xxHash checks, Astra benchmark design and Sol implementation/review; parent integrates accepted corrections and evidence
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Code-grounded parent commission and early implementation decisions
  - resource: /design/comparison/implementation1.sol61h.md
    title: Core implementation, actual Btrfs evidence and initial verification boundaries
  - resource: /design/comparison/review0.sol61h.md
    title: Independent core review and reproduced EOF and terminal-evidence defects
  - resource: /design/comparison/review-fixes0.sol61h.md
    title: Separately committed, verified core corrections
  - resource: /tree/inspect/comparison.md
    title: Maintained implemented recipe, capability and lifetime contract
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Parent-approved Astra-high Criterion, native campaign and deterministic fixture design
  - resource: /design/performance/fixture0.sol61xh.md
    title: Implemented seeded fixture generator and timestamp correction
  - resource: /design/performance/fixture-review0.sol61h.md
    title: Independent fixture review
  - resource: /design/performance/layout-oracle0.sol61xh.md
    title: Independent raw layout reference, actual capabilities and stable-start evidence
  - resource: /design/performance/comparison-bench0.sol61xh.md
    title: Sol-xhigh native/Criterion implementation and immutable 136-attempt measurements
  - resource: /design/performance/comparison-bench-review0.sol61h.md
    title: Independent benchmark case, reference-certification and retained-report review
  - resource: /design/performance/comparison-bench-fixes0.sol61h.md
    title: Verified separate corrections and unchanged read-only historical report regeneration
  - resource: /perf/comparison/README.md
    title: Runnable Criterion and native sample/build/campaign/report commands
  - resource: /perf/fixture/README.md
    title: Runnable generator, deterministic mutation and required-reflink contracts
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/comparison-provider0.sol61h.md"
    title: Verified receiving pins, SyncParts v5, test adaptation and accepted-provider checks
verification:
  method: Parent code and receipt inspection, independent Sol-high reviews, delegated implementation/regression evidence and explicit documentation checks
  scope: Accepted provider and benchmark scope through 82ceef8d and verified jj-waltz receiving integration through e0ede549; reported checks are attributed to their receipts, not rerun by the parent
---

# Accepted delivery

`diffdir-tree-comparison-opt` and its FIEMAP, extent-sample and file-prefix children
are implemented. Parent accepts the **provider 0.12** core corrected at `c2af1055`
and the fixture/benchmark delivery corrected through `82ceef8d`.

The user selected the central architecture: decide early **which comparisons run**,
then execute them in a fixed order. The [maintained API guide](/tree/inspect/comparison.md)
owns the delivered contract; the original [brief](implementation-brief0.gpt6ax.md)
preserves the commission and code map.

## Capability and native owners

| Capability | Delivered owner and meaning |
| --- | --- |
| Early selection | Immutable `ComparisonRecipe`, comparator defaults and contextual per-entry selection in both ordinary and exact-name inspection. |
| Fixed stages | Cheap selected size/mtime/mode predicates, layout sample/full, then content sample/full; unselected and rejected stages perform no heavy acquisition. |
| Short/full hashes | XXH64 seed-zero samples followed only on matching samples by full XXH3-128 seed-zero. Full hashes include prefix and remainder. Content convenience prefixes are 16/32 KiB; logical sample sizes are configurable. |
| Separate answers | Stat heuristic, probabilistic content/layout hashes, exact bytes and direct normalized layouts remain distinct. Different layout does not imply different bytes. |
| Source reuse | Lazy call-local source evidence and bounded continuation/map scratch shared across eligible destinations; readers/maps/hashers do not enter saved decisions or the cross-call successful-source cache. |
| Layout acquisition | Checked same-live-mount Btrfs address domain, cross-subvolume object identity, bounded FIEMAP/SYNC, normalized holes/EOF and explicit unsupported representations. |
| Reproducible fixtures | `perf/fixture`: canonical seeded plans, depth/fanout/skew/payload controls, required reflinks, disjoint heterogeneous mutation profiles, independent exact logical/stat/link verification. |
| Independent reference | Raw FIEMAP interval oracle and external Ready-bound captures, with explicit supported/uncertified physical-start evidence. |
| Comparisons and measurement | `perf/comparison`: actual immediate/enumerated/declared production adapters, joined/separate sessions, Criterion and native `sample`, `build`, `campaign`, `report`. |

The default comparator remains size plus mtime. Hash/extent observation is explicitly
selected; the backend is feature-gated. The shipped generators support 20,000-file
depth-12 and 100,000-file depth-32 presets as well as smaller fixtures. Those large
presets were pure-planned; the acceptance campaign physically exercised bounded
depth-16, 256-source-file fixtures with N=1/2/8 and a heterogeneous low/high-change set.

## Independent review and corrections

Each review retained its findings; each correction was committed separately.

| Review | Reproduced finding | Correction |
| --- | --- | --- |
| Fixture `008d62c6` | Extreme replayed timestamp could panic during addition. | `0d3c6521`: checked planning/replay arithmetic and actual canonical-read regression. |
| Core `cddd517c` | Stat-zero virtual files could be falsely content-equal. | `a2415371`: bounded actual-EOF checks before full acceptance and source-digest reuse. |
| Core `cddd517c` | Some scheduled unsupported/unresolved results could not be reproduced from returned facts. | `c2af1055`: opaque recipe-bound terminal evidence through masks/enrichment, without inventing skipped observations. |
| Benchmark `38a3282b` | Criterion's equal-long label could select a mutated destination. | `615e7049`: realized semantic case selection and promised-verdict checks. |
| Benchmark `38a3282b` | Complete raw pages could conceal failed final-name binding. | `c189adba`: global binding failure precludes equality/support/stability while ordered mapping stops retain valid prefix semantics. |
| Benchmark `38a3282b` | Report regeneration trusted contradictory chronology/certificate declarations. | `82ceef8d`: typed manifest/schedule/completion binding, raw child checks and independent retained stability reassessment. |

The core and benchmark reviewers were subsequently authorized to implement their
findings. Their final checks are corrective self-verification after independent
review, not an additional independent review of their own fixes. Parent inspected
the corrected contracts and evidence before accepting these checkpoints.

## Verification and measured tradeoffs

Detailed commands and immutable provenance remain with the linked receipts.

- Corrected core: six provider crates **364 all-feature, 283 default, 283 disabled**
  tests; backend-without-diagnostics **82**, standalone reconcile **21**, doctests
  **16**, strict lint/docs/format checks. Independent normalization model: **400 seeds**.
- Final benchmark corrections: comparison **10 default and 10 all-feature** tests,
  **11 focused layout** tests, semantic Criterion smoke **57 dense/seed4** and
  **73 clean-first/1701** cases, strict checks.
- Immutable measured source `3357d761`: **136/136 native attempts**—116 timing,
  20 diagnostic—and 73 Criterion smoke cases. The corrected reader regenerates
  all five original final reports identically as parsed JSON. This is read-only
  revalidation of the original attempts, not a new campaign or rewritten evidence.

At N=8 on the homogeneous mostly-equal fixture, joined full-content comparison
returned **43.75% fewer bytes** than separate sessions. Sample16/32 saved only
about **1.15% / 1.59%** of joined bytes, increased reads, and usually increased
latency. Sampled layouts also issued more FIEMAP calls than full checks. These
results establish useful source reuse and a negative sampling case; they are not
a universal algorithm ranking or a reason to change the stat default.

Layout coverage was **1,620 supported / 2,304 regular objects**, with 684 explicit
unsupported representations. Unsupported-inclusive and diagnostic rows did not
enter equivalent-work timing ratios. API time, whole-command time, Criterion,
service spans and actual acquisition counters remain separately labeled.

## Using the delivery and remaining boundaries

Start with the [benchmark guide](/perf/comparison/README.md) and
[fixture guide](/perf/fixture/README.md). Criterion serves in-process kernel and
real-file inspector measurements; the native campaign runner supplies end-to-end
ordering, preserved builds, independent verification and reports. Hyperfine is
optional, not required.

Unavailable source/target byte splits, hash-fed byte counts and total live FD/scratch
peaks are explicit nulls; idle scratch peaks are not process high-water measurements.
Automatic cross-revision pairing is not implemented. The separate Btrfs checksum
research ticket remains open; this implementation does not claim filesystem
checksums for compressed logical bytes.

The pre-existing retirement test still rejects tracked
`perf/extent-same-bench/summarize.py`, and a historical runner-guide scratch citation
is absent. These are recorded exclusions, not a full-workspace-green claim.
Unrelated user work was preserved. jj-waltz's receiving pins and direct SyncParts
constructor are verified at `16f88b3b` plus test correction `e0ede549`: exact
provider 0.12 dependencies and SyncParts v5, with stat-only consumer behavior.
Affected all-target/all-feature typecheck, strict Clippy, formatting and **21 focused
native/streaming tests** passed without capability skips. The
[receiving receipt](file:///home/rektide/src/jj-waltz/design/coordinated-refill/comparison-provider0.sol61h.md)
records accepted provider `c2af1055`, prior real native refresh checks and the final
resolved test-initializer blocker. The [library-side consumer account](/doc/consumer/jj-waltz.md)
connects this uptake to its maintained integration history.
