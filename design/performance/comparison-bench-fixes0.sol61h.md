---
type: ImplementationReceipt
title: Corrections to comparison benchmark truth and retained evidence
description: Separately checkpointed corrections commissioned after the independent Criterion/native benchmark review, with bounded correctness verification and unchanged historical measurement artifacts.
resource: /design/performance/comparison-bench-fixes0.sol61h.md
status: implemented-and-verified-pending-parent-acceptance
generated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e4f756365ffezqRQBSV8YBoKjQ"
    title: Independent reviewer implements parent-accepted findings in separate checkpoints and verifies historical evidence read-only
  - resource: /design/performance/comparison-bench-review0.sol61h.md
    title: Preserved independent review and the three accepted P2 findings
  - resource: /design/performance/comparison-bench0.sol61xh.md
    title: Original measured source and self-verification receipt, preserved rather than rewritten
  - resource: /perf/comparison/src/cases.rs
    title: Realized semantic Criterion case selection and promised-result validation
  - resource: /perf/fixture/src/layout/mod.rs
    title: Exhaustive global binding versus ordered mapping failure classification using existing reason codes
  - resource: /perf/fixture/src/layout/reference.rs
    title: Global proof failures invalidate equality and support regardless acquired logical coverage
  - resource: /perf/comparison/src/report.rs
    title: Typed retained manifest binding, regenerated schedules, raw child identity and independent historical layout certification
  - resource: /perf/comparison/src/sample.rs
    title: Shared live and retained observation identity, shape, resource and diagnostic validation
  - resource: /perf/comparison/src/inspect.rs
    title: Untimed no-filesystem declaration/selection reconstruction from retained coordinates
  - resource: /perf/comparison/tests/report.rs
    title: Self-contained positive and contradictory saved-record parser fixtures with deliberately nonexistent historical fixture paths
  - resource: /.test-agent/comparison-bench-review/revalidated-reports.json
    title: Read-only regeneration of all five original final campaigns, with parsed reports identical to the original saved reports
verification:
  method: Focused real and synthetic regressions, bounded Criterion correctness smoke, original-report read-only revalidation and affected strict checks
  scope: No algorithm changes or new performance campaigns; existing immutable measurement roots remain read-only
---

# Commission and correction boundary

Parent accepted all three findings in the
[independent review](comparison-bench-review0.sol61h.md). Each correction is a
separate checkpoint with its reason and intended delta. The original measured
source remains `3357d76105797be6702fa8e7b339bd9d4ce19e84`; neither its
[receipt](comparison-bench0.sol61xh.md) nor its saved artifacts are relabelled.

## Finding 1 — semantic Criterion selection

Checkpoint: `615e7049`.

The former source-size/first-destination heuristic could label a resized file
`equal-long`, while correctly validating a Different verdict. New untimed case
selection requires realized exact equality, compatible regular kinds/sizes and
paired routes for threshold/equal cases. Mutation cases require the actual unequal,
preserved-length XOR class and its intended early/middle/late offset. A production
result must now satisfy the promised semantic verdict as well as the oracle.
`CRITERION_CASES` emits actual coordinates, lengths, class/offset and expected
verdict; missing cases are explicit skips. No comparison algorithm is copied.

Verification:

- Focused real-fixture regression passes for tiny seed 4 with only dense `d3`,
  plus the original clean-first seed 1701 control. It exercises production sampled
  inspection for every selected case, rejects deliberately wrong verdicts and
  checks explicit missing-class skips for a clean-only selection.
- Feature-off Criterion `--test`: **57 cases pass** on private dense/4; three
  unavailable equal threshold cases skip explicitly. Corrected equal-long is
  `d3/.../f0000000025nlqcib`, **83,507 equal bytes**, not the former resized file.
- Feature-off Criterion `--test`: **73 cases pass** on the original clean-first
  tiny/1701 fixture, with all eleven semantic warm-file cases and no skips.
- Strict comparison all-target Clippy passes; package formatting applied. Logs
  remain private under `.test-agent/comparison-bench-review/criterion-fixed-*.log`.

These are correctness smoke runs, not new calibrated measurements. The original
clean-first measured case was already truly equal; no historical timing claim is
invalidated by changing selection for custom fixtures.

## Finding 2 — global binding failures cannot certify a map

Checkpoint: `c189adba`.

Audited every backend terminal assignment: platform/filesystem/admission identity,
initial/final descriptor probes, observed changes and final pathname mount proofs
are global; FIEMAP rejection/geometry/progress/page/extent limits are ordered map
stops. An exhaustive method on the existing `Reason` enum encodes this distinction.
The reference rejects global terminal failures before considering any interval,
including complete-page evidence with equal descriptor stamps. No saved schema,
new inferred after-binding stamp, migration or compatibility shim is introduced.

Focused layout nextest: **11 passed** (nine unrelated fixture tests filtered out),
including the new all-global-reasons/full-and-prefix/both-sides reference, coverage
and stable-start regression. Positive controls retain matching-prefix follow-up
and valid early mismatch before map limits or an encoded suffix. Existing raw UAPI,
same-mounted cross-subvolume, real reflink/CoW/hole/error tests pass. Real new layout
capture: 337/474 supported, 137 encoded/flag-unsupported; HolePunch has an explicit
unsupported-realization skip, not fabricated positive coverage. These are new
correctness-test roots, not altered historical measurement fixtures.

## Finding 3 — bound retained records, not trusted certificate booleans

The report now uses the same typed root manifest/completion that native campaigns
write, without changing the saved schema. It binds the canonical matrix, resolved
cell/control definitions, measurement, regime, Ready/plan/realization, resources,
source mode and seed. Expected positive single repetitions or seeded mirrored
blocks are regenerated; empty/duplicate/missing chronology cannot redefine the
commission. Cell and overall success are derived from attempts and final checks,
and contradictory completion flags are rejected.

Successful rows must match original one-line child stdout, process/run records,
preserved executable hashes and shared live observation identity, coordinate,
resource and diagnostic validation. Bound realization metadata reconstructs exact
namespace/shape/declaration/selection identities without accessing current fixture
paths. This preparation remains outside native API timing.

Layout admissibility is recomputed from the actual retained independent parent and
child before/after inventories, initial starts, object/domain bindings and selected
coordinates. Enter/leave intervals are checked as well as each observation's own
stability. Supported metadata/layout predicates are independently reassessed; an
Equal row contradicted by an unsupported map is rejected. Forging both certificate
booleans or even a child stability summary is insufficient. Missing evidence is
rejected, never repaired or fabricated.

Historical exact content and literal-link targets are not recoverable from metadata
alone. Their verdicts stay bound to the original independently validated raw child
records; the new reader does not claim to reacquire old bytes or authenticate an
arbitrary wholesale forgery. No mutable fixture filesystem is used for reporting.

The self-contained parser regression includes the four original variants (empty
cell, failed row with stale success, wrong regime, false layout certificate), plus
forged stability, missing independent evidence, wrong source mode/seed/completed
cells, duplicate chronology and false Equal layout predicates. Positive controls
cover certified/uncertified maps, single-control no-ratio reports and a consistent
failed campaign returning `passed: false`. Test historical paths do not exist.

### Original final evidence revalidated, not rerun

Using the corrected feature-off reader against the original immutable roots:

| Original final campaign | Attempts | Ratios | Excluded ratios | Result |
| --- | ---: | ---: | ---: | --- |
| Content | 38 | 30 | 0 | passed, report unchanged |
| Layout | 34 | 20 | 6 | passed, report unchanged |
| Diagnostic work | 20 | 0 | 16 | passed, report unchanged |
| Mixed | 22 | 6 | 6 | passed, report unchanged |
| Tiny | 22 | 6 | 6 | passed, report unchanged |

All five regenerated parsed JSON reports are **identical** to their original saved
reports. This revalidates the retained **136 attempts**, not 136 newly executed
attempts. Original roots, reports and measured-source labels were not rewritten.
New report outputs and the comparison table are private to
`.test-agent/comparison-bench-review/`.

### Checks and final assessment

Final comparison default and all-feature suites pass (**10 tests each**), including
the extended report regression and actual production adapter matrix. Strict
all-feature/all-target Clippy and warnings-as-errors Rustdoc pass for comparison
and fixture. Explicit formatting and owned Markdown/OKF checks are included in
this delivery. Final complete comparison-mode check logs are retained privately.

No production comparison algorithm, measured API scope, root dependency/lock,
core/measure code, shared runner, receiving work, index or ticket record was
changed. The only fixture change is reference failure classification plus equality
derivation for recomputed stability records. No new performance campaign or costly
calibration was commissioned or run. The known unrelated runner retirement test
and historical runner-guide scratch citation limits remain unchanged; this work
does not claim a full-workspace-green result.

**Reviewer assessment:** the three reproduced failures now have targeted corrections
and regressions, while original measured conclusions survive stricter read-only
validation. No remaining discrepancy is known within this review's benchmark and
reference-certification scope. Parent retains final acceptance; this implementation
receipt does not claim a second fresh independent review of its own corrections.
