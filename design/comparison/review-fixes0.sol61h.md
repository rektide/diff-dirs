---
type: ImplementationReceipt
title: Comparison review corrections — EOF and terminal evidence
description: Corrections commissioned after the independent review, preserving its initial findings and recording focused regression evidence.
resource: /design/comparison/review-fixes0.sol61h.md
status: corrected-and-verified-pending-parent-acceptance
generated: { by: "model:openai/gpt-6.1-sol#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e4fd67586ffefIQWzjxsGHil6v"
    title: Independent reviewer reproduces the findings, receives correction authority, and implements bounded EOF validation and terminal evidence
  - resource: /design/comparison/review0.sol61h.md
    title: Preserved independent review at cddd517c and its two prioritized findings
  - resource: /tree/inspect/src/recipe_acquire.rs
    title: Complete-content EOF observation and call-local complete-source reuse
  - resource: /tree/inspect/src/recipe.rs
    title: Opaque recipe-bound terminal observation and pure replay validation
  - resource: /tree/inspect/src/acquire.rs
    title: Lane-local terminal evidence, policy masking and enrichment retention
  - resource: /tree/inspect/src/recipe_tests.rs
    title: Ordinary acquisition doubles, real procfs, reuse and actual diagnostic accounting
  - resource: /tree/inspect/src/declared.rs
    title: Exact-name declared EOF regressions without enumeration or effects
  - resource: /tree/inspect/comparison.md
    title: Maintained complete-content and evidence contracts
verification:
  method: Focused and affected-provider default/all-feature/disabled nextest, strict Clippy and Rustdoc, doctests, original independent probes, explicit owned-source formatting and Markdown/OKF checks
  scope: Both corrections and affected provider/standalone reconcile regression checks; no performance campaign, full-workspace green claim or new live Btrfs mount qualification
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

## R2 — explicit recipe-bound terminal evidence

The separate R2 correction adds opaque `RecipeTerminal` evidence to
`EntryFacts::terminal_comparison`. Inspection constructs it only for reached
unsupported/unresolved outcomes and binds it to the actual selected recipe.
This includes feature-disabled backend availability, source/target opening and
layout-binding failures, domain mismatch, source-binding changes during reuse,
observation failures and final-name instability. No substitute ObjectStamp,
digest or direct-map result is manufactured for an unreached stage.

The pure evaluator replays this typed terminal observation after cheap checks;
it rejects a different recipe, a contradictory cheap rejection, stat-only
terminal evidence and incomplete required witnesses. Terminal construction
cannot encode Equal, Different or NotAssessed. The evidence is per-entry, not
in the shared source memo; policy-only masks hide it, comparison views expose
it, and execution enrichment preserves it. Saved selections/transport are
unchanged. The facade re-exports the same type. This is part of the still-pending
provider 0.12 API commission; pins remain stable and no receiving churn was made.

Regression evidence:

- Seven heavy recipes (sampled/full/exact content, sampled/full/direct layout,
  and a selected conjunction), both object sides and seven terminal fault
  classes run through **ordinary and declared** production schedules. Returned
  facts reproduce the exact scheduled result/code. Distinct injected reasons
  are retained, including unsupported binding distinct from address-domain
  rejection. A stat-only peer remains equal with no terminal or file evidence.
- The matrix forces execution enrichment, checks policy/guard masking and
  asserts that opening/binding/domain failures still suppress reads/FIEMAP and
  unnecessary target binding. Declared exact names still issue zero listings.
- Sample/full/direct layout source-binding changes on the next joined lane
  stop before cached layout reuse and before target binding; pure replay gives
  the actual observed-change reason. Page counts remain those of the first pair.
- Disabled ordinary/declared recipes replay Unsupported100 without object or
  digest witnesses. Existing sampled/full/direct/exact cases also check parity
  on prepared facts, including mapping unsupported and R1 EOF failures.
- Explicit inconsistent/incomplete-evidence tests reject missing witnesses,
  a changed sample recipe, a stat-only recipe and contradictory cheap metadata.

## Final qualification and reviewer assessment

R1 is preserved separately at **`a2415371`**. Final successful checks on the
corrected provider:

| Scope | Result |
| --- | --- |
| Six provider crates, all features | **364 tests passed** |
| Same six, default features | **283 tests passed** |
| Same six, no default features | **283 tests passed** |
| Inspection, backend enabled without phase diagnostics | **82 tests passed** |
| Standalone reconcile, all features | **21 tests passed** |
| Six provider crates, all-feature doctests | **16 passed** |
| Strict Clippy, six providers, all features and no defaults, all targets | passed |
| Strict Rustdoc, six providers, all features | passed |
| Explicit owned-source Rustfmt and knowledge-document/OKF checks | passed |

The six crates are tree observe/inspect/compare/api, transfer sync and measure
phases. No full-workspace suite was needed for these corrections: the unrelated
runner retirement/Python issue and feature-disabled instrument limitation were
not altered or reclassified. No benchmark, fixture or receiving-repository work
was included. No new live cross-subvolume/separate-mount run was performed.

The original independent scratch probes were rerun against the corrected core:
the two zero-size procfs files are now unresolved in every content mode;
backend-disabled results and enabled tmpfs direct-domain rejection now match
their pure results exactly. The independent dense-model normalization probe
still passes all 400 seeds. Ordinary content equality remains equal.

**Final reviewer assessment:** both initial blocking findings are corrected and
their reproductions no longer fail. No remaining blocking finding is known
within the reviewed core and correction scope. Parent acceptance and wider
benchmark/receiving integration remain separate decisions. Because this reviewer
was subsequently commissioned to implement the corrections, final qualification
is corrective self-verification, not a second fresh independent review.
