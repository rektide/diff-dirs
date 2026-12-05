---
type: Experiment
title: Can we forget a directory when we finish it?
description: Live route admissions in a fresh jj-waltz add and a clean reseed, with uncached timing and serial scope-retention replay.
resource: /design/observation/route-lifetime0.sol62xh.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#xhigh", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc7f7a21ffer7aaM4VcjmhaFL"
    title: Traced real JW route requests and returns and compared retention and observer controls at two scales
  - resource: /perf/experiments/routes/README.md
    title: Reproduction, diagnostics switches and replay definitions
  - resource: /design/observation/returns0.sol61h.md
    title: Observation ownership, recursive finish and actual JW entry points
  - resource: "https://github.com/ezracerpac/jj-waltz/blob/644c20e33ddb36ef69b0912822c37d376bc009af/transfer/workspace/src/streaming.rs"
    title: Pinned ordinary-cohort caller, shared SourceSession and ordered application
  - resource: "file:///home/rektide/src/jj-waltz/.test-agent/add-scaling/index-RwBM43/README.md"
    title: Earlier full-table versus ordered invalidation and no-cache matched observations
  - resource: "file:///home/rektide/r/opencode/logs/2026-12-01/phase2-jw-contention0.glm53m.md"
    title: Original contention triage and consumer route-admission context
---

# Can we forget a directory when we finish it?

In the measured serial fresh add, routes of completed opaque source and
destination directories were never consulted again. A replay that retires
them after recursive finish removes no hit, and the peak remains
unchanged: a wide parent has already admitted all its source children before
entering the first. Clean reseed sheds its route index every comparison
group, long before many logical ancestors return. Its largest index is also
a wide-parent observation, retaining both sides' lookahead. The evidence
supports examining admission of unentered children separately from retirement.

## Which facts were needed?

| Actual boundary | Caller needs | Current acquisition |
| --- | --- | --- |
| [Paired add inspection](/tree/inspect/src/roots.rs); [coordinated reseed validation](/tree/compare/src/coordinated/mod.rs); [opaque inspection and source-route re-admission](/tree/inspect/src/shared.rs) | Real no-follow directory ancestry; success, missing or refusal as applicable | One ordered index entry per attempted prefix, storing `Result<Arc<Metadata>, Arc<Error>>`. Target child directory metadata already acquired for inspection can seed an admitted route; retained donor facts cannot install a new certificate. |
| [Effect publication](/transfer/sync/src/kernel.rs) | Parent route/kind and a separate live destination leaf existence/kind observation for the grant | Parent route uses the index; final leaf uses its own `symlink_metadata`, outside the route counters. Source data, prepared descriptors and reflinking do not use that index. |
| [Containing scope and stage arena](/transfer/sync/src/kernel.rs) | Mode/permissions at the selected directory; all earlier prefixes only need route/kind | The first write lease and arena repair read endpoint permissions. The lease carries original mode through cleanup; it does not need to retain a full route entry to restore that mode. |
| [Listed tracked work](/tree/inspect/src/declared.rs) | Fresh add's tracked clone uses `NoCheck`; clean native guard checks kind and device, plus root inode. An absent container can need donor permissions; it did not in this clean run. | The native guard requests actual attributes through the generic interface; the observed checks consume identity fields. Route lookup returns full metadata regardless. Actual tracked leaf metadata, exact-name observations and separate root-binding facts are outside route counts. |

The paired add inspection and its main effect epoch are independent. The
effect epoch lives through `Applier::run`. Its marked opaque frames cover
inspection, children, staging cleanup and mode finalization; publication
re-admits the containing directory while that scope is live. Filesystem
mutations still invalidate both ends of a rename and their parents. Directory
contents and source execution facts do not become route cache entries merely
because the same operation needs them.

For clean ordinary reseed, postorder compare returns are distinct from
each short-lived lookup epoch. The ordinary caller uses one shared
`SourceSession`, then would apply ordered pending lanes one at a time;
there were **zero** ordinary applications. The separate tracked listed call
still runs. None of these one-receiver traces observes a second receiver's
reuse, an application cohort, suspended/restored work, or how a different
retention policy would interact with parallel child scheduling. SourceSession's
bounded observations are separate from indexed routes.

## Measurement boundary

Both workloads used owned Btrfs fixtures: 750 and 1,500 packages, eight tiny
nonempty leaves per package and one tracked `.gitignore`. Each row ran on
a new receiver, then clean reseed on that receiver. Warm local measurements
include process start, JJ subprocesses and native work in command wall/CPU;
the clean ordinary-phase milliseconds come from the JW report. Setup,
integrity checks and fixture cleanup are outside timing. There was no
kernel-cache reset, CPU isolation, large-donor replay or operator workspace
mutation. Exact builds and commands are in the [experiment guide](/perf/experiments/routes/README.md).
The starting point was `f7893927` (ordered prefix invalidation). The results
here don't remeasure the old full-table scan or the original lock incident.

## Live reads and replayed retention

Cells below are **no-follow route reads / peak indexed route entries** for the
named epoch role. `Whole` and `none` are live counts. Finish and active are
counterfactual replay counts within the existing epoch boundaries; active also
skips retaining unentered routes. Counts are entries, including any stored
errors, rather than allocated bytes or process RSS.

| Role | Packages | Route requests / component attempts | Whole | None | Retire at finish | Active only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Fresh add, effect | 750 | 9,758 / 127,591 | 9,017 / 767 | 127,591 / 0 | 9,017 / 767 | 9,768 / 18 |
| Fresh add, effect | 1,500 | 19,508 / 255,091 | 18,017 / 1,517 | 255,091 / 0 | 18,017 / 1,517 | 19,518 / 18 |
| Clean reseed, ordinary comparison | 750 | 8,269 / 97,704 | 13,541 / 1,515 | 97,704 / 0 | 13,541 / 1,515 | 13,541 / 17 |
| Clean reseed, ordinary comparison | 1,500 | 16,519 / 195,204 | 27,041 / 3,015 | 195,204 / 0 | 27,041 / 3,015 | 27,041 / 17 |

At both sizes there were **zero observed first revisits after the recorded
finish**, and retiring finished effect scopes added zero reads. On fresh add,
the active-only replay increased reads by 751 or 1,501, all former hits when
the source directory entered its own scope. The destination routes still had
15,005 actual reads in the larger effect run; 13,502 were same-epoch rereads
after invalidation, with the coordinate still current or an active ancestor.
Source routes had 1,503 reads, staging 1,500, and shared physical prefixes
just 9 reads for 175,572 component attempts. Across sides, 3,003 endpoint
requests used permissions and 16,505 used only route/kind. This is heavy
reuse of *live* ancestry, not evidence of reuse after finish.

Clean ordinary reseed had 753 or 1,503 lookup epochs. At the larger scale
24,026 actual route reads repeated a coordinate looked up in an earlier
group: 13,518 shared-prefix reads, 9,006 on live logical ancestors, and 1,502
on newly current coordinates that had been looked up before their first
enter. The widest group alone admitted 1,500 unentered source directories
and seeded 1,500 destination child routes from separately acquired metadata.
That last insertion does not itself perform a route read. Retiring at
logical finish cannot change a group index that has already dropped.

The active-only process-wide replay peak for fresh add was 23 at either
scale (the separately scoped paired inspection can coexist with the effect
epoch); the role-local effect peak was 18. In clean reseed both peaks were
17. The whole-index process peak equaled the named role's peak in all four
cases. These are replayed simultaneous index sizes, validated against
actual largest-per-epoch counters for the whole policy.

## Timing and observer cost

Whole-command fresh add seconds and clean ordinary reseed milliseconds,
median of five trials per cell:

| Packages | Command interval | Plain | Counters off | Counters on | Uncached | Uncached + counters |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 750 | Add wall (s) | 0.839 | 0.863 | 0.892 | 0.773 | 0.748 |
| 1,500 | Add wall (s) | 1.327 | 1.333 | 1.387 | 1.179 | 1.190 |
| 750 | Reseed ordinary (ms) | 226 | 221 | 237 | 240 | 241 |
| 1,500 | Reseed ordinary (ms) | 683 | 697 | 701 | 728 | 734 |

Uncached add was faster in all five same-block comparisons at each size despite
issuing roughly 14 times the route reads. At 1,500 packages it spent less
command user CPU (median 0.314 vs 0.603 s) and more system CPU (0.788 vs
0.649 s). Uncached clean comparison was slower in all five ordinary-phase
pairs at each size. The clean phase and the mutating whole command are
different timing intervals. Neither replay policy was timed.

For the whole policy at 1,500 packages, the median paired change from enabling
counters in the same binary was +1.2% add wall (−6.0% to +6.6%) and +2.6%
clean ordinary (−2.0% to +9.0%). At 750 packages those medians were −2.0% and
+2.8%. With the uncached policy, the paired medians at 1,500 were +0.6% and
+0.8%; one add took 23.6 s wall with about 1.0 s combined CPU time and is in the
raw data. These are noisy observer controls, not a claim that counters are
free. Plain versus counters-off had no consistent wall penalty across the
two scales.

The two traced 1,500-package adds took +3.0% and +15.2% wall versus their
counts-only peers and streamed 17.8 MB each. The two clean ordinary pairs were
−0.1% and +5.0%, with 7.7 MB each. At 750 packages, clean trace cost was +7.1%
and +7.7%; add wall varied sharply, including a 4 s trace trial with under
1 s CPU. Use the trace for attribution and replay, and use the matched
counter-off commands for policy timing.

Raw evidence: [timing rows](/perf/experiments/routes/results/timing.csv),
[trace timing rows](/perf/experiments/routes/results/trace-timing.csv),
[live counters](/perf/experiments/routes/results/counts.tsv),
[build and environment](/perf/experiments/routes/results/run.json), and
replay by workload:
[750 add](/perf/experiments/routes/results/750-add.json),
[1,500 add](/perf/experiments/routes/results/1500-add.json),
[750 reseed](/perf/experiments/routes/results/750-reseed.json),
[1,500 reseed](/perf/experiments/routes/results/1500-reseed.json).

## Verification

The ordinary matrix ran five rotations of five modes at both sizes: 50
fresh adds and 50 clean reseeds. The separate counter/trace matrix ran two
rotations of two modes at both sizes: 8 fresh adds and 8 clean reseeds.
Each of the eight traces reproduced all its live whole-index totals and
per-epoch peaks, with identical results across repeats. The counter-only
and uncached observations matched the corresponding replayed request/read
counts, including the non-payload epoch roles. All receiver integrity checks
and JW clean inspection and effect assertions passed.

The inspect, compare and sync packages passed 225 default tests and 269 tests
with `route-experiment`, `parallel` and `phase-histograms` forwarded through
`diff-dirs-transfer-sync`. The uncached control test explicitly checks a
symlink immediately before `..` and verifies that already acquired directory
facts leave its index empty. Clippy covered all targets of the three packages
with those features and warnings denied.

## What this settles for the next experiment

The relevant lifetime boundary for streaming effects is the last scope user,
including cleanup and any joined child, rather than the moment an immediate
directory plan returns. Retiring there is consistent with these traces,
but preventing the early fanout peak would also change what an inspection
admits into the route index before recursion. The experiment keeps every
admission and separates the retention decision.

Failure cleanup, opaque replacement's staged publication, multi-lane cohort
and listed recursion, split calls and restoration need their own scope and
invalidation evidence before generalizing. A separate question is whether
re-acquiring active ancestry in each clean group is useful; moving already
admitted facts across those current epoch boundaries would be a different
reuse contract. No cache policy is selected here.
