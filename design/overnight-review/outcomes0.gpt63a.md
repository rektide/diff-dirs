---
type: Review
title: "What can I ask these trees, and which answers can I act on?"
description: "Round 0 C: cross-tree decisions, focused coverage, sync outcomes, consumer adoption and a denominator check on the overnight figures."
resource: /design/overnight-review/outcomes0.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d84c28a3bffeATssPMl80g2mw5"
    title: "Independent outcomes review, public-API counterexamples, traces, layout checks and consumer comparison."
  - resource: /design/overnight-review/README.md
    title: "Shared brief and question C."
  - resource: /README.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Default comparison and coverage contract at the review tip."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Morning claims under review."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    revision: 2ee56d7ff04ff6674e9c139143b404f02ae92a28
    title: "Commissioned gates."
  - resource: /design/architecture/post-013-fronts-response0.gpt63a.md
    title: "What a smaller walk can establish and the three receipt cases."
  - resource: /design/architecture/assessment-first-zoomed-out0.gpt63ax.md
    title: "Drive and layer questions."
  - resource: /design/architecture/assessment-first-annealing1.gpt63a.md
    title: "Inherited failure cases and proposed checks."
  - resource: /design/execution/correspondence-013-findings0.gem4cm.md
    revision: 9b44c473
    title: "Pre-promotion example controls."
  - resource: /design/performance/cutover-log0.gem4nh.md
    revision: eb54db01
    title: "Entries 8–12, methods and reported aggregates."
  - resource: /perf/operation/src/bin/stream-guard.rs
    revision: eb54db01
    title: "Fixtures, counters, timing and allocation boundaries."
  - resource: /perf/results/assessment-first-013/README.md
    title: "Earlier JW command study, paired trials and separate traces."
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs"
    revision: 773e72d5cec4e095f2bdb8dd6f74f873afb1eddd
    title: "Consumer follow-up during review, distinguished from the overnight baseline."
  - resource: "file:///home/rektide/src/jj-waltz/design/performance/after-cutover0.gpt63a.md"
    title: "Native-query opportunity and limits of attribution."
verification:
  method: "Source and test review, offline Linux debug runs on isolated Btrfs trees, strace, rustc type layouts, paired CSV recomputation and two JW adapter checks."
  scope: "Provider f0c6a150 to ecaee572 (code eb54db01). Focused checks and exceptions below; no new release timings or whole-command JW run."
---

# Ask a smaller second question. Keep its answer small too.

**Try the cross-tree reader now. Trust the ordinary mirror's new accounting
for the cases below. Hold off on treating a focused run as proof that a
workspace is clean, or on enabling attribute repair across hardlinks.**
I got successful reports for both a missed extra file and an attribute that
was wrong on disk.

Suppose you're combining an SDK, a compiler and a sysroot. The compiler
ships a file named `include`; the SDK ships `include/sdk.h`. That's a conflict
before reading a byte. Two layers also ship `lib/libz.so` and two ship
`lib/libstdc++.so`. **Which collisions really need a decision?** Ask for
exact bytes only on those two paths. In the [runnable demo](../../examples/correspondence/src/main.rs#L188-L232)
I got identical zlib, different C++ runtimes, and no need to open the
three single-owner files. The first pass listed eight peer directories. The
second did two comparisons and no directory listings. That's a useful
inventory and conflict report; choosing the runtime and building the combined
tree are still your job.

Run `cargo run --offline --manifest-path examples/correspondence/Cargo.toml`
for the small generated trees. This is library and example functionality;
the [ordinary CLI](../../README.md#cli-thin-wrapper) still compares two
trees using size and mtime for regular files. One of the example's wrong
copies passes precisely that check.

## 1. Two reasons to withhold a success certificate

### Same files, three different answers about coverage

**Demonstrated, high confidence; new interaction between Waves 3–4 and
continuation.** Both roots have identical `docs/a` and `zzz/z`; only the
target has `docs/local`. Start with `PhysicalSubtree` at `""`, narrow `docs`
to `Focused([endpoint("a", true, true)])`, and use `ObserveAll::including_one_sided()`
with `exact_bytes()`, default mirror effects and `collect_observed_summary`.
The extra file is correctly outside the request. It survived every run.

| Same question via `QuiescentSync` | Final `last_coverage` | `observed.is_clean()` |
| --- | --- | --- |
| Writer, uninterrupted | `Partial { pruned_children: 0 }` | false |
| Read-only lane, uninterrupted | `Partial { pruned_children: 0 }` | **true** |
| Writer, pause after four steps, resume unchanged | **`Complete`** | no summary |

The fourth step enters `zzz` after `docs` finished. No policy switch, modified
checkpoint or concurrent edit. The [walker folds the child's partiality into
its parent](../../tree/compare/src/walker.rs#L1740-L1763), but [restore](../../tree/compare/src/walker.rs#L1301-L1313)
reconstructs focus from the parent's own input. That parent was physical.
The [checkpoint](../../transfer/sync/src/stream/checkpoint.rs#L716-L757)
also resets `observed` and saves no accumulated focus bit. Independently,
[read-only finish](../../transfer/sync/src/stream/mod.rs#L1095-L1142)
doesn't mark the summary scoped like writer finish does. And both collected
summaries named `diff-dirs.stat-key` for my exact-byte walk:
[bind hardcodes it](../../transfer/sync/src/stream/mod.rs#L573-L582).

**Demand:** use this fixture as a three-way regression, including a pause
after *each* finish. Persist accumulated partiality; fold scope for both
lane types; describe the actual predicate or withhold a single identity for
mixed recipes. Explicitly define summary retention over pause. Until then
carry your request and its exclusions separately. This doesn't implicate a
normal whole-root `walk()` or establish an unwanted delete.

### Required attributes can oscillate forever

**Demonstrated, high confidence; opt-in xattrs, Linux Btrfs.** Two donor
files contain identical bytes with identical mtimes but `user.probe` values
7 and 9. The corresponding writable target names hardlink one inode, initially
7. With `Require(UserOnly)` on both effect and writer, successive passes
reported `Completed`, `policy.satisfied=true`, one conformance each. Reading
back the names gave **9/9, then 7/7**. An additional link outside the target
also changed. Stable paths and no symlinks.

[Equal leaves are repaired in place](../../transfer/sync/src/stream/policy.rs#L1853-L1877);
[the link-count check](../../transfer/sync/src/stream/scope.rs#L2798-L2835)
only guards a permission retry. [Satisfaction follows the lane outcome](../../transfer/sync/src/stream/mod.rs#L1267),
not readback. Refuse shared-inode writes or privately replace before
conformance; test both names, the outside alias and a quiet second run.
Also settle who asks: with **only** `MirrorEffectPolicy::with_xattr_policy`
I saw the leaf repaired and the root left at 4 instead of 3. [Root binding](../../transfer/sync/src/stream/mod.rs#L387-L433)
reads `ScopeOptions`; [selection](../../transfer/sync/src/stream/policy.rs#L1673-L1681)
can override it. Single-inode file and directory repair, including stale-key
removal and mode restoration, has [real positive evidence](../../transfer/sync/tests/streaming_sync.rs#L6862-L6977).

## 2. What I would use today

**Refresh a known region of two workspaces.** Route through `docs` and reopen
it physically. The [two-receiver test](../../transfer/sync/tests/streaming_sync.rs#L4934-L5006)
updates `a`, adds `new.txt`, leaves B's `cache/local` alone and counts one
donor and two receiver listings. A [blocking intermediate leaf](../../transfer/sync/tests/streaming_sync.rs#L5011-L5150)
is refused in the tested routing case. Price this as lookups plus everything
enumerated under `docs` plus evidence and writes. A million siblings under
`docs` still matter. A donor-only change list can't tell you whether B
acquired `cache/local`. For a whole disposable mirror use `mirror`; for
keeping target-only extras use `update`.

**Read the report in three units.** In the [mixed facade fixture](../../transfer/sync/tests/facade_and_semantics.rs#L412-L486)
seven immediate divergent names become twelve planned operations after
opening one-sided interiors. `completed` describes physical work. A clean
repeat plans zero; initialization has no paired observation. All three
[required receipt sequences](../../transfer/sync/tests/streaming_sync.rs#L5278-L5712)
passed here: five local completions discarded with zero visible; four visible
despite a failed wrapper cleanup; one shared `packages` creation in either
order. This is stronger than counting successful returns. It isn't rollback.
[Listed publication](../../transfer/sync/src/listed/walker.rs#L242-L289)
preserves a collider with kernel no-replace where supported; the documented
[unsupported fallback](../../transfer/sync/README.md#complete-desired-and-owned-manifests-reconcile_listed) still needs a
stable tree.

**Keep the hardening.** The checked-collapse refusal, retained-directory
permissions, donor overlap and pinned-prune cases passed. So did the
[three-process replay and busy cases](../../examples/reconcile/tests/process.rs#L187-L277):
a hard budget can make **zero** progress before a pinned child; allow draining
or unbounded work to advance. Unexpectedly pinned work can supersede the
cursor. [Frozen-policy validation remains deferred](../../transfer/sync/src/stream/checkpoint.rs#L500-L537).
These are specific fixes to inherited problems, not closure of every
continuation question.

**Use peer rows as evidence of exposure.** [Peer binding](../../tree/compare/src/walker.rs#L930-L985)
really removes a dummy donor probe. A row containing only A proves B's absence
only with independent coverage. [Linker](../../examples/correspondence/src/linker.rs#L423-L471)
checks required failures and route declines; [tests](../../examples/correspondence/tests/linker.rs#L103-L182)
distinguish absence, pruning the name or an ancestor, and optional vs required
failure. Its claim is conservative: even a declined sibling can weaken it.
In the larger [contested-only test](../../examples/correspondence/tests/linker.rs#L184-L262)
I traced eight read-only opens on three contested names, **none** on 50
unique files. Four comparisons among three layer pairs; the reference
license is opened twice. `108 B` is a [logical estimate](../../examples/correspondence/src/lib.rs#L116-L136)
of twice the file lengths, not disk traffic; early mismatch can cost less.
Round one's byte field is [literally zero](../../examples/correspondence/src/linker.rs#L473-L486).
The trace, not that assertion, tests the opening claim.

**Pick a pair, with limits.** The [independent seven-subset oracle](../../examples/correspondence/tests/pick_two.rs#L229-L305)
and three input orders support the small project-tree example. Mixing files
freely, A+C need just `common/calibration` (1 B). One base per project,
A+B also need `south/night` (6 B total). Withhold A's `north/night` and
`south/day`; only the latter needs a second look here. Nine comparisons
instead of ten overall. The [post-unplug test](../../examples/correspondence/tests/pick_two.rs#L430-L527)
really removes the candidates and seeds both supplements from the remaining
master. Its free-mixing verifier uses expected master bytes to select a good
copy from snapshots. That proves existence; a field reader still needs the
witness masks to avoid A's wrong `north/night`. The demo's unplug phase uses
the **full** survey; the [separate sparse test](../../examples/correspondence/tests/pick_two.rs#L628-L655)
updates a spool and extracts paths but doesn't unplug and seed in that run.

Two **reproduced specimen limits**, not core walker defects:

* “Only comparisons that can change the winner” is too strong. In project
  `p`, C alone has a 100 B anchor, A has `y` (20 B) and `z` (1 B), B has
  `x` (10 B) and both withheld candidates `y,z`. Free mixing, pick two:
  AB loses, AC costs 10, BC costs 0 or 1 if `y` matches, 20 or 21 otherwise.
  **`z` cannot change the winner**. [The collector](../../examples/correspondence/src/pick_two.rs#L384-L410)
  requests both (two comparisons, 42 logical bytes). It tests whether a
  contender's *price* can move. Label it conservative or separate winner
  sensitivity from subsequent construction; exhaust small unknown assignments.
* Add a master-root `readme` missing everywhere. `OneBasePerProject` quotes
  and settles, then `supplement` returns `CorruptSpool("missing project base
  for \"\"")`. [Root costs](../../examples/correspondence/src/pick_two.rs#L799-L815)
  have no [base assignment](../../examples/correspondence/src/pick_two.rs#L375-L382)
  for the [spool lookup](../../examples/correspondence/src/pick_two.rs#L628-L638).
  Restrict the example to project directories up front or model a root project
  through pricing, residuals and reconstruction.

## 3. What the numbers buy

**Reported controls, not my timings.** [Entries 8–12](../performance/cutover-log0.gem4nh.md#entry-8--slice-5a-diff-dirs-0130-whole-engine-cutover--complete-legacy-retirement-2e2ec856)
start at `2e2ec856`, **not** polished `f0c6a150`; even the compiler hash
changes (`bdf712ee8` → `0d885462f`). [stream-guard](../../perf/operation/src/bin/stream-guard.rs#L440-L530)
times invocations, not fixture construction. Eight rotated release rounds
give median/range; a separate two-round Rust allocator build reports median
requests and bytes, maximum peak live delta, not RSS. Counters shown are
the last sample. No matched release comparison across the requested endpoints
here. Three consequential corrections:

1. **Less waste, still linear.** At 512 rejects, 8,154 → 2,838 requests is
   real as a whole-arm comparison. At fixed 32 payload files, Entry 12's
   [64 → 4,096 rejects](../performance/cutover-log0.gem4nh.md#entry-12--post-annealing1--opt-in-xattr--pairwise-btrfs-sharing-yqoqutxx)
   cost 1,040 → 17,180 requests, ~750 requested bytes per extra **pair**,
   0.33 → 2.55 ms, with 33 metadata acquisitions per side throughout.
   The [admission code](../../tree/inspect/src/observation.rs#L3711-L3791)
   avoids rejected cells; listing and sorting remain. Four requests per pair
   is a steady **nonzero** slope. The global counter can't attribute exactly
   zero to a crate; CPU and peak handles requested in Wave 3 aren't in these
   tables. Measure those and a listing-only baseline before claiming the gate.
2. **Better row reader, not a 4.26× faster walk.** [Wave 2](../execution/correspondence-013-findings0.gem4cm.md#33-20-tree-sparse-vs-dense-row-cursor-probe-ratio)
   counted 2,120/220 heads. I reproduced 498/220 slots (2.26) on that shape,
   the source of 4.26×. [766/380](../../perf/operation/src/bin/stream-guard.rs#L1553-L1588)
   is a *different* shape: 16 unique + two common files + `pkg` per peer.
   With the original 20 × 10 disjoint files, simply interleaving names
   (`fNN_lNN` instead of `lNN_fNN`) gave **1,130/220 = 5.14**; identical
   names gave 220/220. The [heap counter](../../tree/inspect/src/observation.rs#L1393-L1495)
   counts selected probes/comparisons, not every slot load, sorting, or the
   [earlier scan of active heads](../../tree/inspect/src/observation.rs#L3626-L3660).
   Compare whole census CPU on all three orders before predicting scale.
3. **Disabled is cheap, not free.** Entry 11 → 12 clean-wide `stream_a`:
   same 164,039 requests, **+262,540 requested bytes**, +262,304 peak;
   `mirror_a` and `stream_ab` each add one request. These entries combine
   several changes. On x86-64 nightly `0d885462f`, `cargo rustc -p
   diff-dirs-tree-inspect --lib --features parallel -- -Zprint-type-sizes`
   at polished / `d62b2b81` / tip gave `AcquisitionCell` **200/200/208 B**,
   `Demand` 2/2/3, `EntryView` 376/376/424. The whole-arm delta divided
   by 16,386 cells is about 16 B, **not** the cell's own growth. Views needn't
   all be live. [Unix libc](../../tree/observe/Cargo.toml#L8-L16) also became
   unconditional; `cargo tree` contradicts the [std-only promise](../../README.md#embedding).

The [64-file trace](../../perf/operation/src/bin/stream-guard.rs#L1758-L1808)
checks zero `statx` on **one parent**. All targets are absent, so it cannot
exercise sharing on equal pairs. I separately traced an equal 32 KiB pair
with `file-comparison` compiled in: disabled gave zero FIEMAP and xattr calls;
enabled sharing probed both files. That's credible narrow evidence, not a
zero-CPU guarantee.

**Keep sharing experimental.** The [live test](../../transfer/sync/tests/streaming_sync.rs#L7222-L7548)
passed here, including private-inode repair, a 4 KiB partial overwrite and
a quiet repeat with `ReflinkRequired` and unknowns kept. [Sharing selects
renewal](../../transfer/sync/src/stream/policy.rs#L1821-L1855); the writer
[defaults to Copy](../../transfer/sync/src/stream/scope.rs#L153-L169).
My default writer used `copy_file_range`, reported one copy and no `FICLONE`;
the next pass stayed quiet here. A successful renewal alone doesn't prove
sharing. A 64 B inline pair with `Unknown → Renew` renewed on **both**
successive required-reflink runs. Neither logical shared bytes nor clone count
measures freed disk space. Before adoption, count verdicts by file **and**
byte on representative payloads, re-probe repairs and measure repeat writes.

## 4. Who benefits yet?

**JW is a real RFC1 consumer; the new reading programs are examples.**
At handoff, archived JW `423b7918` against this provider failed my offline
adapter check with ten missing `Demand.xattrs` initializers, even though
both say `0.13.0`. During review [JW `773e72d5`](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs)
landed the checked source (`..Demand::NONE`, lines 384–391; actual paired
and opaque counters 1180–1188, `is_abort` 1238, `preview` 1535) and the
[clear device guard](file:///home/rektide/src/jj-waltz/transfer/workspace/src/transfer.rs).
The updated adapter passed `cargo check --locked --offline`. That's adoption
of polish, not evidence of deployed peer queries or either optional repair.
Pair revisions and check the consuming command before release.

I recomputed N2 median **within-round** wall changes from [paired.csv](../../perf/results/assessment-first-013/paired.csv)
and [large.csv](../../perf/results/assessment-first-013/large.csv): clean/mixed
**+18.2%/+9.5%** at 2,048 ignored files, **−31.6%/−26.2%** at 12,000.
Four pairs per cell, old vs cutover **JW and provider together**, candidate
provider `361c02b7`, not this delta. [152 JJ launches](../../perf/results/assessment-first-013/traces.csv)
were separate small two-receiver reseed traces (old 126; new add 39).
They measure no durations. The handoff's “>85%” isn't identified by subtracting
ordinary work. Try [batched stock queries](file:///home/rektide/src/jj-waltz/design/performance/after-cutover0.gpt63a.md)
against the same workflow, including bookmark policy, and time whole commands.

**Verification limits.** Offline correspondence 13/13, reconcile process 6/6,
23 all-feature recipe tests (reran the opt-in live case with a local Btrfs
root), 12 no-default observation tests including disabled-backend replay.
[EOF and shrinking-input checks](../../tree/inspect/src/recipe_observation_tests.rs#L770-L928)
support exact reads on stable inputs. No exhaustive equivalence to every
deleted invariant. In the archived sync runs 25 listed tests passed (omitted
one external-filesystem fixture); 12 facade tests passed, one Unix socket
fixture exceeded `SUN_LEN` in the long scratch path; skipped the analogous
stream socket test. Of 62 remaining stream tests 61 passed under `0077`;
[the lazy-parent test](../../transfer/sync/tests/streaming_sync.rs#L6153-L6183)
passed under `0022`. `strace` showed four chmods vs expected two under
`0077`: two extra `0755` repairs for `app` and `cache`, parent correctly
restored. Pin the mask or assert the parent separately. No full matrix,
macOS, hostile concurrency or crash-recovery claim.

**First reading-path repair:** the inherited [root tutorial](../../README.md#coordinated-multiple-destinations)
and [reconcile guide](../../examples/reconcile/README.md#run) still teach
retired APIs and `--groups`/`--applications`; use [process tests](../../examples/reconcile/tests/process.rs#L187-L224)
and `--steps`. Even the [new sync snippet](../../transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy)
passes six arguments to a [five-argument bind](../../transfer/sync/src/stream/mod.rs#L313-L319).
Compile the advertised snippets and run their commands. The reading-path gate
is open even where the underlying behavior is well tested.
