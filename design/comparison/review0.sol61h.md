---
type: ImplementationReview
title: Selected comparison recipes — independent core review
description: Independent Sol high review of the completed core, with reproduced false content equality at unverified EOF and scheduled-versus-pure terminal-result discrepancies.
resource: /design/comparison/review0.sol61h.md
status: changes-requested
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e4fd67586ffefIQWzjxsGHil6v"
    title: Fresh independent Sol high reviews immutable core checkpoints and reproduces EOF and pure-evaluator failures without changing production code
  - resource: /design/comparison/implementation-brief0.gpt6ax.md
    title: Parent commission and approved comparison semantics, ordering and ownership boundaries
  - resource: /design/comparison/implementation0.sol61h.md
    title: Approved finite recipe API, shared pure-evaluator intent and bounded acquisition design
  - resource: /design/comparison/implementation1.sol61h.md
    title: Implementer's completed-core receipt and reported verification, treated as reported evidence rather than independently rerun suites
  - resource: /tree/inspect/comparison.md
    title: Maintained complete-content, collision-free exact, capability and retained-evidence contracts
  - resource: /tree/inspect/src/recipe_acquire.rs
    title: Actual bounded reads, sampled/full acquisition, source memo and early terminal exits
  - resource: /tree/inspect/src/recipe.rs
    title: Independent pure recipe evaluator and required compact observations
  - resource: /tree/observe/src/file.rs
    title: Regular-file admission and stamp verification do not establish actual EOF
  - resource: /tree/observe/src/layout.rs
    title: Reviewed descriptor domain, Linux ioctl layouts, FIEMAP pagination and canonical normalization
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary early recipe selection, physical cells, suppression and retained facts
  - resource: /tree/inspect/src/declared.rs
    title: Exact-name acquisition, guards before heavy work and semantic selection propagation
  - resource: /transfer/sync/src/coordinated/state.rs
    title: Reviewed v5 continuation version and saved decision validation
  - resource: /examples/reconcile/src/transport.rs
    title: Reviewed strict per-entry recipe transport and v5 codec
  - resource: /measure/phases/src/lib.rs
    title: Reviewed actual-work counters, phase classes and peak aggregation
  - resource: /design/comparison/fail-fast0.gpt61t.md
    title: Prior requirement that a matching prefix receive a complete-content follow-up
verification:
  method: Source and restricted immutable-diff review; isolated public-API probes with backend disabled and enabled; independent dense-byte-model layout normalization over 400 seeds
  scope: Two findings reproduced on this Linux host; no production edits, broad-suite rerun, performance campaign, new live cross-subvolume or separate-mount qualification
---

# Review result

**Request correction before acceptance.** Two concrete findings: one false
`Equal` in all three content modes, and one loss of semantic parity between
scheduled assessment and the public pure comparator. No core fix was made.

Reviewed immutable coordinates:

| Role | Commit |
| --- | --- |
| Review baseline | `e149f0dbaaee8ec1045a155c0c4e5d87d1c297f9` |
| Preserved scaffold | `9e702d6e0d8a424a2b4427a202b22b1f3d22448c` |
| Completed core | `ef8c5bc36ec3b3886c223b5fab3d081f99d0f4e4` |
| Verification/documentation tip | `4199008f1348a49a61b27dab8a2cf84fda7d0cef` |

The restricted baseline-to-tip diff and current core files were inspected. The
unrelated beads changes and `summarize.py` were not edited; concurrent fixture,
oracle and benchmark work was not reviewed. Broad checks in the
[implementation receipt](implementation1.sol61h.md#regression-and-verification-results)
remain the implementer's evidence; this review does not claim to have rerun them.

## R1 — P1: verify actual EOF before accepting complete content equality

**Locations:** [content acquisition](/tree/inspect/src/recipe_acquire.rs),
`read` lines 204–216, `ContentState::full` lines 248–254, and `exact` lines 319–343;
[regular-file admission](/tree/observe/src/file.rs), lines 104–113.

Both hashing and exact comparison read only to the admitted `Metadata::len()`.
Reaching that offset is treated as complete coverage without checking that a
positioned read there returns EOF. `metadata.is_file()` does not imply that
`st_size` describes all readable bytes: Linux procfs exposes regular files with
zero size and nonempty contents. Stamp/name verification succeeds for these
objects and does not close the coverage gap.

**Reproduced, not hypothetical:** use `/proc/version` as the source leaf and
`/proc/sys/kernel/ostype` as the target leaf through public `inspect_group`, with
`RootGated`, `Purpose::Compare`, `Execution::Sequential`, `NoExecutionDemand`
and the `file-comparison` feature enabled. A policy that preserves unknown
results is sufficient; it does not change equal/different results.

```text
actual byte lengths: 153 and 6; metadata lengths: 0 and 0
SampledHash(16 KiB): Equal
FullHash:           Equal
ExactBytes:         Equal
```

An independent complete read confirms different bytes. A one-byte
`RegularFile::read_at` at the advertised EOF returns **one byte**, and
`RegularFile::verify()` still returns `Ready(())`. The files were only read,
not mutated. Both selected contents are stable kernel-identification text; this
does not rely on concurrent writes. An earlier probe against `/proc/cpuinfo`
also reproduced the failure. Exact lengths are host-dependent; the false
equality requires only different nonempty contents and zero metadata lengths.

This is a false complete-content result, not the accepted xxHash collision
contract: `ExactBytes` fails too. It contradicts the maintained
[complete-content/exact contract](/tree/inspect/comparison.md#short-and-complete-hashes)
and the earlier [full-follow-up requirement](fail-fast0.gpt61t.md#file-content-prefix).

**Fix direction:** before publishing a successful complete digest or exact
equality, perform a bounded EOF observation on each relevant opened object at
the admitted length, retaining read errors and returning unresolved/unsupported
when metadata length is not actual EOF. Alternatively, explicitly reject a
verified unsupported filesystem/object class; do not silently accept an empty
digest. Apply the rule to empty/short sampled completion and reused complete
source evidence as well as full-only and exact modes. Keep the stamp checks;
EOF checking does not replace quiescence or object binding. Count the new actual
read attempts honestly.

**Regression requested:** a real opt-in procfs case or a private acquisition
double that returns a byte at the advertised EOF, covering sampled/full/exact
and ordinary/declared scheduling. Equal ordinary empty files should still pass;
extra data beyond the admitted end must never yield `Equal`.

## R2 — P2: retain terminal evidence and share scheduled/pure evaluation

**Locations:** [scheduled evaluator](/tree/inspect/src/recipe_acquire.rs),
lines 51–56, 395–409, 421–451 and 493–509;
[pure evaluator](/tree/inspect/src/recipe.rs), lines 178–220.

Several scheduled exits return a legitimate `Comparison::Unsupported` or
`Unresolved` without supplying compact evidence from which
`RecipeComparator::compare` can reproduce that result. The disabled-backend
branch writes no comparison evidence at all. The enabled layout-domain rejection
records domains but returns before `pair.layout_direct` is populated; the pure
direct branch requires that pair result and never evaluates the domain failure.

**Reproduced using only public APIs:** inspect a same-size pair, preserve an
unknown result in `Policy::select`, then pass the resulting
`PreparedDirectory::facts(SlotId(0))` and its selected shape to the same
`RecipeComparator::compare`. No evidence or metadata is fabricated.

| Configuration | Scheduled result | Pure result from the returned facts |
| --- | --- | --- |
| Backend disabled, content sample | `Unsupported(100)` | error: `source content not requested` |
| Backend disabled, layout sample | `Unsupported(100)` | error: `source layout not requested` |
| Backend disabled, direct layout | `Unsupported(100)` | error: `paired observation not requested` |
| Backend enabled, direct layout on tmpfs | `Unsupported(102)` | error: `paired observation not requested` |

Control checks succeeded: enabled ordinary content equality re-evaluates as
equal; enabled Btrfs inline mapping rejection re-evaluates as unsupported 103;
enabled tmpfs **hashed** layout rejection re-evaluates as unsupported 102.
The discrepancy is therefore path-specific, not incorrect public probe setup.

The same omission is visible by inspection for early failed object-binding and
final-name-change exits. Those additional branches were **not** fault-injected
here. A binding failure with a distinct unsupported reason can also be hidden by
the pure hashed evaluator's unconditional missing-domain result; that reason-code
case is inference from code, not a separately executed probe.

**Fix direction:** retain explicit lane-local terminal evidence at every reached
stage, including backend availability, object/domain binding and detected
instability, without inventing observations for unreached target stages. Route
scheduled decisions through the same pure stage logic used by
`RecipeComparator`, as the [approved design](implementation0.sol61h.md#2-finite-evaluation-and-common-pure-facts)
intended. A direct-layout domain failure must not require a direct-map result
that was correctly never acquired. Preserve exact reason codes and do not fix
this by running skipped I/O.

**Regression requested:** scheduled-versus-pure parity over returned facts for
all terminal outcomes, both ordinary and declared paths, backend disabled,
unsupported source/target binding, direct domain mismatch and detected change.
These tests should retain the existing zero-work suppression assertions.

## Additional review coverage and limits

No additional blocking finding emerged from the following source review:

- **Selection/scheduling:** ordinary shape-time and declared contextual recipes
  freeze before heavy acquisition; structural, omission, terminal preservation
  and cheap rejection branches bypass the backend. Declared guards precede
  `assess`, and exact lookup has no added enumeration path. LegacyFull remains
  StatKey-only.
- **Hash continuation:** content prefix bytes feed both XXH64 and XXH3-128;
  full acceptance uses `digest128()` and includes the prefix. Layout short/full
  encoders preserve separate EOF meanings and the full encoder's pending run.
  Layout rejection stops the selected conjunction before content acquisition.
- **Source lifetime and isolation:** call-local acquisition cells own memoized
  outcomes; `SuccessfulCell` retains no new evidence. Idle continuation/maps
  have explicit entry/capacity bounds and the scratch-cache lock does not span
  I/O. Physical acquisition uses cell paths; prepared evidence is merged per
  lane and retained through enrichment rather than exposing peer memo state.
- **FIEMAP/domain:** checked unique mount plus Btrfs identity is distinct from
  subvolume/inode binding. Linux structs and flag handling were reviewed against
  installed headers. Pagination/progress/overflow and unsupported-flag branches
  do not publish partial successful hashes. This is source review, not a new
  live cross-subvolume or separate-mounted test.
- **Transport/accounting:** selected recipes participate in entry equality;
  SyncParts and the actual reconcile codec are v5, with strict recipe decoding.
  New counters are placed at actual physical calls or reached cache decisions;
  idle peaks are correctly maxima, not total-process RSS/FD measurements.

### Independent normalization probe

A separate dense per-byte model produced expected canonical layout bytes without
using `LayoutEncoder` for the reference. Across **400 deterministic seeds**, the
production `LayoutCursor`/`LayoutEncoder` agreed for both prefix and complete
encodings. Inputs varied holes/trailing holes, physical discontinuities,
contiguous artificial extent splitting, SHARED/LAST flags, 1–9 record pages,
straddling extents and arbitrary sample boundaries. No failure was found. This
checks supported canonical normalization; it does not replace live FIEMAP or
the implementer's unsupported/error tests.

### Probe location and commands

The isolated package and README remain in gitignored
`.test-agent/comparison-core-review/`; no root manifest or committed fixture was
changed. It is review scratch, not a new maintained acceptance suite. Commands
executed successfully:

```sh
cargo run --quiet --manifest-path .test-agent/comparison-core-review/Cargo.toml
cargo run --quiet --manifest-path .test-agent/comparison-core-review/Cargo.toml --features file-comparison
REVIEW_FIXTURE_ROOT=/tmp/opencode/comparison-core-review-lucky-island cargo run --quiet --manifest-path .test-agent/comparison-core-review/Cargo.toml --features file-comparison
REVIEW_PSEUDO_FILES=1 cargo run --quiet --manifest-path .test-agent/comparison-core-review/Cargo.toml --features file-comparison
```

Only this review document is committed. Parent owns integration, correction
authorization, index/ticket upkeep and acceptance. No additional agent was
spawned; no push, squash or history edit was performed.
