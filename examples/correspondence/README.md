# Correspondence Specimens on `diff-dirs` `0.13.0` (RFC2 Seams)

Standalone example workspace exercising multi-tree **correspondence** and
**multi-round residual queries** against the promoted `diff-dirs` `0.13.0` RFC2
public seams (`Walker::bind_peers_with_config`, sparse slot-cursor
`GroupVisit::correspondences_with` with a reused lifetime-free
`CorrespondenceScratch`, and `DirectoryInput::Manifest` with
`DeclaredDirectory::Focused` + `FocusedEntry::{route_only, endpoint}`, plus
`diff-dirs-transfer-sync::seed_leaves`).

Per the evidence-gated Wave 2 findings in
[`/design/execution/correspondence-013-findings0.gem4cm.md`](/design/execution/correspondence-013-findings0.gem4cm.md),
the 22-line `CoordFoldFrame` DFS stack for sparse *Pick Two* stays in example
code (`src/pick_two.rs`) rather than adding a generic core `CoordinateFold` API.

## Programs

### 1. *Pick Two* (`src/pick_two.rs`, `tests/pick_two.rs`)

Surveys a master tree `S` against `N` candidate drives (`A`, `B`, `C`) in one
traversal using `GroupVisit::correspondences_with` with a single reused
`CorrespondenceScratch`, pricing both:

- **`PricingRule::FreeMixing`**: `2^N`-bucket good-copy bitmask histogram over
  checked `(bytes, files)` costs.
- **`PricingRule::OneBasePerProject`**: per-drive missing `(bytes, files)`
  vectors folded at each top-level project directory return, breaking ties
  deterministically by stable drive ID (or an explicit `TieBreak::PreferDrive`).

Key capabilities verified in `tests/pick_two.rs`:

- **Exhaustive 7-subset oracle parity** across all non-empty subsets of `{A, B, C}`
  (`A` 12/12, `B` 13/13, `C` 16/16, `AB` 6/6, `AC` 1/12, `BC` 8/8, `ABC` 1/6),
  catching a same-length/same-mtime wrong-bytes copy on `A:north/night` via
  `ComparisonRecipe::exact_bytes()`, ignoring extra drive-only files and empty
  master subdirs, and counting zero-byte missing files.
- **Drive-order permutation invariance** (`[A,B,C]`, `[C,A,B]`, `[B,C,A]`) across
  both dense and sparse readers and witness spools.
- **Two-drive totals-only counterexample** proving per-drive totals cannot
  distinguish overlapping from disjoint coverage.
- **Post-unplug construction**: deletes all three candidate drive roots before
  calling `choose()`, extracts both supplements (`AC` free-mixing and `AB`
  one-base-per-project) from the witness spool, materializes them via
  `diff_dirs_transfer_sync::seed_leaves`, and verifies reconstructed project
  trees byte-for-byte.
- **Strict failure invalidation**: unreadable directory or file on any required
  drive voids the quote and discards the tentative witness spool.
- **Decisive-unknown Round 2 (`DirectoryInput::Manifest` + `DeclaredDirectory::Focused`)**:
  computes `(lower, upper)` bounds from `(definite_mask, possible_mask)` when selected
  comparisons are withheld in Round 1, settles winners immediately when bounds
  separate, and queries only decisive unknown cells as `FocusedEntry::endpoint`
  under `FocusedEntry::route_only` prefixes in Round 2 (0 `readdir` calls).
- **Dense carrier vs. sparse base-retiring reader** on a wide absent branch
  (`200` absent files across `10` subdirectories plus a partially absent branch).

### 2. *Directory Linker* (`src/linker.rs`, `tests/linker.rs`)

Links peer directory layers (`sdk`, `compiler`, `sysroot`) without a canonical
donor using **`Walker::bind_peers_with_config`** (zero dummy `source_root`, zero
donor probes) and merges exposed rows with **`GroupVisit::correspondences_with`**
and a single reused **`CorrespondenceScratch`**.

Key capabilities verified in `tests/linker.rs`:

- **Zero donor work and zero Round 1 file reads**: `donor_listings == 0`,
  `comparisons_evaluated == 0`, `comparison_bytes == 0`.
- **Immediate leaf-vs-directory shadow conflict detection** (`compiler`'s file
  `include` hiding `sdk`'s directory `include/`).
- **Missing-member completeness semantics**: distinguishes
  `UniquenessClaim::UniqueInTrees` (complete listing, zero pruning, all required
  layers succeeded) from `UniquenessClaim::UniqueAmongExposedClaimsOnly` (same
  sparse row `{A}` when `B` pruned/declined `lib/z`, pruned ancestor `lib`, or
  failed as a required layer).
- **Contested-only Round 2 (`DirectoryInput::Manifest` + `DeclaredDirectory::Focused`)**:
  groups only contested regular files (`>= 2` claimants) by
  `(reference_layer, contender_layer)` with `FocusedEntry::route_only` prefixes
  and `FocusedEntry::endpoint` leaves, running `ComparisonRecipe::exact_bytes()`
  with zero `readdir` calls and never opening single-owner files.
- **20-tree disjoint vs. identical `correspondences_with` probe control**:
  verifies `1.00` slot probes/member on 20 identical trees and `<= 3.0` on 20
  disjoint trees (down from `9.64` with Wave 2's linear user-space `RowCursor`).

## Running Offline

```sh
cargo test --offline --manifest-path examples/correspondence/Cargo.toml
cargo clippy --offline --manifest-path examples/correspondence/Cargo.toml --all-targets -- -D warnings
cargo run --offline --manifest-path examples/correspondence/Cargo.toml
```
