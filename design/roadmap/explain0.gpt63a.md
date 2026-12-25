---
type: Assessment
title: "Explain a reconciliation: which metrics answer what happened?"
description: "What diff-dirs and jw already report, a two-file readout, and the smallest useful next step for receiver and selected-root explanations."
resource: /design/roadmap/explain0.gpt63a.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-26" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Recovered the explanation proposal, exercised actual JW reports and rechecked the three 24 December priorities."
  - resource: /design/architecture/assessment-first-annealing0.gpt63a.md
    title: "The original 8 GB workspace question."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Internal receipts first; conditions for promoting a writer fold."
  - resource: /design/roadmap/multi-tree-v1-0.gpt63a.md
    title: "The open receiver-explanation feature and multi-tree acceptance scenario."
  - resource: /design/performance-safety/recheck3.gpt63a.md
    revision: f210a5b6
    title: "Previous trial port and two negative controls."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: a34c6ee5539d905f8aa9f4df72ded2a69afb3d70
    title: "Report and seal boundaries on the rechecked provider."
  - resource: /measure/phases/README.md
    title: "Opt-in timing, histogram and work-counter semantics."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 75bc2beccec0e2cc77ca83a178458bc3949541b7
    title: "JW selection counters, donor attribution and receiver projection."
  - resource: "file:///home/rektide/src/jj-waltz/docs/reseed.md"
    revision: 75bc2bec
    title: "Schema 2, phase states, visible effects and timing boundaries."
verification:
  scope: "Linux, local Btrfs, unprivileged; selected provider and JW regressions and a disposable repository. No timing comparison."
  method: "Actual jw reseed JSON, disk checks, an independent mixed-policy preview client and an API removal control in a clean archive."
---

# Explain a reconciliation

The [original proposal](../architecture/assessment-first-annealing0.gpt63a.md#the-opportunity-beyond-this-cutover)
asked **“why is this 8 GB workspace slow to refresh?”** We can now tell
which receiver changed, what it installed and how much donor inspection
was shared. We still can't say which selected directory accounted for
most of the work, or why each retained file stayed put.

## Read a run today

For a saved `jw reseed --format=json` execution result, including failures:

```sh
jq '{
  status, timings, error,
  donor: .source_diagnostics.ordinary,
  receivers: [.receivers[] | {
    name, status, native: .native.state, ordinary: .ordinary.state,
    finish: .finish.state,
    work: (.ordinary.report | if . then {
      satisfied, observed, planned, completed, xattrs_conformed, sharing
    } else null end)
  }]
}' run.json
```

Keep the [schema 2](file:///home/rektide/src/jj-waltz/docs/reseed.md#structured-outcomes)
decimal strings intact. `null` means unavailable. `--dry-run --inspect`
has its own `.preview.inspection` results: those are proposed actions
and obstructions, not installations.

| Question | Evidence and limit |
|---|---|
| What was different? | [Summary](../../tree/compare/src/model.rs#L25-L87): before application, under the chosen comparator. Known differences and incomplete coverage can coexist. `observed` is optional on a [stream lane](../../transfer/sync/src/stream/mod.rs#L305-L332). |
| What became visible? | [Scope accounting](../../transfer/sync/src/stream/scope.rs#L349-L390) distinguishes local, provisional, published and discarded work. [Progress](../../transfer/sync/src/model.rs#L23-L41) counts logical copy/clone bytes, not disk traffic. Check metadata and failure disposition too. |
| Did it finish? | Check native, ordinary and finish separately for each receiver. Successful scoped work doesn't certify whole-tree equality. A cleanup failure can follow publication. |
| Was work shared? | [Walker metrics](../../tree/compare/src/walker.rs#L185-L202) include [donor totals and per-lane target work](../../tree/inspect/src/observation.rs#L1029-L1092). In [JW's ordinary projection](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1222-L1247) listings split by paired/opaque; metadata and link totals all appear under `paired`. Cache zeros there are placeholders. |
| Where did time go? | JW has command and phase spans. [Phase counters and optional histograms](../../measure/phases/README.md#recording-rules) exist for instrumented library runs via `phase-diagnostics` and `with_phases`. Parallel spans overlap. Don't sum them or divide a shared span among receivers. |

## Two files, three outcomes

I made `cache/a` 8,192 bytes on the donor and three bytes on the receiver,
and `cache/z` 64 bytes on both with matching mtimes. Both names were in
one ignored root. First I made donor `z` unreadable and requested
`--sharing ensure-private-shared`; then I restored access and ran twice
with ordinary defaults.

| JW outcome | Planned | Applications | Visible ordinary work | On disk |
|---|---:|---:|---|---|
| Donor probe refused | 1 | 0 | None | `a` still three bytes; native established, finish unstarted |
| Successful refresh | 1 | 1 | One 8,192-byte reflink | `a` matches donor |
| Successful repeat | 0 | 0 | None | Two equal leaves, **three retained boundaries** including `cache/` |

All three used two donor listings and three metadata acquisitions.
The first row matters: [JW counts a choice while selecting](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L833-L859);
the later probe prevents [the provider sealing that group](../../transfer/sync/src/stream/mod.rs#L1106-L1170).
`planned` here is not a count of accepted or attempted writes. Neither
`retained` nor `completed / planned` gives a meaningful progress percentage.

## The polish I'd prioritize

1. **Explain each receiver from its existing report.** This is the open
   [`diffdir-tree-v1-explain`](multi-tree-v1-0.gpt63a.md#enhancements-and-experimental-track)
   work. Give the result first, then all applicable reasons: known changes,
   scope/exclusions, stopped or abandoned work, missing evidence, failed
   stage and what survived. Show observed, selected and visible work
   separately. A useful failure line for the first row is
   `worker: native established; ordinary blocked reading donor cache/z; no ordinary writes; finish not started`.
   No rescan, new probes or retained path list.
2. **Then explain the expensive roots.** Opt in to one row per selected
   root, including empty ones: retained versus renewed regular files and
   logical bytes, metadata-only work, first obstruction, and optional
   [sharing evidence](../performance-safety/adr-sharing0.gpt63a.md#proposed-interface-and-acceptance-boundary).
   Mark unmeasured lengths unknown. Charge shared routes once and donor
   reads once per cohort. Prove the [three publication cases](../architecture/post-013-fronts-response0.gpt63a.md#a--keep-the-fold-change-what-it-is-allowed-to-forget)
   before promoting a public callback, as [RFC2 decided](../architecture/rfc2-acceptance0.gem4ch.md#1-five-binding-refinements-to-rfc2).

## The three earlier priorities

On `a34c6ee5` + JW `75bc2bec`, all three [previous findings](../performance-safety/recheck3.gpt63a.md)
cleared the targeted checks:

- **Consumer port:** 11 real CoW CLI tests passed (3 release, 2 multi-name
  add, 6 reseed including equal-file donor/target attribution). Joined
  two-receiver reseed used 4 donor listings and 9 metadata acquisitions
  versus 8 and 18 separately.
- **Preview:** the [new regression](../../transfer/sync/tests/streaming_sync.rs#L18380)
  and independent two-file client now report `ConditionalCopyPolicy` in
  either order. Both reject explicit ordinary copy for extent repair.
- **Inventory:** `REQUIRE_API_INVENTORY=1` passed. In an archive, removing
  only the authored `DirectoryManifest` `TryFrom` now fails the check and
  identifies the missing impl.
