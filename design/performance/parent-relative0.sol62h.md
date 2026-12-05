---
type: ExperimentReport
title: Scoped destination-parent descriptors in fresh JW add
description: Compare indexed and uncached path admission against bounded parent reuse and fd-relative publication using the actual Linux transfer kernel.
resource: /design/performance/parent-relative0.sol62h.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc5dcbc1ffeoidtTPOeCszVrq"
    title: Implemented and measured the parent-relative publication experiment and checked the failure and rename semantics
  - resource: /perf/experiments/parent-relative/README.md
    title: Pinned build, controlled layouts, fixture, and rerun instructions
  - resource: /tree/inspect/src/epoch.rs
    title: Current path admission, subtree and parent invalidation
  - resource: /transfer/sync/src/kernel.rs
    title: Publication grant, real private arena, and scope clean and finish
  - resource: /tree/observe/src/listing.rs
    title: Existing held-parent metadata in the Linux native listing backend
  - resource: /design/observation/route-lifetime0.sol62xh.md
    title: Actual mutable route rereads on active ancestors and no finished-scope revisits
  - resource: /design/performance/opportunities0.sol61x.md
    title: F03 handle ownership, root authority, and validation reuse
---

# Scoped destination-parent descriptors in fresh JW add

Holding a destination-parent FD across siblings beat the current indexed
publication on both shapes. It also beat uncached path admission on the
24-component-deeper shape, by about **11%** at both sizes, but was **4–6%
slower** on the broad shape. Most of the benefit was reproduced by
acquiring and reusing the parent once while still publishing with absolute
paths. The measurement supports avoiding repeated admission of a live
parent; it does not establish a standalone performance benefit from
making publication fd-relative.

## What changed in the experiment

The earlier [route recording](/design/observation/route-lifetime0.sol62xh.md)
found invalidated destination routes were read again while still live, and
found no revisits after reported finish. The hard version of
[F03](/design/performance/opportunities0.sol61x.md#f03)
tries using an open directory object through publication of siblings. This
tests a publication-only slice, with the private arena still created and
managed by the existing path-based scope. The existing native observation
backend already shares a `Dir` via `Arc` for fd-relative metadata of its
entries, but that listing handle is listing-owned and is not a publication
credential. This patch uses locked rustix 1.1.5, already used by sync for
`FICLONE`, and adds no dependency or enumeration cursor.

[Build and rerun instructions](/perf/experiments/parent-relative/README.md)
pin both sources. The timing entry point is actual `jw add --copy-ignored
node_modules --cow`, including JJ subprocesses and sync preparation; it is
not a standalone pathname loop. Default JW features are used; the JW
payload applier selects `CopyPolicy::ReflinkRequired`. Each cell
installs 6,000 or 12,000 nonempty regular payload files via seven publication
layouts. Each package has eight files, exercised at broad depth and under
a common 24-component chain. No copy run uses the observer; in the uncached
control only the existing policy switch is set. The receiver tree, bytes,
modes, and mtimes are validated after each timer; a new repo and output are
constructed for each trial. The block's mode order rotates across repeats;
the suite holds the shared measurement lock.

The primary controls are unpatched `stock`, `indexed` in the same patched
build, and `uncached` using full path checks without retained epoch entries.
Three contrasts identify what would have helped:

- `indexed` vs. `absolute-at`: change from std to rustix metadata and rename
  spellings, keep absolute operands and the same route admission.
- `absolute-at` vs. `held-absolute`, and `reopen` vs. `held-relative`:
  skip repeated path admission after acquisition of an output-parent
  descriptor. The reopen/held pair both use fd-relative operands, but also
  differ in the cost of opening a parent for each publication.
- `held-absolute` vs. `held-relative`: keep acquisition, scope ownership,
  and reuse policy, change from full operands to `arena/basename` and
  `basename` relative to the same FD. The relative variant also takes a
  temporary `Arc` reference while it uses that FD. Small differences in
  this pair cannot be attributed purely to kernel path traversal.

## Kernel evidence and semantics

The [syscall receipt](/perf/experiments/parent-relative/results/syscalls.tsv)
comes from Linux x86-64 `strace -f -yy` on separate two-package deep runs.
All seven traced cases made 16 successful `FICLONE` calls on the payload's
staged files and opened all 16 stage files with absolute paths. The file
attribute and reflink operations continue to use the open file FDs, as in
stock. For publication, std used `statx(AT_FDCWD, absolute, AT_SYMLINK_NOFOLLOW, ...)`
and `rename(absolute, absolute)`. For the rustix modes, the observed system
calls were `newfstatat(..., AT_SYMLINK_NOFOLLOW)` and `renameat`: both
absolute through `AT_FDCWD` or both relative to the same open package
parent as indicated. Every payload rename was preceded by the fresh
no-follow destination observation returning `ENOENT`. The reopen variant
opened and closed 16 publication parent FDs; both held variants opened
and closed two. Their peak for payload publication parents was one. These
are real VFS accesses; no emulator, replay, or phase attribution is used for
the syscall receipt. The receipt excludes JJ internals and the non-payload
`.gitignore`.

The five release tests at a soft descriptor limit of 24 in the patched
transfer crate showed the following:

- A file, directory, or dangling link inserted after binding an absent-only
  grant refused publication; the independently inserted entry and the
  staged bytes survived the fresh check. Error cleanup removed the
  private arena and returned the publication-parent credit.
- Initially admitting a terminal or ancestor directory symlink failed.
  Acquiring a new FD refused even a final symlink substituted behind a
  cached route. This does not establish fresh ancestor identity once an
  FD is open or make the lookup/open sequence atomic.
- Rename the parent after prep and the first sibling's publication, then put
  a different parent and same-named staged slot at the original coordinate:
  `held-relative` installs from the old object's arena into the moved
  directory; the name-based modes and reopen install from the new arena
  into the replacement at the original path. The fixture deliberately
  restores the path before asking the actual cleanup logic to run.
- Sixteen scopes could retain a parent concurrently; another fell back to
  absolute addressing without waiting and acquired a descriptor once a
  holder dropped. A two-thread fixture with disjoint output scopes shared
  one inspection epoch, held two independent parents at the join, and
  completed eight siblings in each scope.

The full release transfer suite also passed 144 tests in each of the five
publication layouts. Its integration-test fixtures used short, real paths
inside the private scratch directory so Unix-domain socket addresses fit;
only fixture root literals changed for that run. The standalone five-test
release check ran at the lower descriptor limit with the patch unmodified.

The 16-credit budget bounds only this class of descriptor, not all I/O FDs.
It is neither a reservation from `RLIMIT_NOFILE` nor dynamic headroom for
the rest of the engine. An OS error from `openat` surfaces as a failure;
its reserved credit is released. The checks are separate from rename;
there is no atomic no-replace or hostile-writer claim. The existing
contract assumes stable names under caller-managed trees. This experiment
does not establish a new public contract for renamed parents: epoch
invalidation, staged-file open, lease restoration, arena cleanup and
diagnostics still refer to names. Name/object divergence can split one
scope's preparation, publication and cleanup across different objects.

## Timing and route-attribution results

Observer-off whole-command wall milliseconds, median of five trials
per cell (140 fresh adds), on Linux x86-64/Btrfs, Ryzen 7 5800X:

| Shape | Packages | Stock | Indexed | Uncached | Absolute-at | Reopen | Held-absolute | Held-relative |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Broad | 750 | 850 | 826 | 722 | 803 | 821 | 743 | 743 |
| Broad | 1,500 | 1,243 | 1,250 | 1,074 | 1,237 | 1,260 | 1,107 | 1,126 |
| Deep | 750 | 1,291 | 1,547 | 1,148 | 1,303 | 1,301 | 1,079 | 978 |
| Deep | 1,500 | 2,514 | 2,682 | 2,052 | 2,472 | 2,509 | 1,806 | 1,819 |

Paired wall changes compare modes from the same repeat, shape and package
count. Parentheses give the number of pairs where held-relative was faster.

| Shape | Packages | vs. stock | vs. indexed | vs. uncached | vs. reopen | vs. held-absolute |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Broad | 750 | −10.2% (5/5) | −8.6% (5/5) | +4.1% (0/5) | −8.4% (5/5) | −0.1% (3/5) |
| Broad | 1,500 | −9.3% (5/5) | −9.6% (5/5) | +5.7% (0/5) | −10.0% (5/5) | +1.8% (2/5) |
| Deep | 750 | −24.4% (4/5) | −24.7% (5/5) | −10.8% (5/5) | −23.7% (5/5) | −3.3% (4/5) |
| Deep | 1,500 | −28.2% (5/5) | −29.5% (5/5) | −11.1% (5/5) | −28.7% (5/5) | +1.8% (1/5) |

The absolute syscall-spelling control was 0.9–2.2% faster than indexed
by paired median across the four cells. Keeping those syscall spellings
and acquiring the parent once (held-absolute vs. absolute-at) improved
the paired medians by **7.7%, 10.5%, 21.9%, and 30.4%**, in table order.
Holding the FD likewise beat reopening it for every publication in every
pair. Held-relative versus held-absolute did not have a consistent sign
across scales, even on the deep shape. At 1,500 deep packages, median user
and system times were 1,546 and 732 ms for indexed, 408 and 1,367 ms for
uncached, and 940 and 649 ms for held-relative: redoing path admission in
the kernel shifts the balance between user and system CPU rather than
eliminating its cost.

The same-build indexed control ran somewhat slower than actual stock on
deep paths; the bypass improved over both. The 12.610 s wall outlier for
deep/750 absolute-at consumed only 1.235 s combined CPU, and remains in
the [raw timings](/perf/experiments/parent-relative/results/timing.csv).
The [build and run receipt](/perf/experiments/parent-relative/results/run.json)
records revisions, hashes, compiler, filesystem and scheduled modes.

The separate [route-count runs](/perf/experiments/parent-relative/results/counts.tsv)
confirm the reused work in the payload's `stream-effect` epoch. Indexed,
absolute-at and reopen have identical counts; held-absolute and
held-relative also match one another. Each held layout removed exactly
seven route requests and seven actual ancestor-stat reads per package.
The large whole-epoch index peak stayed the same. Uncached retained zero
entries; its actual reads equaled the indexed component attempts.

| Shape | Packages | Route requests, indexed → held | Component attempts, indexed → held | Ancestor reads, indexed → held | Ancestor reads, uncached | Indexed / held peak entries |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Broad | 750 | 9,758 → 4,508 | 127,591 → 59,341 | 9,017 → 3,767 | 127,591 | 767 |
| Broad | 1,500 | 19,508 → 9,008 | 255,091 → 118,591 | 18,017 → 7,517 | 255,091 | 1,517 |
| Deep | 750 | 9,854 → 4,604 | 363,943 → 169,693 | 9,089 → 3,839 | 363,943 | 815 |
| Deep | 1,500 | 19,604 → 9,104 | 725,443 → 336,943 | 18,089 → 7,589 | 725,443 | 1,565 |

## What does not generalize

The measurement is local Btrfs, warm-path, small-file CoW publication in an
initially absent receiver. It does not establish a benefit for clean reseed,
retained or removed destinations, mixed mounts, copy-heavy bytes, other
filesystems, portable path handling, or bounded parallel queue saturation.
The long common chain makes route resolution longer; this is distinct from
simultaneously retaining descriptors at every level of a recursive descent.
Most of the chain has no leaf publication of its own, so this workload
mostly measures one live package parent at a time. The two-target fixture
checks lifetime and separation, not the scaling of JW or the full I/O bound.

The comparison also leaves the ordered epoch in all non-uncached layouts.
It says nothing about memory savings from dropping finished entries or about
using a retained parent for source inspection. Route probe reads are
no-follow ancestor observations in the application epoch; they do not
count opens, fresh destination observation, or other VFS work and are not
timings.

## Next decisive iteration

Choose the destination identity contract first. If publication must remain
bound to the current name, time a descriptor-free **scope-local admission
memo** and an explicit held-object/name-identity check under otherwise
identical workloads. Cross the memo with indexed and uncached admission
elsewhere, so their remaining costs are visible. The held-absolute control
here deliberately keeps an unused FD and does not check identity. If
publication is supposed to follow an opened object, extend the same stable
parent to staging and cleanup before exposing that behavior. Compare the
two approaches on a fresh broad add and on disjoint writable scopes with
active siblings at multiple depths. Keep a fresh destination check, compare both indexed and uncached
controls, and measure the descriptor headroom, fallback rate and progress
after errors. Those contrasts decide whether object ownership is worth
carrying beyond a scope-local optimization.
