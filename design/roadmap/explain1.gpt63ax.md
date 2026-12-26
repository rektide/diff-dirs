---
type: DesignProposal
title: "Explain a reconciliation: what changed, what survived, where did the work go?"
description: "A receiver readout for diff-dirs and JW, tested against two-workspace runs, with a bounded route to selected-root accounting."
resource: /design/roadmap/explain1.gpt63ax.md
status: proposed
generated: { by: "model:openai/gpt-6.3-astra#xhigh", at: "2026-12-26" }
sources:
  - resource: "opencode://ses_d4ee9bc29ffeZC77PK11L8YyXb"
    title: "Ran multi-name add, joined and solo reseeds, reporting counterexamples and a separate public SyncStream client; designed the readout and attribution checks."
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Revision 0: explanation brief, two-file selection refusal and JW report evidence."
  - resource: /design/roadmap/explain0.gpt63a.md
    revision: 50ce6b22d647d9f0ab5dbd1a0f57bb03bb508a87
    title: "Original readout and distinction between selected and visible work."
  - resource: /design/roadmap/multi-tree-v1-0.gpt63a.md
    title: "One donor, many workspaces; scope of the explanation enhancement."
  - resource: /design/architecture/assessment-first-annealing0.gpt63a.md
    title: "The 8 GB refresh question."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    title: "Internal receipts, publication counterexamples and cost constraints."
  - resource: /tree/compare/src/model.rs
    revision: a34c6ee5
    title: "Summary coverage, predicates and path retention."
  - resource: /tree/inspect/src/observation.rs
    revision: a34c6ee5
    title: "Acquisition counters, lane masks and compatible-leaf comparisons."
  - resource: /transfer/sync/src/stream/mod.rs
    revision: a34c6ee5539d905f8aa9f4df72ded2a69afb3d70
    title: "Stream outcomes, selection, child opening and report assembly."
  - resource: /transfer/sync/src/stream/policy.rs
    revision: a34c6ee5
    title: "Keep elision, selection receipts and sharing decisions."
  - resource: /transfer/sync/src/stream/scope.rs
    revision: a34c6ee5
    title: "Direct creation, lazy routes, staged publication and failure accounting."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 75bc2beccec0e2cc77ca83a178458bc3949541b7
    title: "JW qualification, selection counters and ordinary report projection."
  - resource: "file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/lib.rs"
    revision: 75bc2bec
    title: "Creation cohorts, adoption, links and rollback."
  - resource: "file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs"
    revision: 75bc2bec
    title: "Reseed phase boundaries and final donor check."
  - resource: "file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs"
    revision: 75bc2bec
    title: "Text, JSON, native, ordinary and error fields."
  - resource: "file:///home/rektide/src/jj-waltz/docs/reseed.md"
    revision: 75bc2bec
    title: "Refresh contract, recovery and schema 2."
verification:
  scope: "Linux Btrfs, unprivileged, JJ 0.48.0-79319b9b, default-feature release JW, sequential. Small disposable inputs, work counts only."
  method: "Built offline and locked; compared CLI reports and disk outcomes, replayed the ordinary shape separately through JW policies, and checked the jq readout on mixed, repeat, disabled, failure and preview results. Proposed display and new counters are not shipped."
---

# Explain a reconciliation

**Show which workspaces finished, what became visible, and how much
inspection it took.** In a two-receiver replay the refresh installed seven
files and compared five leaves. The repeat installed nothing and compared
**ten**. That's a useful lead for [the 8 GB refresh question](../architecture/assessment-first-annealing0.gpt63a.md#the-opportunity-beyond-this-cutover):
even when writing stops, finding out what to keep can still be a big job.

I'd ship the **receiver readout** as [1.0 polish](multi-tree-v1-0.gpt63a.md#enhancements-and-experimental-track).
It uses returned results. Then try one new measurement: **which selected
roots account for the file count and which for the bytes?** They can point
to different directories. No per-file log, second walk, or extra probe.

[Read a saved run](#read-a-saved-result-today) ·
[Compare the work](#what-the-provider-already-knows) ·
[Build the readout](#the-small-10-contract) ·
[Try root attribution](#the-next-measurement-which-roots)

## What I'd want to see

Proposed rendering of a real `jw reseed a b` result. **Ordinary** means
the selected ignored payload. Here the desired revision was the donor's.

```text
reseed complete · refresh by mtime + size · 2 receivers
a  complete   tracked 2/2 retained   ordinary 3 reflinks (192 B)
b  complete   tracked 2/2 retained   ordinary 4 reflinks (65,728 B), 1 symlink, 4 directories created
ordinary donor, once for the batch: 5 listings, 9 metadata acquisitions, 1 link read
```

On a later run I shortened one large file on **both** receivers and put a
FIFO in `b` under the last root. The command failed. A useful first screen:

```text
reseed failed · ordinary · b: target pkg/idle/block refused at shape, before retirement
a  partial   native established   ordinary abandoned          1 reflink (65,536 B)   finish unstarted
b  failed    native established   ordinary comparison failed  1 reflink (65,536 B)   finish unstarted
```

Both files were back to 65,536 bytes; the FIFO was still there. Only `b`
had the obstruction; neither workspace finished. Preserve the
saved revisions, paths and [recovery instructions](file:///home/rektide/src/jj-waltz/docs/reseed.md#interrupted-refills)
below the short explanation. `pre_retirement` speaks for the affected name,
not its siblings. An abandoned receiver can already have changed.

### Read a saved result today

This works on **execution** output from `jw reseed --format=json`, including
a returned failure. `{}` in an effects column means the reported counters
were zero; `null` means unavailable. Keep counts as decimal strings.

```sh
jq -e '
  def effects: if . == null then null else with_entries(select(.value != "0")) end;
  select(.schema_version == 2 and .command == "reseed" and .mode == "execute") |
  {status, error, refresh_check, postcheck, timings, source_diagnostics,
   receivers: [.receivers[] | {
     name, status, phase, native: .native.state, tracked: .native.manifest,
     adopted: .native.source_state_adopted,
     renewal: (.native.renewal_effects | effects),
     chmod: .native.retained_permissions_set,
     clear: (.native.explicit_clear_effects | effects),
     ordinary: .ordinary.state, finish,
     work: (.ordinary.report | if . then {
       stop: .end, choices: .planned, groups: .applications,
       visible: (.completed | effects), xattrs_conformed, sharing
     } else null end)
   }]}
' run.json
```

Use `error.receiver`, `operation`, `side`, `disposition` and ordered
`secondary` when present; use `unix_bytes_hex` for path identity. A shared
[last donor check](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command.rs#L644-L705)
can fail with every receiver complete. Keep command status. Preview belongs
on a different screen: `--dry-run` declares intent; `--dry-run --inspect`
projects choices against the **current** trees in `.preview.inspection`.
Its [selected roots and would-apply counts](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1532-L1579)
are useful before a run. Running preview just to explain execution would
pay for another walk of a different state.

## What the two receivers tell us

I ran `cargo build --release --locked --offline --bin jw` in `~/src/jj-waltz`
at `75bc2bec`, against provider code `a34c6ee5`. In a disposable non-colocated
JJ repo I tracked `tracked` and `.gitignore` (ignoring `pkg/*/` and `other/`).
Under `pkg/`, `cache/` held a 65,536-byte `p` and `link → p`, `dist/` held
three 64-byte files, and `idle/` was empty.

1. `jw add a b --cow --no-colocate --no-links --copy-ignored 'pkg/*'`
   created both. I checked contents, literal link, empty directory and
   three distinct inodes for `p`. Add printed names and paths.
2. I shortened each dist file in `a` to one byte and removed `b`'s entire
   `pkg/`. From the donor I ran
   `jw reseed a b --from "$PWD" --copy-ignored 'pkg/*' --allow-unbookmarked --format=json`
   (history bypass for this fixture), repeated untouched, then recreated
   each disturbance for a solo run. I checked both payloads and that `a`
   kept `p`'s inode.
3. Each solo `.ordinary.report` **equaled its joined counterpart**.
   Ordinary donor listings / metadata / link reads were **5 / 9 / 1**
   joined versus **10 / 18 / 2** summed solo. That's avoided observation
   work on these inputs. A single report can't say how much was saved.

| CLI ordinary report | `observed.equal / different` | `retained` | `planned / applications` | Visible work |
|---|---:|---:|---:|---|
| a, mixed | 2 / 3 | 6 | 3 / 1 | 3 reflinks |
| b, mixed | 0 / 0 | 0 | 9 / 3 | 4 reflinks, 1 link, 4 dirs |
| Repeat, each | 5 / 0 | 9 | 0 / 0 | None reported |

**Why zero differences for the larger install?** JW increments `different`
on selected branches such as replacements and removals, but not these
creates. The nine choices are three roots, five interior leaves and one
materialized route. `applications` counts returns from the selector with
its effect flag set. [JW increments choices inside the loop](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L644-L860),
before the [provider validates the batch](../../transfer/sync/src/stream/mod.rs#L1095-L1188).
Even a rejected batch can leave [one choice and zero applications](explain0.gpt63a.md#two-files-three-outcomes).
On repeat, nine retained boundaries include the route, three directories
and a symlink. Don't compute a file hit rate or progress from these fields.

### What the provider already knows

I replayed the same payload shapes in a separate Rust client using JW's
`JwOrdinaryObservation` with [three explicit roots](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L401-L448),
`JwOrdinaryEffect` in add then reseed mode, `ReflinkRequired`, soft fail-fast
and two `SyncStream` writers. No native JJ work in this control. Both
`observed` summaries were absent and both `finishes` vectors empty.

| Ordinary replay | Target listings / metadata / link reads | Leaf comparisons | Reflinks | Staged roots published / lazy routes created |
|---|---:|---:|---:|---:|
| Fresh add, each | 1 / 0 / 0 | 0 | 4 | 3 / 1 |
| Mixed a | 5 / 9 / 1 | 5 | 3 | 0 / 0 |
| Mixed b | 1 / 0 / 0 | 0 | 4 | 0 / 1 |
| Repeat, each | 5 / 9 / 1 | 5 | 0 | 0 / 0 |

This is the missing second line for a quiet repeat: **10 comparisons,
18 target metadata acquisitions, no payload installs**. If ordinary time
is high, investigate selection breadth and comparison cost before tuning
clones. If it's low, look at preparation, native work and finish. JW's
`ordinary_ms` spans the cohort; even the [tracked install span is copied
to every participant](file:///home/rektide/src/jj-waltz/refill/engine/src/engine/command/native/listed.rs#L109-L133).
Don't sum those spans, divide them among receivers, or infer time from bytes.
For deeper library measurements [phase diagnostics](../../measure/phases/README.md#recording-rules)
are opt-in; pooled service times can overlap.

Count [acquisition attempts](../../tree/inspect/src/observation.rs#L1262-L1289)
and [compatible-leaf recipe evaluations](../../tree/inspect/src/observation.rs#L4654-L4678),
not syscalls or committed choices. Include work spent on failures or
speculation. The [paired/opaque split](../../tree/inspect/src/observation.rs#L3905-L3911)
is group-wide: `b` alone had 1 paired + 4 opaque listings, joined had
5 + 0. [JW puts all ordinary donor metadata and link reads under paired](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1222-L1247);
cache-hit zeros there are placeholders. Never charge the donor once per lane.

## The small 1.0 contract

Start with a borrowed view of a **returned** `StreamSyncReport`: one
cohort line from `metrics.observation`, one row per bound lane, target
work from `observation.lanes[lane.lane]`. Keep binding identity and mode
from the caller. A bind or run error without a report is its own result.
No new walk option needed. Return **all** supported reasons as independent
facts with their counts. For example, this is a proposed caller view of
the repeat for `a`, using only the raw client result:

```text
control=completed  policy=satisfied  coverage=partial  comparison_summary=unavailable
reasons: excluded_boundaries=3
writer: planned=0  visible=0  retained_permissions_set=0  xattrs_conformed=0
target: listings=5  metadata=9  links=1  xattrs=0  comparisons=5
```

| Question | Rule for the caller |
|---|---|
| Did the job finish? | Keep `LaneOutcome` and `accounting.policy.satisfied` separately. Identify `is_abort()` on failure, explicit `PrunedAtRoot`, and `caller_pruned_children > 0` even on `Completed`. A live `Active` snapshot is provisional. |
| Was it different before application? | For an existing [Summary](../../tree/compare/src/model.rs#L22-L87) return `has_differences()` **and** `is_complete()`. Enumerate non-complete scan state, scoped, excluded, pruned, stopped paired, not assessed, unsupported and unresolved independently. Only `is_clean()` supports “clean under this recipe,” and only before application. Absent summary → unknown. |
| Why only partial coverage? | Report [partial coverage](../../tree/compare/src/walker.rs#L2098-L2129) even with zero pruned children. Report known exclusions and abandoned obligations separately. Without detail don't guess focus vs stopped descent. `last_coverage` on failure may describe an earlier finish. |
| What did we choose? | For a writer use `accounting.planned`: [sealed namespace choices](../../transfer/sync/src/stream/policy.rs#L1550-L1593) plus [attempted lazy routes](../../transfer/sync/src/stream/scope.rs#L1674-L1694). A reader can show [read-only counts](../../transfer/sync/src/stream/mod.rs#L946-L984) even without a full summary. It has no install obligation. |
| What became visible? | Show nonzero [Progress](../../transfer/sync/src/model.rs#L23-L41) by kind, retained permission changes and xattr conformance. Include zero-length installs, removals, link work and directory chmod calls (which can include restoration). Replacements don't imply an extra removal. Bytes are logical, never disk traffic or space saved. |
| What survived failure? | Show published roots, unpublished aborted work, and the [failure receipt](../../transfer/sync/src/model.rs#L425-L478) for each failed lane. Keep side separate from [target disposition](../../transfer/sync/src/stream/policy.rs#L1131-L1167): before retirement, retired and unfilled, installed but verification unmet, published but cleanup failed, or unknown. Never erase credit on error. |

**Two tests for “nothing happened.”** With a surplus file
in `a/pkg/dist`, plain JW printed `ordinary=0` while deleting it; JSON
on the equivalent run had `files_removed=1`. That [text field counts only
reflinks](file:///home/rektide/src/jj-waltz/app/cli/src/refill_report.rs#L782-L803).
With only `user.marker` on `a/pkg/idle`, `--xattrs require-user` removed
the tag: `planned=applications=0`, all `completed` fields zero,
`xattrs_conformed=1`. [Metadata has separate credit](../../transfer/sync/src/stream/scope.rs#L2933-L2951).
Say “no reported ordinary effects” only for a satisfied, measured zero;
on failure show the returned work and disposition, even at zero. With
parallel siblings that work needn't be a serial prefix.

### Where to land it

1. **diff-dirs:** implement the view first as a consumer example over
   [existing reports](../../transfer/sync/src/stream/mod.rs#L303-L392).
   Use predicates and borrowed counts, with cold-path receipt conversion.
   Don't enable `collect_observed_summary` for this: it can [retain paths](../../transfer/sync/src/stream/mod.rs#L1978-L2039).
   `report_snapshot()` [clones state](../../transfer/sync/src/stream/mod.rs#L1784-L1876);
   don't poll it to reconstruct events. Promote a shared helper if the
   example and JW need the same rules.
2. **JW reseed:** improve plain labels now. At [projection](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L1249-L1339)
   pass through target work, provider choices, routes, publication and
   failed-lane details before reducing to one command error. Use an optional
   `ordinary.report.provider` object in [schema 2](file:///home/rektide/src/jj-waltz/docs/schema/refill-v2.schema.json#L115-L140);
   keep old fields and decimal strings. JW's `observed` is a selector tally,
   not `Summary`: `scoped` is set true, `stopped_paired` set zero, early name
   pruning bypasses its `excluded` counter. The CLI repeat reported nine
   retained and zero excluded; the provider replay had **zero** policy
   retentions and **three** exclusions. Equal keeps aren't [preservation
   exceptions](../../transfer/sync/src/stream/policy.rs#L2366-L2392). Don't
   merge or rename these two sets of counters as though they were the same.
3. **JW owns workspace conclusions.** Show explicit clear separately.
   [Tracked coverage](../../transfer/sync/src/listed/walker.rs#L1461-L1506)
   requires successful completion, installed + retained = desired, and
   retired = obsolete. Check adoption, establishment and finish too. A
   later restore to another revision can change what the donor installed.
   Ordinary failure stops before finish; reseed is forward-only.
4. **JW add:** carry the already produced [tracked outcomes](file:///home/rektide/src/jj-waltz/transfer/workspace/src/lib.rs#L179-L235)
   and [ordinary cohort including diagnostics](file:///home/rektide/src/jj-waltz/transfer/workspace/src/transfer.rs#L114-L170)
   through the [lifecycle adapter](file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/ignored.rs#L264-L275).
   Save every lane before propagating an error. Show transfer work **and**
   final creation or rollback per workspace; preserve cleanup failures.
   With a missing required link, I'd report `add failed at links; payload
   transferred; x and y rolled back`. I checked both new paths and
   registrations were gone. [Rollback can itself fail](file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/lib.rs#L836-L927).
   Add has [its own text result](file:///home/rektide/src/jj-waltz/app/cli/src/cli.rs#L781-L807);
   it doesn't emit reseed JSON.

## The next measurement: which roots?

I gave `pkg/x/f` and `pkg/y/f` 64 bytes each. I shortened only `x/f` in
`a`, only `y/f` in `b`. Both repairs worked. Their **entire ordinary
reports were identical**. No formatter can recover the responsible root.
An unmatched pattern in the first fixture gave one donor listing and a
satisfied zero-work report; disabled gave no report. A zero-work report
alone doesn't tell me whether my intended cache was selected.

Start opt-in, inside JW's **existing selector**, with one tally per
receiver. For each donor regular file with a successful choice, classify
once: keep content (including in-place tag work), create, replace (including
collapse), or renew despite equality. Record count, known donor logical
bytes and count of unknown lengths per class. Keep symlinks, directories,
removals and metadata separate. Count `Search → SelectedMirror` choices
and first selector visits at the root separately. A refusal can prevent
that visit. Label this a **choice prefix** on failure.

Expected breakdown for the first fixture, **from fixture knowledge**, not
additional fields read from JW:

| Receiver / root | Keep regular content | Choose installation | Fixture context |
|---|---:|---:|---|
| a / cache | 1 · 65,536 B | 0 | keep link |
| a / dist | 0 | 3 · 192 B | replace |
| b / cache | 0 | 1 · 65,536 B | create dir and link |
| b / dist | 0 | 3 · 192 B | create dir |
| a and b / idle | 0 each | 0 each | empty; keep dir in a, create in b |
| b / routing | — | — | create `pkg/` once |

`a` chose to install **3/4 regular names (75%) but just 192/65,728 donor
logical bytes (0.29%)**. Use all four decision classes as the denominator;
only quote shares for a finished scope, known lengths and nonzero denominator.
I restored donor mtime on a one-byte `x/f` against a 64-byte donor.
With `--refresh-check mtime`, JW kept it. The two receivers again had
identical reports. “64 donor bytes matched by policy” cannot mean “64 bytes
present on the receiver.”

Use only [already visible attributes](../../tree/inspect/src/observation.rs#L1292-L1318)
under the [lane's demands](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L376-L398).
Accumulate locally, merge once per group including on early error. `keep`
[elides the slot](../../transfer/sync/src/stream/policy.rs#L2366-L2392);
walking sealed operations later loses those lengths. Use the actual branch,
never repeat a decision. If [sharing was requested](../../transfer/sync/src/stream/policy.rs#L676-L729),
retain privacy, map verdicts (including unknown and vacuous), attempts,
installs and verification separately. Repair installs overlap progress.
Disabled or missing evidence says nothing about extents.

### How far to take attribution

For a human, rank roots by **one named measure** (regular decisions or
known bytes chosen for installation). Keep K winners with native-path tie
breaks; fold the rest into `other`. Pin a known failing root once. Never
guess it from the last successful choice. A caller wanting every row must
explicitly pay for that output.

For choices alone, the [inherited root](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L162-L180)
is enough. Outer selection absorbs nested matches. In the [current
depth-first walk](../../tree/compare/src/walker.rs#L2076-L2085), start a row
on the first selector visit, even for an empty root. Flush it on the
next root for that lane or at return. Reuse path buffers for one active
row plus K winners per lane. Keep the root's own directory choice in the
parent's aggregate; only attribute interior decisions here. Report
chosen-but-unvisited totals without building rows for pending siblings.
This needs no writer callback.

**Visible work by root needs more than selection.** Prototype an internal
root result at the writer boundary before proposing a public callback.
For JW's routing-only parents, combine the root's **own opening effect**
with its subtree receipt after finalization or cleanup. Direct creation
[credits the parent](../../transfer/sync/src/stream/scope.rs#L2074-L2121);
copying just the child's final counters loses the directory, especially
`idle/`. Capture that specific delta, leaving parent chmod and lazy route
credit with routing. [Stage publication](../../transfer/sync/src/stream/scope.rs#L3109-L3140)
can precede a cleanup error. Consume [failure and unwind results](../../transfer/sync/src/stream/mod.rs#L1621-L1757)
too. Under an unpublished ancestor defer visible credit to that owner.
Never infer root work by subtracting lane snapshots.

## Proof before promotion

- Replay the two CLI fixtures and the raw client, reversing receiver order
  and comparing solo runs. Check bytes, symlink text, empty roots, metadata,
  receiver identities and rollback independently. Include a failed selection,
  an abandoned peer with real writes, [caller pruning vs exclusion](../../transfer/sync/tests/streaming_sync.rs#L14371-L14428)
  and [stopped descent](../../transfer/sync/tests/streaming_sync.rs#L16903-L16926).
  Exercise sequential and pooled execution; preserve actual partial results.
- For root effects extend [RFC2's three controls](../architecture/rfc2-acceptance0.gem4ch.md#1-five-binding-refinements-to-rfc2):
  [discarded child](../../transfer/sync/tests/streaming_sync.rs#L6126),
  [rename then cleanup failure](../../transfer/sync/tests/streaming_sync.rs#L6233),
  [one shared ancestor](../../transfer/sync/tests/streaming_sync.rs#L6366).
  Require `shown + other + routing = lane` per visible counter, even on
  failure. At terminal return provisional is zero; local = visible +
  unpublished aborted in [scope units](../../transfer/sync/src/stream/scope.rs#L347-L390).
- Check the [fast-path budgets](../performance-safety/README.md#performance-rules)
  for baseline, readout and opt-in profile with [stream-guard's separate
  allocation and trace controls](../../perf/operation/src/bin/stream-guard.rs#L1-L13).
  Require identical decisions, acquisitions and effects, no new filesystem
  work, no new per-entry allocations or path retention. Vary admitted and
  rejected width, empty roots and receiver count separately. Check peak
  handles, bytes and counter overflow; invalidate diagnostics rather than
  change execution. Defer speed claims to matched runs on a quieter host.

**Decision left:** are ranked *choices* enough, or do users need visible
per-root receipts on interrupted runs? I'd ship the receiver view either
way, trial choices first, and let that answer determine the writer API.
Continuation remains experimental and outside this readout.
