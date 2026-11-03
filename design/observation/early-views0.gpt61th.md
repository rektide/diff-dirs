---
type: ImplementationReport
title: Original early facts in live inspection views
description: Bounded exposure of already-captured type and inode observations through later inspection stages.
resource: /design/observation/early-views0.gpt61th.md
status: implemented
generated: { by: "model:openai/gpt-6.1-terra#high", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e607ce2cfffeiMnliEJWFRltXa"
    title: Implements and verifies optional-value early-fact exposure without a new policy switch
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Corrected integration assessment identifying the remaining exposure gap
  - resource: /tree/inspect/src/acquire.rs
    title: Original hints in acquisition cells and their live demand-masked projection
  - resource: /tree/inspect/src/policy.rs
    title: Shape and final-selection views
  - resource: /tree/inspect/src/declared.rs
    title: Direct lookup and census stages
  - resource: /tree/inspect/src/shared_tests.rs
    title: Counted acquisition, reuse, staged and legacy regressions
verification:
  method: Focused Rust tests with default and native-dirent/parallel/phase-diagnostics features, Clippy, workspace and receiver checks
  scope: API and acquisition behavior on this Linux checkout; no performance measurement or filesystem proof
---

# Original early facts in later views

The user asked whether capture should be optional or a global policy. The
implemented choice is **no new switch or demand bit**: already-obtained cheap
facts are always exposed for each observed side, without further list, metadata
or readlink operations. Optionality represents what actually exists: an absent
side has no facts, a declared NotRequested source is distinct in its `Shape`,
`FileKind::Unknown` remains unknown, and `inode()` may return `None`. This does
not implement an opt-out from carrying data already obtained; no concrete cost
or consumer requirement justified one. It adds no Rekon global instruction.

`ShapeChoice::source_early()` and `target_early()` borrow the corresponding
acquisition cells and return copies of their original `EarlyFacts`.
`SideFacts::early` reaches comparator inputs, selection facts and prepared facts,
independently of the masks on attributes and literal links. Declared entry
candidates expose `source_early` and `target_early` at demand, check and select;
their shapes retain absent versus NotRequested. Declared route check facts use
the actual route metadata already acquired. Sync's live binding revalidation
reconstructs its candidate using the prepared facts, not invented observations.

For example, in a selection callback:

```rust,ignore
for choice in choices.entries_mut() {
    if let Some(side) = choice.facts().source {
        let original_kind = side.early.kind();
        let original_inode = side.early.inode();
        let origin = side.early.origin();
        // side.kind and side.origin describe the resolved kind instead.
    }
}
```

`Listing`, `RootMetadata`, and `AcquiredMetadata` remain distinct origins.
An exact lookup need not enumerate; an already-listed source can retain its
listing observation. An Unknown listing hint does not become a metadata hint
when kind resolution or a stronger lane acquires metadata. These are ephemeral
observations, not object identity or protection against replacement. No raw
directory buffers, handles, new provider, walker or persisted selection fields
are exposed. Shape borrows existing cells; each present `LiveFacts` stores one
additional `EarlyFacts` copy. That is a real per-side layout cost, not a claim
of zero memory impact; no allocation or benchmark was added.

Implementation commit `9441a89e` marks the coordinated public API version
0.11 and updates exact internal pins and example locks (the examples had been
at 0.9). JW receiver commit `7ef915b0` updates its exact path pins and lock;
its existing unrelated inquiry work was not included.

## Verification and boundaries

- `cargo test -p diff-dirs-tree-inspect --lib`: 48 passed; standard Linux
  enumeration includes the Unknown fallback case.
- The same command with `--features native-dirent,parallel,phase-diagnostics`:
  66 passed, including diagnosed/non-diagnosed equivalence tests. The optional
  native backend was tested using the installed nightly toolchain.
- Counted tests check source reuse across demands and lanes, original inode and
  provenance, comparator masking, root binding, direct lookup, target census,
  legacy full preparation and no additional counted acquisitions. Targeted
  listed-sync tests passed (2); Clippy passed for inspect and sync all targets
  with native-dirent, parallel and phase diagnostics, with warnings denied.
- Both workspaces and all three excluded examples passed `cargo check`; JW
  emitted its pre-existing redundant-homepage manifest warning.

This slice does not add FIEMAP, dedupe, policy defaults, a privacy gate,
performance claims or a general observation-provider framework. The broader
[backing assessment](backing-integration0.sol61h.md) remains an assessment, not
an implementation of those separate capabilities.
