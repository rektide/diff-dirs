---
type: Experiment
title: Publish one absent selected payload after direct private construction
description: A matched Linux comparison isolates leaf staging costs from the visibility, permission, and failure semantics of root publication.
resource: /design/performance/private-subtree0.sol62h.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc5dcbc7ffeX1Hdh2LBvOpXiH"
    title: Tested same-parent publication and measured selected-root leaf staging on an isolated Btrfs specimen
  - resource: /design/performance/opportunities0.gpt6am.md
    title: S05 proposal for avoiding leaf staging inside already private trees
  - resource: /perf/experiments/private-subtree/README.md
    title: Pinned experiment, four controls, fixtures, rerun commands and receipts
  - resource: /design/observation/route-lifetime0.sol62xh.md
    title: Earlier real JW timings and route evidence for comparable package counts
  - resource: /transfer/sync/src/opaque.rs
    title: Production Create, conditional ancestry, and staged Expand branches
  - resource: /transfer/sync/src/kernel.rs
    title: Required reflink, leaf publish, mode finalization, and owned arena cleanup
---

# Publish one absent selected payload after direct private construction

Direct private construction took **45–46% less transfer time** than staging
each leaf inside the same private publication boundary. All 24 matched
comparisons favored direct construction. At 1,500 packages it removed
12,000 leaf renames and 1,500 staging-directory creations, retaining every
required clone and a single absent-only root rename. The result supports
testing this boundary in an actual fresh JW add, provided the caller can
supply an already private same-parent staging location.

## What ran

The unmodified control runs the real serial `Applier::initialize` at
`8b6afced` with a selected source directory and an absent destination under
an owned parent. It follows `ChildWork::Create`: make the visible root,
descend using the existing selected source-only inventories, and stage and
publish each leaf. This is a controlled consumer of production diff-dirs,
not a JW command. The experiment neither calls the paired JW frontier nor
tests existing-target merges or production `ChildWork::Expand`.

The patched executable includes a mode-off control and two unpublished-root
arms that use the same inspector, visitor, required FICLONE, exact mtime
postcheck, and directory mode finalization. `staged` retains the same
per-leaf prepare/rename inside the private root; `direct` creates leaves
exclusively in their final relative positions inside it. This comparison
holds the public visibility boundary fixed. Comparing `direct` with the
unmodified control also measures the change from visible creation to one
root publication, not a drop-in optimization for that control.

The private root is a reserved, random sibling of the intended name in
an exclusively owned mode-0700 parent. The sibling is created with
exclusive directory ownership, built and finalized, then installed with
Linux `renameat2(RENAME_NOREPLACE)`. The final-name collision check and move
are one operation. A nested stage arena initially looked easier to reuse,
but the unprivileged Btrfs trial returned `EACCES` when moving a finalized
0550 root across parents. An isolated rename control reproduced errno 13
for the cross-parent move and succeeded in the same-parent case. Moving
within one parent leaves `..` alone. This allowed the specimen to retain
the donor root mode at publication instead of relaxing it or applying it
after the root became visible.

## Semantics observed

| Exercise | Production control | Staged and direct private arms |
| --- | --- | --- |
| Midpoint entering the second interior | Final root and completed first file accessible | Both absent at the final name; the temporary sibling is observable under the private parent |
| Selected FIFO in the second interior | Error after two completed reflinks, two links and three created directories; the first interior and empty second directory remain | Same selected refusal; no final root or temporary stage remains, and zero completed progress |
| EIO on the third FICLONE, after the output opens | Same visible prefix; no incomplete second file and no stage left | Same EIO; no visible progress or stage left, including the direct arm's already-open incomplete leaf |
| Pre-existing empty final directory | Init rejects before descent; inode survives | Same rejection and inode |
| File, dangling symlink, empty or nonempty directory inserted after selection, during the second interior | No insertion attempted; the midpoint already sees the production root | Refuses the final rename with `EEXIST`; the collision retains its inode and contents or literal link, and there is zero child progress |
| Parent mode 0755 | Outside the private contract | Refused before staging; parent mode and destination unchanged |

The two actual failure paths ran after a read-only interior had been
finalized. All cleanup checks required the private stage to disappear and an
unrelated sibling to remain untouched. The successful arms preserved
regular data, nanosecond regular-file mtime, executable and read-only
modes, donor directory modes, and literal dangling and noncanonical link
targets. The excluded FIFO remained absent. Directory mtime and symlink
mtime were not preserved, as in production. All three success arms used
distinct inodes for a 256 KiB nonempty file whose FIEMAP returned matching
physical extents flagged shared; modifying and syncing either inode left the
other's data unchanged.

The result is atomic visibility **through the final name** on successful
publication in this owned namespace. It is not secrecy from same-UID
actors, a guarantee against parent-directory swaps, a crash-cleanup
protocol, a durability claim, or equivalence to the visible control's
failure progress. The production-style progress counts include successful
final mode operations even though private construction does not expose them
until publication. A postpublication failure, if any, cannot be treated as
discarded preparation.

## Measurement

Measurements used warm Btrfs with fixed donors, deterministic 8-leaf
synthetic packages at 750 and 1,500 directories, and a separate disposable CoW
snapshot of the installed Effect 4.1.0 package tree. Effect tests an actual
dependency payload with a different directory and size distribution, not
a full installed `node_modules` or whole JW transaction. Every trial had a
fresh receiver. Timing runs took the shared transfer experiment lock and
had no tracing; the separate traced rows validated syscall attribution.
Fixture setup, trace collection, full content and metadata validation, and
fixture cleanup are outside the timed transfer. Repeated reads during
validation are one source of cache warmth. The primary interval is the
in-process time from binding through the returned result; the receipts
also record process time and CPU.

Median transfer milliseconds across eight rounds:

| Fixture | Files / dirs including root | Visible, base | Visible, patched | Private staged | Private direct |
| --- | ---: | ---: | ---: | ---: | ---: |
| 750 packages | 6,000 / 751 | 338.2 | 329.7 | 335.6 | **181.4** |
| 1,500 packages | 12,000 / 1,501 | 671.4 | 649.6 | 667.8 | **366.3** |
| Effect 4.1.0, 55.9 MB logical | 2,947 / 128 | 161.4 | 154.2 | 158.2 | **85.8** |

Against the same-build private staged arm, eight-round median paired
reductions were 45.6%, 45.5%, and 45.7%. The individual reductions across
these pairs ranged from 38.3% to 48.4%. Compared with the unpatched control,
the reductions were 45.5%, 46.1%, and 46.6%; that comparison also changes
visibility and failure semantics. The mode-off patched control itself
was 2.3%, 2.9%, and 5.2% faster at the paired median than the unpatched
control, with mixed individual results. Staging the root while retaining
leaf staging changed the mode-off median by only +1.1% to +3.1% across
fixtures. At 1,500 packages, direct and private staged used median user
CPU of 115 and 222 ms and median system CPU of 255 and 444 ms, respectively.

Successful stage mkdirs / ordinary leaf renames / absent-only root renames
from separate syscall traces:

| Fixture | Visible, base | Private staged | Private direct | FICLONEs in each arm |
| --- | ---: | ---: | ---: | ---: |
| 750 packages | 750 / 6,000 / 0 | 751 / 6,000 / 1 | **1 / 0 / 1** | 6,000 |
| 1,500 packages | 1,500 / 12,000 / 0 | 1,501 / 12,000 / 1 | **1 / 0 / 1** | 12,000 |
| Effect 4.1.0 | 121 / 2,947 / 0 | 122 / 2,947 / 1 | **1 / 0 / 1** | 2,947 |

The stage counts exclude ordinary output-directory mkdirs. FICLONE counts
prove which backend completed; the separate FIEMAP and write test proves
extent sharing and independence for the nonempty extent specimen. The
timings compare the whole staging path: arena creation/cleanup, leaf
publication and its checks/invalidation, as well as actual renames. They
do not assign a fraction of the gain to any particular syscall.

Raw receipts: [timing](/perf/experiments/private-subtree/results/timing.csv),
[syscalls](/perf/experiments/private-subtree/results/syscalls.csv),
[22 semantic cases](/perf/experiments/private-subtree/results/semantics.json),
and [build and fixture fingerprints](/perf/experiments/private-subtree/results/run.json).

## Verification

The matrix verified all 96 untraced transfers and nine trace controls
against their donor inventories. The 22 semantic cases also passed on a
separate rerun. The patch applied cleanly to the pinned archive, and both
knowledge documents passed the OKF link and provenance checks.

All 128 existing release tests in `diff-dirs-transfer-sync` passed in the
patched scratch checkout. The nested build path initially exceeded the
Unix socket path limit; the regression rerun mapped three test fixture
directories to the short scratch path and canonicalized that path in the
scratch copies of `tests/sync.rs` and `tests/permissions.rs`. These changes
only affected fixture placement and were not part of the measured build.
Clippy passed with warnings denied for all sync targets with
`parallel,phase-histograms,route-experiment` enabled.

## Next iteration

Try the two private arms inside a disposable real JW add for one selected
ignored root, with the ordinary workspace setup, selection, and failure
report kept in the timing control. First confirm who owns the immediate
parent, its mode, whether the receiver is discoverable before the payload
finishes, and whether consumers rely on progress from a partially populated
ignored root. If JW cannot offer the same-parent private ownership boundary
without altering its workspace contract, the measured construction should
remain a specialized option for callers that can. An ordinary reachable
0755 receiver should not be silently restricted or treated as private.

Validate exact-name collisions at the publication boundary, source-side
interior refusal, failed final metadata and failed cleanup, along with a
joined parallel preparation with one failed sibling. Keep parent identity
bound at publication under the usual stable-tree contract; if extending
that contract, test directory-handle lifetime and race behavior separately.
The current stage cleanup handles returned failures in an owned tree; this
run did not test abort/orphan recovery or whole-workspace rollback. Observe
the payload name separately from workspace discovery, and retain an
isolated private-staged arm to distinguish the cost of leaf staging from
the cost of changing the publication boundary.
