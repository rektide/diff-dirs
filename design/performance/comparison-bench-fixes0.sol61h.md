---
type: ImplementationReceipt
title: Corrections to comparison benchmark truth and retained evidence
description: Separately checkpointed corrections commissioned after the independent Criterion/native benchmark review, with bounded correctness verification and unchanged historical measurement artifacts.
resource: /design/performance/comparison-bench-fixes0.sol61h.md
status: corrections-in-progress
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
verification:
  method: Focused regressions, bounded Criterion correctness smoke and affected strict checks; subsequent stages recorded below
  scope: No algorithm changes or new performance campaigns; existing immutable measurement roots remain read-only
---

# Commission and correction boundary

Parent accepted all three findings in the
[independent review](comparison-bench-review0.sol61h.md). Each correction is a
separate checkpoint with its reason and intended delta. The original measured
source remains `3357d76105797be6702fa8e7b339bd9d4ce19e84`; neither its
[receipt](comparison-bench0.sol61xh.md) nor its saved artifacts are relabelled.

## Finding 1 — semantic Criterion selection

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

## Remaining corrections

Findings 2 (final-name proof) and 3 (retained reports) are commissioned next, not
claimed complete by this checkpoint.
