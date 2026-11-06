# Comparison integration tests

Tests create owned required-reflink fixtures and retain them, including deliberately
invalid fixtures and failed child output, under `.test-agent/comparison-tests/`.
Run this binary with one test thread to respect the shared cooperative host lock.
Pure recipe/matrix and pairing tests do not claim performance results.
