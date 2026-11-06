---
type: Review
title: Independent review of comparison benchmark truth and retained evidence
description: Targeted Sol high review finds three reproduced correctness gaps in Criterion case selection, final-name layout certification and retained report validation, while preserving the independently verified native adapter and timing boundaries.
resource: /design/performance/comparison-bench-review0.sol61h.md
status: reviewed-with-corrections-required
generated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-06" }
sources:
  - resource: "opencode://ses_e4f756365ffezqRQBSV8YBoKjQ"
    title: Fresh independent Sol high benchmark review, bounded private correctness probes and correction recommendations
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Approved benchmark, independent-reference, timing and saved-evidence contracts
  - resource: /perf/comparison/README.md
    title: Maintained delivered scope and explicit exclusions
  - resource: /design/performance/comparison-bench0.sol61xh.md
    title: Implementer receipt and immutable measured source, trusted suite and campaign evidence
  - resource: /design/performance/fixture-review0.sol61h.md
    title: Prior independent fixture review, not repeated as a blanket audit here
  - resource: /perf/comparison/benches/comparison.rs
    title: Production kernel seams, warm-file case selection and Criterion setup boundaries
  - resource: /perf/comparison/src/inspect.rs
    title: Real inspection schedules, exact-name declarations, outcome collection and timer boundary
  - resource: /perf/comparison/src/oracle.rs
    title: Predicate-specific coordinates and source-first layout acquisition expectations
  - resource: /perf/comparison/src/sample.rs
    title: Live child identity validation and independent pre/post certification
  - resource: /perf/comparison/src/campaign.rs
    title: Same physical fixture, parent postchecks and poisoned launch suppression
  - resource: /perf/comparison/src/report.rs
    title: Reproduced retained report validation gaps
  - resource: /perf/comparison/src/build.rs
    title: Committed full archive and locked native build provenance
  - resource: /perf/comparison/build.rs
    title: Compile-time Criterion source and feature identity rather than mutable runtime checkout attribution
  - resource: /perf/fixture/src/layout/reference.rs
    title: Independent raw-page interval relation and terminal-proof handling
  - resource: /perf/fixture/src/layout/linux.rs
    title: Separate descriptor and final-name binding acquisitions
  - resource: /perf/fixture/src/layout/inventory.rs
    title: Supported-cohort and pre/post stable-start certification
  - resource: /.test-agent/comparison-bench-review/README.md
    title: Private bounded probe inventory; original measured artifacts and fixtures are not modified
verification:
  method: Source review, immutable revision comparison, synthetic reference probe, copied-record report probes and one private nondefault-fixture sample
  scope: Benchmark delivery through 77cfc25e and independent layout reference f6878830/09bd0566; no production edits, full-suite rerun, performance campaign or blanket core audit
---

# Result

**Three P2 corrections are required before accepting the benchmark integrity
contract.** No candidate algorithm or measured native timing discrepancy was
established. The findings concern a mislabeled Criterion case, a reference
capability failure admitted as supported equality, and report regeneration that
trusts inconsistent retained certificates/completion flags.

Reviewed measured source: `3357d76105797be6702fa8e7b339bd9d4ce19e84`.
Review-tip source: `77cfc25edd006527fa227b17c68fcc716d79233b`; its only code
difference in the reviewed benchmark/layout/runner paths is formatting in
`sample.rs`. Main implementation checkpoints also examined are
`8c09e6aa18b8c722ad40f658d6dea0dcd559a4b7` and
`eb0b12cec5ced21c48d39900b657a29b24d163d1`.
Independent reference checkpoints are
`f6878830fc5ce1951e4539617ec6e2824b8f2f86` and
`09bd0566b051cf2ecd818069501c7ecfde046042`.

This review joins the [implementation receipt](comparison-bench0.sol61xh.md),
not another review of the already corrected production comparison core. Earlier
fixture findings remain with the [fixture review](fixture-review0.sol61h.md).

## 1. P2 — `equal-long` can benchmark a cheap size rejection

**Location:** `perf/comparison/benches/comparison.rs:129–156,172–177`.

The long-equal case selects the first source file larger than 65,536 bytes and
unconditionally pairs it with `plan.destinations[0]`. Neither selection nor the
premeasurement assertion requires that destination to contain an equal compatible
file. `oracle::validate` only establishes that the candidate returned the correct
answer for the actual fixture, not that the answer is Equal as the label promises.
Threshold cases use the same unchecked first-destination rule.

**Reproduction:** a valid private tiny spec, seed **4**, with only the existing
tiny dense destination definition `d3`, produces:

- Selected source ID `f0000000007`, size **98,317** bytes, common-header payload.
- Destination mutation `d3-m0000000032`: `bytes-resize` to **98,316** bytes.
- Path `d0000000000mkm/d0000000001swablvm/d0000000002kyz/f0000000007prybkkpxwocmfpsv`.
- The exact realized oracle says `size_equal: false`, `bytes_equal: false`.
- An actual archived-binary sampled-16k declared-path sample succeeds with
  `validation.valid: true` and selected verdict **Different**. This is exactly the
  predicate assertion used by Criterion, but it does not exercise long equality
  or sampled full follow-up.

Probe selection and retained sample live in
`.test-agent/comparison-bench-review/criterion_cases.py`,
`criterion-case-result.json` and `criterion-equal-long-sample.json`. The generated
fixture is private to that directory, with **46/46 applied mutations**, no skips.
No Criterion calibration or performance campaign was needed.

**Fix direction:** select cases by the realized per-destination exact oracle,
kind/length and opaque-route visibility, not source size alone. Require Equal for
equal/threshold completion cases and the intended preserved-length inequality for
early/middle/late cases. Skip explicitly when a fixture cannot supply a requested
case. Emit the selected destination/path, sizes and expected relation alongside
Criterion identity records. Add a regression with a mutated first destination.

The final retained Criterion smoke used clean-first tiny/1701; its selected
equal-long path is actually equal. This finding does **not** retract that existing
smoke result, but its correctness does not generalize to supported custom fixtures.

## 2. P2 — failed final-name capability binding becomes full supported equality

**Location:** `perf/fixture/src/layout/linux.rs:350–355`;
`layout/reference.rs:204–216,300–313`; `layout/inventory.rs:172–179,407–417`.

After mapping and successful post-descriptor binding, the backend independently
checks the final pathname's unique mount ID. If that name probe returns a
capability error, it sets a terminal `UniqueMountId` Unsupported issue and returns
the observation. Both descriptor bindings and complete raw pages remain present.

`relation` rejects terminal issues immediately only for `ObservedChange`, or for
an offset-zero issue with **no pages**. Otherwise it stores the issue as the
proof's stop, but consults that stop only when logical coverage is incomplete.
Consequently complete pages can erase failure of the separate final-name proof.

**Reproduced synthetic result:** a complete one-page 4 KiB supported linear map,
equal before/after descriptor bindings, and terminal Unsupported `UniqueMountId`
at offset zero returns:

```text
failed final-name binding relation: Equal
coverage full supported: 1
failed final-name binding stability: Stability { stable_supported: ["source/file"], changed: {}, uncertified: {} }
```

This is a public-reference probe of an observation state the backend can construct,
not an induced kernel capability failure on the current host. Source and command:

```sh
cargo run --quiet --offline --manifest-path .test-agent/comparison-bench-review/Cargo.toml --target-dir .test-agent/comparison-bench-review/target
```

**Fix direction:** distinguish global binding/admission failures from ordered
mapping-acquisition stops. Any failed final-name identity proof must preclude Equal,
PrefixMatch and full supported/stable certification, even with complete pages.
Preserve the legitimate rule that a supported early mapping difference can precede
an unsupported suffix; do not fix this by indiscriminately rejecting every terminal
stop before examining an independently valid prefix. Add reference, coverage and
stability regressions for post-map capability failure.

The final homogeneous initial inventory contains **no terminal acquisition
issues**: 1,620 supported and 684 unsupported-flags objects out of 2,304, with no
I/O failures/unresolved/unacquired objects. No evidence connects this gap to those
existing measured starts; the finding is the incorrectly admitted failure state.

## 3. P2 — regenerated reports accept inconsistent completion and certification

**Location:** `perf/comparison/src/report.rs:65–77,92–137,147–165`.

The live campaign has materially stronger checks than `report`: it independently
checks outcomes and parent layout evidence. Retained regeneration does not bind
the cell schedule/definition to the root manifest or recompute completion status,
and only compares the duplicated child/pairing layout certificate booleans. It
never verifies that those booleans follow from the retained stability evidence.

Private copies of final metadata, processed with the actual archived timing binary,
reproduced all of these cases with **exit 0 and top-level `passed: true`**:

| Private variant | Change, leaving other declarations/evidence intact | Accepted result |
| --- | --- | --- |
| Empty cell | Set one cell's `campaign.blocks` to `[]` and its sample file empty; root still declares two blocks and original completed cells | Cell reports passed with **0 rows** |
| Failed retained row | Give one sample an error and clear its API time; preserve original successful summary/completion | Cell reports passed with **1 failed sample** |
| Wrong regime | Change child and duplicated pairing regimes to warm-repeat; root and cell remain preverified | All **30 content pairs** retained |
| False layout certificate | Set child and pairing `layout_certified` true; leave raw outcomes and actual stability inventories unchanged | Unsupported-inclusive `layout-union-n8` acquires **6 ratios**, originally excluded |

The unmodified copied control reports the expected 38 successful content rows.
Probe script/results are `.test-agent/comparison-bench-review/report_probe.py`
and `report-results.json`. Only private copies were changed; originals were not
relabelled, truncated or certified. This is an inconsistent-artifact validation
finding, not a claim that normal completed campaigns spontaneously emit these
contradictions or a demand for cryptographic authentication against arbitrary
wholesale forgery.

**Fix direction:** use a typed top-level manifest/completion record; bind exact cell
IDs, resolved controls, matrix identity, measurement, regime, fixture and seed to
each cell. Regenerate the expected positive single/mirrored chronology from the
declared block count and seed instead of accepting whatever order is retained.
Recompute success from attempt errors and final checks, rejecting contradictory
completion records. Revalidate child/parent layout certification from retained
selected coordinates and stable-supported evidence before admitting ratios.
Share the live identity/semantic validation logic where feasible, and add these
saved-record regressions. Do not require the current mutable fixture to recreate
historical evidence or silently repair inconsistent artifacts.

# Contracts that survived this targeted review

- Recipes resolve before measured acquisition and invoke the real production
  comparators. Criterion stat/layout kernels use public production seams; content
  is honestly named as a warm-file inspector, not a copied reader/hash kernel.
- `Prepared::new`, exact reference loading and pool/declaration preparation are
  outside API time. `run_with_inputs` times fresh sessions, root/runtime binding,
  actual traversal/acquisition and compact outcome consumption. No oracle body
  reads were found inside that timer. Criterion's outer overhead is documented.
- Ordinary enumeration and declared exact-name paths preserve structural opacity,
  actual NotAssessed and target-only NotRequested. The independent oracle compares
  every coordinate/kind/selected/verdict, not just totals. Tests execute real
  comparisons across aliases, scopes, source modes and compounds.
- Joined versus separate sessions genuinely selects one versus N core sessions;
  source diagnostics are collected once per session, not multiplied by lanes.
  Available production counters are used, while unavailable splits and live peaks
  are explicitly null. Idle peaks, RSS, API time and whole-child time stay distinct.
- Full layout expectations check source then target self-support before pairwise
  relation; sampled prefix difference and full unsupported suffix are intentionally
  different coverage. Except for finding 2, the independent interval reference
  checks EOF, holes, supported flags, page geometry/progress and live address domain
  without calling production normalization/comparison code.
- Native attempts use the same physical fixture, independent exact pre/post checks
  and parent layout checks. Poison is shared across cells and suppresses later
  launches. Failed/malformed children retain process/stdout/stderr records.
- Native builds archive committed full sources and lock, use normal workspace
  `--locked`, verify unchanged inputs and record compiler/features/flags/binary.
  Criterion provenance is compiled in, not retroactively inferred from the runtime
  checkout. Automatic cross-revision pairing is explicitly absent.
- The runner diff factors its existing loop and adds default-preserving domain
  pairing plus true single-control observations. Its multi-control scheduler and
  historical operation behavior are not replaced.

# Verification boundary and handoff

Trusted, not rerun: implementer's eight default/eight all-feature comparison tests,
19 fixture/reference tests, 24 runner/operation tests excluding the unrelated
retirement binary, strict checks, 73 Criterion smoke cases and 136 final native
attempts. No full suites, timing campaigns or core algorithms were rerun/audited
just for reassurance. The one new sample only discriminates finding 1.

Only this model-suffixed review is committed. All probes/new fixtures remain under
`.test-agent/comparison-bench-review/`; no production, root Cargo, shared indexes,
ticket records or existing measured artifact roots were edited. Parent owns the
correction decision and subsequent acceptance; findings 1–3 need focused fixes and
regressions, not automatic repetition of the complete performance campaign.
