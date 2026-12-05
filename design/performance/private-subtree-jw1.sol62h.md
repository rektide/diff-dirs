---
type: ExperimentReport
title: Publish an ignored payload once during fresh JW creation
description: A paired-frontier integration tests when JW can own the staging parent, what its rollback removes, and how much private leaf placement saves in the command.
resource: /design/performance/private-subtree-jw1.sol62h.md
status: experimental
generated: { by: "model:openai/gpt-6.2-sol#high", at: "2026-12-05" }
sources:
  - resource: "opencode://ses_dbc4a80d6ffewtMU5rIfdal0og"
    title: Integrated and measured private publication in disposable real JW adds and tested the workspace rollback boundary
  - resource: /design/performance/private-subtree0.sol62h.md
    title: Matched private transfer-only specimen and the finalized 0550 cross-parent rename witness
  - resource: /design/performance/parent-relative0.sol62h.md
    title: Independent real-JW parent-scope timing and overlap in avoided leaf publication work
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    title: Workspace ownership, payload visibility, and the distinction between publication and rollback
  - resource: /perf/experiments/private-subtree-jw/README.md
    title: Isolated build, real command driver, and raw receipts
  - resource: "file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/ignored.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: Frozen selected roots, protected target paths, mount prerequisites, and one workspace-relative visitor
  - resource: "file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/lib.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: Checkout and metadata before payload, then reversible links and ownership-checked rollback
  - resource: "file:///home/rektide/src/jj-waltz/workspace/lifecycle/src/workspace.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: Native creation, tracked clone and ownership-checked removal of the workspace and selected payloads
  - resource: "file:///home/rektide/src/jj-waltz/transfer/workspace/src/transfer.rs"
    revision: 644c20e33ddb36ef69b0912822c37d376bc009af
    title: Workspace-relative Auxiliary visitor and required reflink binding
---

# Publish an ignored payload once during fresh JW creation

A real fresh JW add can use the boundary when the payload's immediate
parent is already owner-private. In eight matched rounds, direct
construction reduced paired median provider time by **46.0%** on a
1,500-package fixture and **47.7%** on a snapshot of actual dependencies.
The corresponding **whole-command gains were 29.6% and 23.2%** against
the staged private arm. This does not support using the boundary for an
ordinary `0755` or group-writable `0775` parent. A custom nested payload
under a `0700` routing directory can qualify even inside a public
workspace.

## Where the experiment enters JW

The Linux-only [isolated build](/perf/experiments/private-subtree-jw/README.md)
archives JW `644c20e3` and diff-dirs `8b6afced`. It builds stock and then
patches the archived trees. It runs actual `jw add --cow --no-colocate
--bookmark receiver --copy-ignored …` with configured required links.
The resulting workspace comes from native JJ creation and tracked checkout
materialization; JW selects from the frozen donor, verifies the desired
target and the link plan, probes for genuine CoW, and checks mount topology.
Neither installed code nor default runtime behavior changes.

The opt-in binds the existing workspace-relative `Auxiliary` visitor and
runs the ordinary serial paired frontier to its selected absent directory
`Create`. At that effect, one sibling stage replaces the normal visible
root creation. Inside the stage the staged arm retains leaf publication;
the direct arm opens new files exclusively at their final relative paths,
with the same required clone and metadata checks. Both invoke the same
visitor, relative path, source session and recursive directory execution
as visible creation. They finalize directory modes before one Linux
`renameat2(RENAME_NOREPLACE)`. The provider does not initialize an absent
workspace or invent a second payload-root visitor. Only one selected
root is admitted; a missing match still leaves no payload phase.

The workspace itself, its tracked files, JJ registration, bookmark and
managed metadata already exist during this work. Required links follow
the provider. For the pre-rollback controls the observer checks the
metadata at the directory derived from the actual `jj config path --repo`,
which here lies in the isolated XDG config tree. It checks the JJ name
and bookmark with read-only queries and the record on disk. The payload
publication boundary is considerably smaller than a workspace transaction.

## Parent authority

There was no chmod on any receiver to qualify it. Stock and patch-off
completed all nine authority layouts. The root of a default sibling
workspace followed the command umask. The shell already inherited
`0077` in this environment; the timed run separately fixed `0077` for
every arm and is explicitly the private case. All observed immediate
parents had UID 1000, the command's effective UID.

| Selected payload and parent source | Command umask | Workspace root | Live immediate parent → mode after successful provider | Staged and direct |
| --- | ---: | ---: | ---: | --- |
| Top level, default sibling path | inherited `0077` or explicit `0077` | `0700` | `0700` → `0700` | Admit |
| Top level, default sibling path | `0022` / `0002` | `0755` / `0775` | `0755` / `0775` | Refuse |
| Nested, tracked donor route at `0755` | `0022` / `0077` | `0755` / `0700` | `0755` | Refuse |
| Nested, tracked donor route already `0700` | `0022` | `0755` | `0700` → `0700` | Admit |
| Nested, absent route with donor mode `0755` | `0022` | `0755` | `0755` | Refuse |
| Nested, absent route with donor mode `0755` | `0077` | `0700` | `0700` → `0755` | Admit |

For the newly created nested route under `0077`, the publication hook
saw its ordinary live `0700` creation mode. The existing opaque
directory finish subsequently applied the donor's `0755` mode after
the stage had moved; the outer workspace stayed `0700`. Conversely,
the tracked `0755` route under a private workspace never met this
immediate-parent rule. Every refusal left the payload name absent at
provider return and the receiver absent after JW rollback. In the
unadmitted newly created route case the provider had already made one
routing directory visible. The root boundary does not cover that work.
[Authority receipts](/perf/experiments/private-subtree-jw/results/authority.json)
show both the in-flight and final states.

## Two failure boundaries

The [separate controls](/perf/experiments/private-subtree-jw/results/controls.json)
used two packages and a `0550` payload root and first package. Success
preserved bytes, modes, nanosecond regular-file mtimes, and literal
dangling and absolute symlink targets. The absolute link still refers to
the donor; the experiment makes no self-contained-relative-link claim.
The ignored unselected FIFO stayed only on the donor. Every mode cloned
the nonempty extent witness into a different inode with matching shared
FIEMAP extents; writing either inode left its peer unchanged.

| Control | Provider boundary | After real JW returns an error |
| --- | --- | --- |
| EIO on the first FICLONE in the second package | Patch-off retained eight completed clones and the finalized first package, with the failed leaf absent. Both private arms removed the stage and returned zero completed payload work. In direct mode the failed FD already belonged to the incomplete leaf inside the private root. | Receiver, registration, bookmark and JW record removed; donor unchanged. |
| Administrative `.git` in the second package | Same ordinary visitor refusal in all modes. Patch-off had a visible first package; private modes returned with the root absent and stage removed. | Same cleanup. |
| tmpfs nested inside the selected source | Existing mount-topology guard refused before the payload provider ran. | No receiver, registration, bookmark or record. |
| File, dangling symlink or empty directory inserted immediately before publication | Both private arms returned EEXIST, kept the collider's inode and contents or literal link at the final name, removed the finalized stage, and reported zero completed payload work. | Outer JW rollback removed the collider along with the checkout it owned. |
| Required link target missing after the payload | Provider succeeded; the pre-link observer saw the `0550` payload and package ready at the final name, with all 16 required clones completed. | JW removed the read-only selected payload, workspace, registration, bookmark and record. The donor modes and the separate link target survived. |

Traced successful two-package adds counted **16 successful payload
FICLONEs in every arm**. Stock and patch-off used three leaf arenas and
18 leaf renames (including two symlinks). Private staged added one root
arena and one absent-only root rename. Private direct used only **one
root arena and one absent-only root rename**, with zero leaf renames.
The trace and diagnostic hooks were separate from timing.

## Performance in the eligible case

Each cell has eight untraced, fully verified fresh commands with rotated
arm order on warm Btrfs (Linux x86-64, Ryzen 7 5800X). The synthetic
fixture has 12,000 regular files in 1,500 packages and two symlinks;
the separate `blockrek/node_modules` CoW snapshot has 4,201 regular files,
182 symlinks, 571 directories and 143.7 MB logical file bytes. All arms
include the same native setup, metadata, and required-link workflow.
Fixture creation, validation, traces, fault hooks, and cleanup are
outside both timed intervals.

Median milliseconds, **whole command / core**. The core interval begins
at provider binding, after JW's source and target checks and CoW probe,
and ends when the paired provider returns. The stock executable does not
report core timings.

| Fixture | Stock | Patch off | Private staged | Private direct |
| --- | ---: | ---: | ---: | ---: |
| 1,500 × 8 | 1,284.5 / — | 1,248.6 / 901.3 | 1,377.8 / 903.7 | **1,075.1 / 493.8** |
| Actual dependency snapshot | 682.1 / — | 693.8 / 341.8 | 671.8 / 343.4 | **521.3 / 180.4** |

Reductions are medians of percentage changes **within** matched timing
blocks. Comparing the wall cell medians instead gives 22.0% and 22.4%
reductions for direct versus staged.

| Direct compared with | 1,500 × 8 | Actual dependency snapshot |
| --- | ---: | ---: |
| Private staged, core | 46.0% (8/8 faster) | 47.7% (8/8) |
| Private staged, whole command | 29.6% (8/8) | 23.2% (8/8) |
| Stock, whole command | 28.5% (7/8) | 25.6% (8/8) |

Private staged versus patch-off moved the paired median core by **+0.6%**
and **+1.0%**, with four faster trials apiece. It did not give a consistent
speedup. Patch-off versus stock wall changed by **+0.7%** and **−1.0%**,
respectively, at the paired median. The synthetic direct arm had one
command 2.6% slower than stock; individual staged/off wall comparisons
also varied widely. The direct/staged paired core reductions were
42.4–51.5% and 45.7–50.0%. Those are changes to the complete leaf
placement path, not a time attribution to just the rename syscall.
The moderate result agrees with the first-wave transfer-only magnitude
under a different entry point; whole-command gains are smaller. This
does not benchmark the old pre-index baseline.

[Raw matched timings](/perf/experiments/private-subtree-jw/results/timing.csv) ·
[Fixture hashes and counts](/perf/experiments/private-subtree-jw/results/fixtures.json) ·
[Build and run fingerprints](/perf/experiments/private-subtree-jw/results/run.json)

## Adoption limits

The paired integration shows a viable serial path for an owner-private
immediate parent in a stable caller-managed namespace. The same-UID mode
check is a deliberately narrow admission rule; it does not pin the parent
identity across renames or establish isolation from another same-UID
writer. Granting a hidden ancestor instead of the immediate parent would
need its own authority and stable-route checks. Cross-parent publication
of an already finalized read-only root still has the
[first-wave Linux permission counterexample](/design/performance/private-subtree0.sol62h.md).
Treating a normal shared workspace as private or changing its umask as an
implementation detail would change its access contract.

At a same-name collision the provider offers absent-only publication.
Current JW rollback is scoped to the workspace it verified it created;
it can still delete another actor's newly inserted name inside that
workspace. A contract that promises to preserve such writers needs an
outer ownership decision as well as the provider's atomic rename. The
experiment does not generalize to existing targets, multiple selected
roots, colocation, parallel execution, crash recovery, or atomic whole
workspace creation.

The independent [parent-relative comparison](/design/performance/parent-relative0.sol62h.md)
found reuse of destination-parent admission explained most of its
publication gain. The private-direct route avoids much of that same work
by removing leaf publication. The results cannot be added; measuring a
combination requires matched arms for both changes in one run.

## Verification

All 36 authority adds and 64 timed adds were checked. The 26 separate
controls exercised both provider and native rollback behavior. A second
build from fresh archives matched the patch fingerprints and repeated
all authority and control cases, plus a two-package, four-arm smoke
round. In that single smoke round, direct and staged whole-command
times were 576 and 546 ms; it is too small to estimate a break-even
point. All 12 native JW `creation_ignored` release tests and 21 diff-dirs transfer
library release tests passed. Clippy passed with warnings denied for
the provider library with `parallel,route-experiment` enabled. The
[rerun guide](/perf/experiments/private-subtree-jw/README.md) records the
invocations, inputs, and collection boundaries.
