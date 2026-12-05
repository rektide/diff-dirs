---
type: ExperimentBrief
title: What can a directory own during assessment or transfer?
description: Consumer contracts and decision questions for the private-subtree, open-parent, and assessment-first experiments.
resource: /design/architecture/transfer-boundaries0.gpt62a.md
status: experimental
generated: {by: "model:openai/gpt-6.2-astra", at: "2026-12-05"}
sources:
  - resource: "opencode://ses_dbcc9638affefZGBdTPog9KFRu"
    title: Commissioned two rounds of Sol experiments and compared the provider, caller and traversal contracts.
  - resource: /design/performance/private-subtree0.sol62h.md
    revision: 06769f72
    title: Matched real provider initialization under visible, private-staged and private-direct construction; collision and failure checks.
  - resource: /design/performance/parent-relative0.sol62h.md
    revision: a164a980
    title: Actual broad and deep JW timings separating parent reuse from fd-relative addressing.
  - resource: /design/execution/assessment-first0.sol62h.md
    revision: 22ecb404
    title: Assessor-owned traversal and finishes, mixed source reuse and the remaining internal action requirement.
  - resource: /design/observation/route-lifetime0.sol62xh.md
    title: Measured first-fill and clean-reseed route demand; active-only retention is replay evidence.
  - resource: /transfer/sync/README.md
    title: Provider contract for staging, partial progress, failure and stable caller-owned trees.
  - resource: "file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/lib.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: Order of tracked workspace creation, metadata registration, ignored payload, links and ownership-checked rollback.
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/tests/creation_ignored.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: Real consumer checks including failure after successful copying of read-only payload.
---

# What can a directory own during assessment or transfer?

At `8b6afced`, the [route-lifetime experiment](/design/observation/route-lifetime0.sol62xh.md)
had found two different costs in a fresh, serial fill. Checking the containing
directory again after leaf publication contributed 13,502 destination route
rereads at 1,500 packages. Meanwhile the wide parent's admission of children
*before* their own scopes started drove the peak index size. Dropping completed
scopes solved neither cost in those traces. The next question is what happens
if we change the unit of publication, the input to a write, or the interface
through which a consumer requests descent.

| Candidate | Distinguishing test | What a positive result would support |
| --- | --- | --- |
| Publish a wholly private, absent payload subtree once | Fail before and at the final rename; inspect the final name, staged artifacts and returned visible progress. Compare real CoW work against identical selected files. | A first-fill operation for a caller entitled to create the whole root. It does not establish replacement semantics for an occupied target. |
| Give the writer an open containing directory | Publish siblings with the same grant; distinguish skipping repeated route admission from changing which object a syscall addresses after an ancestor rename. | A target-side directory scope for updates as well as creation, subject to descriptor lifetime, budget and pathname semantics. |
| Let assessment own descent without choosing mirror actions | Have a read-only consumer count entries and finish a source-only subtree, while a drift reporter just reports the added directory. | Evidence for or against a neutral traversal interface. An extra application-owned walk or duplicate source acquisition is a cost to name. |

## The workspace boundary is larger than the payload root

In [JW's creation lifecycle](file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/lib.rs),
the tracked workspace and its management record **already exist** when
`copy_to` starts. A successful payload install precedes link setup, which can
still fail. In that case the caller checks ownership and rolls back the
created workspace, including its selected private payload roots. The
[creation integration test](file:///home/rektide/src/jj-waltz/app/cli/tests/creation_ignored.rs)
`post_payload_failure_rolls_back_readonly_owned_content_only` exercises this
ordering. One rename might publish one payload root. It cannot atomically
publish the workspace, its other selected roots, its metadata, and its links.

Use three separate observations when evaluating an experiment: did the
provider make a name visible, what progress/error did it return, and what
remained after the outer caller handled that return? Two implementations can
produce identical successful trees and different answers to all three on
failure. Conversely, a provider-level timing can exclude most of a real
`jw add`. Keep setup, provider work and whole-command intervals identifiable.

## What to compare after the first runs

Prefer a follow-up that could change our interpretation: carry a promising
low-level result through a real caller, exercise a counterexample to its
claimed semantics, or remove duplicate work revealed by the assessment
consumer. Do not add the speedups from separate experiments: parent access and
subtree publication can eliminate some of the same work. A combined claim
needs the same input and all contributing controls. None of these experiments
changes an installed command or selects a new library default.

## First results and what they changed

- **Publishing once:** [The private-subtree specimen](/design/performance/private-subtree0.sol62h.md)
  measured **667.8 vs. 366.3 ms** at 12,000 files when both variants prepared
  the same private subtree and published it once. Direct construction removed
  all 12,000 inner leaf renames. Simply staging the root while retaining those
  leaf renames did not produce the gain. A Linux same-parent no-replace rename
  preserved late collisions even with an empty directory; a cross-parent move
  of the finalized read-only root failed. This is a provider-initialization
  result. The next test is the actual JW creation and rollback under its real
  parent permissions, not another isolated provider timing.
- **Holding the parent:** [The descriptor experiment](/design/performance/parent-relative0.sol62h.md)
  did exercise real JW. At 1,500 packages, held-relative publication took
  **1.126 s broad / 1.819 s deep**, versus **1.250 / 2.682 s** indexed and
  **1.074 / 2.052 s** uncached. Holding the FD while still using absolute
  operands captured most of the benefit. When the parent moved, relative
  publication followed the object while path-based cleanup still followed the
  name. That introduces an identity choice without a demonstrated incremental
  speed benefit. The next control reuses the admission without keeping an FD.
- **Assessment:** [The consumer specimen](/design/execution/assessment-first0.sol62h.md)
  emitted eight postorder finishes with consumer-owned recursion. Two receivers
  required three joined donor listings instead of six separate listings, without
  idle source retention. The assessor needed neither installation intent nor
  write access, but the inspector still built mirror selections. A separate
  production mirror converged both receivers. The next question is whether one
  live observation at the mixed coordinate can serve a neutral finish and an
  optionally selected mirror lane without relisting or weakening its grant.
