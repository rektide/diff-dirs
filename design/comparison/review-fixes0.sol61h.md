---
type: ImplementationReceipt
title: Comparison review corrections — EOF and terminal evidence
description: Corrections commissioned after the independent review, preserving its initial findings and recording focused regression evidence.
resource: /design/comparison/review-fixes0.sol61h.md
status: r1-implemented-r2-in-progress
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e4fd67586ffefIQWzjxsGHil6v"
    title: Independent reviewer reproduces the findings, receives correction authority, and implements bounded EOF validation and terminal evidence
  - resource: /design/comparison/review0.sol61h.md
    title: Preserved independent review at cddd517c and its two prioritized findings
  - resource: /tree/inspect/src/recipe_acquire.rs
    title: Complete-content EOF observation and call-local complete-source reuse
  - resource: /tree/inspect/src/recipe_tests.rs
    title: Ordinary acquisition doubles, real procfs, reuse and actual diagnostic accounting
  - resource: /tree/inspect/src/declared.rs
    title: Exact-name declared EOF regressions without enumeration or effects
  - resource: /tree/inspect/comparison.md
    title: Maintained complete-content and evidence contracts
verification:
  method: Focused all-feature nextest and strict Clippy, plus Markdown/OKF checks
  scope: R1 correction checkpoint; R2 and final affected-provider qualification follow separately
---

# Correction checkpoints

The parent accepted both findings in the [initial review](review0.sol61h.md) and
commissioned separate corrections. That review remains unchanged. Provider pins
remain at 0.12.0; no receiving dependency, root manifest, ticket, index or perf
path is changed by this work.

## R1 — actual EOF before complete content acceptance

One bounded positioned read at the admitted length now precedes complete digest
publication, complete source-digest reuse and exact equality. A nonzero result
returns `Unresolved(ObservedChange)`; genuine read errors retain their original
physical path and cause. Stamp/name verification remains. The source reuse
probe checks a held/fresh validated descriptor without rereading its body.
Prefix rejection does not issue this probe or read a suffix.

Regression evidence:

- Ordinary private acquisition doubles return extra bytes at the advertised
  EOF for source/target, lengths 0/7/100000 and sampled/full/exact modes. Every
  affected entry is unresolved; normal peers, including empty files, remain equal.
- Declared exact-name inspection covers the same length/mode/side matrix, with
  no new directory listing. Its test selector explicitly renews unknown desired
  inputs; no effects are executed.
- Reused complete source digests receive a new EOF check: injected extra bytes
  on the second check reject reuse without rereading the source body or reading
  the target suffix. EOF read errors preserve their injected original cause.
- The real Linux procfs reproduction now yields unresolved in all three modes.
  Enabled phase recording counts exactly one actual attempted read and one
  returned byte for that early failure; ordinary successful EOF probes add read
  attempts but no bytes. Existing exact byte-total assertions remain valid.
- An explicit failed-prefix control keeps both sides at 16 KiB and never
  probes the advertised end.

At this checkpoint, **21 focused all-feature inspection tests passed** and
`cargo clippy -p diff-dirs-tree-inspect --all-features --all-targets -- -D warnings`
passed. The live Btrfs opt-in test reports its existing skip without supplied
roots; this is not new live capability qualification. Broader final checks and
R2 correction are not claimed by this checkpoint.
