---
type: ExperimentReport
title: Reuse leaf-parent admission without holding a descriptor
description: Cross a positive scope-local publication memo with indexed and uncached routes in default-release JW adds, and characterize the stable-tree boundary.
resource: /design/performance/parent-memo1.sol62h.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc4a80d6ffdoYjvmntUh48w7E"
    title: Implemented, tested and measured descriptor-free admission reuse in fresh JW add
  - resource: /design/performance/parent-relative0.sol62h.md
    title: Prior held-absolute and held-relative controls, including the moved-object fixture
  - resource: /design/observation/route-lifetime0.sol62xh.md
    title: Real route-lifetime traces, active parent rereads, and indexed versus uncached cost
  - resource: /perf/experiments/parent-memo/README.md
    title: Exact baseline, factorial setup, isolated JW build and checked reproduction commands
  - resource: /transfer/sync/README.md
    title: Caller-owned stable-tree and partial-effect contract
  - resource: /transfer/sync/src/kernel.rs
    title: Base publication grant, stage arena, permission lease and joined cleanup
  - resource: /tree/inspect/src/epoch.rs
    title: Base full-route no-follow admission, indexed and uncached
---

# Reuse leaf-parent admission without holding a descriptor

A descriptor-free memo removed the same seven sibling route checks per
package as the held-parent experiment, while preserving the absolute
fresh check and rename. In real fresh adds it reduced CPU with either
route policy; uncached + memo used the least CPU in every matched block.
Uncached + memo beat both memo-off controls on the deep shape, on
broad/750, and in a focused broad/1,500 repeat; the original broad/1,500
wall result went the other way. The positive-only memo holds under the
existing stable-tree contract and loses a specific recheck on a
concurrently substituted parent link.

## What the memo means

[The previous wave](/design/performance/parent-relative0.sol62h.md) saw
most of the gain when it stopped re-admitting the parent but retained an
unused FD and still published by absolute name. The
[route-lifetime trace](/design/observation/route-lifetime0.sol62xh.md) put
the repeated observations inside the active parent scope. This wave
reuses only a successful publication route check. The factorial compares
that reuse independently of whether the rest of the epoch uses an index.

The [experiment patch](/perf/experiments/parent-memo/admission.patch) adds
one mutex-protected boolean to the optional-feature scope. Its immutable
containing path is the only key: a bound destination must have that
parent, and its stage slot must match the same parent by the existing
`Path` comparisons. There is no global path table and a different scope,
even at the same coordinate, starts empty. The opt-in flag is read once
at the first leaf publication in a process; constructing, rejecting or
finishing an unused scope does not attempt route admission. This adds no
descriptor, per-scope allocation or extra metadata request. Siblings
serialize the first successful ordinary route admission; the mutex has
released before leaf observation or rename. An admission error leaves the
memo empty. The ordinary indexed policy can still return a cached error
according to its existing invalidation rules.

First publication uses the same complete no-follow ancestor validator as
before, including traversal before `..`. With the index enabled that
validator can use its normally reusable entries. The memo covers ordinary
and prepared leaf publication, including a leaf installed after authorized
removal. The actual direct staged-directory publication callers keep their
ordinary route check. The same scope's permission lease and staging arena
continue to read full metadata where needed. The bit carries no mode,
inode, leaf kind, absence, or grant. A leaf collision does not turn an
admitted parent into a record of leaf absence: every publish still runs
the same fresh `symlink_metadata`, grant check and absolute `rename`;
both namespace invalidations are unchanged. Errors, staging ownership,
permission restoration and partial progress go through the original paths.

The reused fact is that **the route to this named parent was admitted
within this live scope**. The patch counts on the runner's contract:
siblings are joined before finalizing, the scope works in one application
epoch, and its parent and ancestors are stable under the caller's
ownership. It can ignore invalidations caused by changes to the
*contents* of that directory because they do not change its route kind.
The memo is destroyed with the scope. Any future runner that shares a
scope across epoch boundaries or changes its parent ancestry would need
to revisit this premise.

## Unsupported replacement: exact observable difference

The scratch fixture stages two leaves, publishes the first (invalidating
the indexed parent route), and moves the parent aside before the second
publication. It provides a distinguishable staged slot beneath the old
name and restores the move before normal cleanup. The destination leaf
is initially absent at either location.

| Parent now at the old name | Ordinary route admission | Descriptor-free memo | Held object from the first wave |
| --- | --- | --- | --- |
| Another real directory | Installs replacement arena bytes at the old name | Same | Installs original arena bytes in the moved directory |
| A symlink to another directory | Rechecks the invalidated parent, refuses the link; second staged slot remains | Follows the intermediate link via both absolute names, installs replacement arena bytes via the old name; the moved original slot remains staged | Relative to the original object; the new symlink is outside those operands |

The first two columns were checked in the new fixture. The last describes
the earlier held-relative outcome for a real replacement and the addressing
implication of its FD on a link replacement; the latter was not rerun.
A no-follow *leaf* stat does not check intermediate names. The ordinary
check's refusal in this particular sequence depends on re-observation;
it is not general protection against a concurrent ancestry swap. Checks
and rename remain separate operations, and a bound scope has no claim to
publish into a moved object. The link outcome is a real detection difference
under an unsupported writer. If retaining that detection is an additional
requirement, the memo alone does not meet it.

## Actual JW add

Both binaries came from pinned source archives. Stock was built first with
default JJ-waltz features; the patched release binary adds only the scratch
route adapter and publication patch. The same patched binary serves all
four factorial modes. Diff-dirs `8b6afced6bc092b682be05a43f15845e82724b32`
already has the route probe and uncached policy; the held-FD patch was not
used. The timing ends when real `jw add --copy-ignored node_modules --cow`
returns, including JJ subprocesses and workspace setup. Fixture generation and
comparison of the complete output tree, bytes, modes and mtimes are outside
timing. Each trial gets isolated JJ and JW state, and the reused runner
rotates mode order across five repeats. There are 6,000 or 12,000 nonempty
payload files; the deep shape places the same sibling groups under 24
additional shared components. Measurements used Linux x86-64, Btrfs and
a Ryzen 7 5800X. See the [guide](/perf/experiments/parent-memo/README.md) for the
commands and source pins.

The [syscall rows](/perf/experiments/parent-memo/results/syscalls.tsv)
come from independent two-package deep adds under `strace -f -yy`. All five
made 16 successful payload reflinks into 16 absolutely named stage slots.
Each payload rename was absolute and preceded by a fresh
`statx(AT_FDCWD, absolute, AT_SYMLINK_NOFOLLOW, …)` returning `ENOENT`
at the exact destination. No case opened an `O_PATH` publication-parent
descriptor. This checks which work executed; the traced durations are
separate from the timing matrix.

## Timing

Whole-command wall milliseconds, median of five counter-off runs per
cell (100 isolated fresh adds):

| Shape | Packages | Stock | Indexed | Indexed + memo | Uncached | Uncached + memo |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Broad | 750 | 791 | 794 | 790 | 720 | 664 |
| Broad | 1,500 | 1,870 | 1,334 | 1,147 | 1,420 | 2,111 |
| Deep | 750 | 1,586 | 1,552 | 1,396 | 1,504 | 920 |
| Deep | 1,500 | 2,525 | 2,383 | 2,008 | 2,057 | 1,600 |

The next table compares wall time within each matched repeat. It reports
the median of the paired changes and the number of faster pairs out of
five, which can differ from comparing the cell medians above.

| Shape | Packages | Indexed + memo vs. indexed | Indexed + memo vs. uncached | Uncached + memo vs. indexed | Uncached + memo vs. uncached |
| --- | ---: | ---: | ---: | ---: | ---: |
| Broad | 750 | −5.1% (5) | +0.2% (2) | −16.3% (4) | −9.5% (4) |
| Broad | 1,500 | −6.3% (3) | +6.6% (2) | +56.6% (2) | +92.2% (2) |
| Deep | 750 | −18.7% (4) | −15.9% (4) | −31.5% (4) | −37.2% (4) |
| Deep | 1,500 | −15.1% (4) | −7.5% (3) | −32.7% (4) | −22.8% (5) |

Uncached + memo used less combined user and system CPU than either
memo-off control in **all 20 matched blocks**. Its paired CPU changes
against uncached were **−10.8%, −12.5%, −18.2%, and −23.2%** in table
order, and **−18.5%, −23.4%, −31.9%, and −38.4%** against indexed.
Indexed + memo reduced paired median CPU against indexed by 4.9–28.1%
across the four cells; against uncached it was close on broad (−0.4% and
+1.6%) and 9–10% lower on deep. The first wave's unused parent FD is
unnecessary for these CPU gains.

Wall results on broad/1,500 are noisy; the measured uncached + memo
rows include 8.67 and 9.73 s wall at 0.90 and 0.98 s combined CPU,
respectively. Similar elapsed-only surges affected other modes and
scales. Those rows stay in the [timing data](/perf/experiments/parent-memo/results/timing.csv). The
[run receipt](/perf/experiments/parent-memo/results/run.json) records
the two binary hashes, patch hash, source pins, compiler and filesystem.

A separate [broad/1,500 repeat](/perf/experiments/parent-memo/results/broad-followup.csv)
ran five new matched blocks of the four patched modes using the same
binaries. Median wall times were 1,231 ms indexed, 1,118 ms indexed +
memo, 1,045 ms uncached, and 939 ms uncached + memo. Uncached + memo
beat indexed by **23.0%** and uncached by **11.2%**, both in all five
pairs. Indexed + memo beat indexed by **9.2%** in all five but was
**4.5% slower** than plain uncached (one win). Uncached + memo again
used less CPU in all five pairs against both controls, by **23.8%** vs.
indexed and **10.6%** vs. uncached at the paired median. The first batch
limits what can be claimed about broad-shape wall time on this host.

## Route counts

The [separate counter runs](/perf/experiments/parent-memo/results/counts.tsv)
confirmed the mechanism. The main effect epoch removed **exactly seven
parent route requests per eight-leaf package**; the first stayed. With
the index, that eliminated one actual parent observation per avoided
request. With the uncached policy, it eliminated every component
observation for those requests. Each omitted request accounts for 13
component attempts in broad and 37 in deep. The indexed epoch's peak
entry count was unchanged, and the uncached policy retained zero
entries. All non-effect epoch role totals matched their respective
memo-off controls.

| Shape | Packages | Requests, off → on | Indexed reads, off → on | Uncached reads, off → on | Indexed peak entries, off = on |
| --- | ---: | ---: | ---: | ---: | ---: |
| Broad | 750 | 9,758 → 4,508 | 9,017 → 3,767 | 127,591 → 59,341 | 767 |
| Broad | 1,500 | 19,508 → 9,008 | 18,017 → 7,517 | 255,091 → 118,591 | 1,517 |
| Deep | 750 | 9,854 → 4,604 | 9,089 → 3,839 | 363,943 → 169,693 | 815 |
| Deep | 1,500 | 19,604 → 9,104 | 18,089 → 7,589 | 725,443 → 336,943 | 1,565 |

For 1,500 deep packages, indexed and indexed + memo still made fewer
ancestor reads than uncached + memo. The timing matrix nevertheless
put their median combined CPU substantially higher. Median user/system
milliseconds were 1,398/752 indexed, 910/660 indexed + memo, 445/1,328
uncached, and 372/991 uncached + memo (separate medians).
The reduction within each policy isolates repeated admission; the lower
user CPU of the uncached pair shows the cost of using the index here.
These counters exclude the fresh leaf check and other filesystem
activities and are not measures of memory bytes or I/O latency.

## Verification

In the pinned patched archive, 21 default-feature release unit tests,
five focused memo kernel tests, and 11 existing integration cases
with the memo enabled passed. The integration cases include lazy no-op
containers, a clean repeat that preserves inode and metadata, joined
pending chains, sibling reflink/publication, and guarded failures
before and after visible work. The kernel cases specifically exercise:

- First no-follow admission of both a terminal link and a link before
  ascent; after explicit epoch invalidation and route repair, the
  same scope retries ordinary admission. A new scope at the same path
  admits independently. An unused scope or mismatched bind/slot causes
  no route I/O.
- Six concurrently published leaves across two disjoint scopes on one
  epoch, with the parent entries evicted before starting. Each scope
  performed one new parent read, and both arenas cleaned after joining.
- A memo hit refusing a file, a directory and a dangling link as
  fresh collisions; a later missing-stage rename fails without credit,
  retains the preceding successful leaf's progress and restores the
  exact parent mode after removing the arena.
- The real-directory and symlink replacement outcomes above.

Clippy passed with warnings denied for the experimental parallel
library. The new test source passes rustfmt; a crate-wide fmt check
reports pre-existing formatting differences in the pinned baseline.
The experiment and its reproduction use scratch builds only.

## Remaining conditions

The timing covers small-file CoW adds to an initially absent receiver
on Btrfs, one receiver at a time. The positive memo and the epoch-index policy are
separate choices. The earlier route-lifetime experiment found uncached
admission slower during clean ordinary reseed comparison; this experiment
does not time clean comparison, existing-target application, copy-heavy
payloads, other filesystems or saturated parallel cohorts. The memo has no
skips for a scope with one leaf and has not been benchmarked at that
fanout. Independent kernel scopes establish correctness under joined
workers, not a throughput result. An ancestry-identity or hostile-writer
contract would require another design and cannot be inferred from these
fresh-destination checks.
