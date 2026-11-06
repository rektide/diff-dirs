# Comparison integration tests

Tests create owned required-reflink fixtures and retain them, including deliberately
invalid fixtures and failed child output, under `.test-agent/comparison-tests/`.
Run this binary with one test thread to respect the shared cooperative host lock.
Pure recipe/matrix and pairing tests do not claim performance results.

`report.rs` constructs small self-contained retained-record parser fixtures, not
timed campaigns. Their historical fixture path deliberately does not exist. Tests
cover positive supported/unsupported and single-control reports, consistent failed
campaigns, and rejection of contradictory schedules/completion/regimes, changed
source mode, missing raw evidence and forged layout certificates/predicates.
`comparison.rs` also checks Criterion semantic selection on a dense-only seed-4
fixture and the clean-first seed-1701 control using real production inspection.
