---
type: Guide
title: Reading experimental semantic continuations
description: Experimental 0.13.0 quiescent continuation (QuiescentSync / PartsV7), fresh-process transport via examples/reconcile, trust limits and the retired Coordinated / SyncCursor archive.
resource: /doc/continuation/README.md
status: maintained
generated: { by: "model:openai/gpt-6.1-sol#medium", at: 2026-11-02 }
updated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-24" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Qualified V7 claims after the fresh-process review, located retired files and rechecked the experimental producer and reader."
  - resource: /design/performance-safety/recheck2.gpt63a.md
    revision: 3bcc7cd1
    title: "Current checks of root binding, typed cleanup, stage names, policy drift and wire compatibility."
  - resource: /design/performance-safety/adr-continuation0.gpt63a.md
    revision: 242ffe32
    title: "Tests of relative roots, private stage names, typed errors, coverage, custom identity and JSON transport."
  - resource: "agy://66eb7505-c2bd-4d06-ba5f-1c7a4cc04845"
    title: "Wave 4 coordinator integration and PartsV7 doc sync on diff-dirs 9344c7a3."
  - resource: "agy://0206d7f1-fa76-41cf-8d41-a9eab7113b8a"
    title: "Updated continuation guide from PartsV6 to PartsV7, accumulated partiality/obligations, and policy-drift checks verified in Wave 4."
  - resource: /design/performance-safety/wave4-decision0.gem4nh.md
    title: "Wave 4 joint correctness/performance decision and PartsV7 verification receipts."
  - resource: /design/architecture/assessment-first-rfc1.gem4nh.md
    title: RFC1 quiescent-only continuation design and forward-only zero-migration decision
  - resource: /design/architecture/assessment-first-audit0.gem4nh.md
    title: Slices 2–3 code audit of QuiescentSync, PartsV6, and Walker snapshot/resume invariants
  - resource: /transfer/sync/src/stream/checkpoint.rs
    title: Opt-in QuiescentSync wrapper, PauseStatus, CheckpointError, and forward-only PartsV7
  - resource: /tree/compare/src/walker.rs
    title: Walker::snapshot_frames and Walker::resume_from_snapshot
  - resource: "opencode://ses_e61a61730ffeutznwHTPSh88xz"
    title: Inspects production continuation owners, verifies an A-accepted/B-unstarted process fixture and distinguishes prospective metadata and dirent examples
  - resource: /tree/compare/src
    revision: cf5dadf53a09bae40ff8f4e3884c0ae56f279965
    title: "Retired coordinated/state.rs and coordinated/mod.rs: bindings, partial frames, membership validation, runtime tokens, accepted group delivery and borrowed policies."
  - resource: /tree/compare/src/model.rs
    title: Exact exhaustion, assessment coverage and clean predicates
  - resource: /transfer/sync/src
    revision: cf5dadf53a09bae40ff8f4e3884c0ae56f279965
    title: "Retired coordinated/state.rs, coordinated/mod.rs and coordinated/decision.rs: version4 dispositions, termination, refresh, settlement, satisfaction and shared selection aliases."
  - resource: /tree/inspect/src/selection.rs
    title: Selected authority, interior contexts and independent application need
  - resource: /tree/inspect/src/comparison.rs
    title: Metadata predicates, semantic identity and literal-link equality
  - resource: /tree/observe/src/facts.rs
    title: Backend-specific early facts and explicit Unknown semantics
  - resource: /examples/reconcile/src/transport.rs
    title: Inspectable application-owned JSON vocabulary and separate version domains
  - resource: /examples/reconcile/tests/process.rs
    title: Existing multi-process acceptance, return, failure and malformed-state fixtures
  - resource: /examples/reconcile/README.md
    title: Production process consumer commands and effect/publication boundaries
  - resource: /transfer/sync/README.md
    title: Governing continuation, listed coverage, timestamp and postcheck contracts
  - resource: /tree/compare/README.md
    title: Governing frontier, binding and restoration contracts
  - resource: /tree/observe/README.md
    title: Deferred acquisition and native backend requirements
  - resource: /examples/walk/README.md
    title: Separate bounded byte-copy specimen and hypothetical architecture tutorial
verification:
  method: Source inspection, a four-invocation production example fixture, the existing process test binary and explicit document checks
  scope: Reading current state and returned boundaries on Linux; no new runtime API or performance claim
  result: Fixture reached A-accepted/B-unstarted, accepted-but-unreturned roots and satisfied completion; all 14 default process tests passed
---

<a id="reading-production-semantic-continuations"></a>

# Reading experimental semantic continuations

A continuation says **what has been accepted and what remains owed**, not merely
which pathname to visit next.

## Current quiescent continuation (`QuiescentSync` / `PartsV7`, `0.13.0`)

**Enable `experimental-continuation` on `diff-dirs-transfer-sync`.**
At `cea2fca9` the stream binds absolute roots and rejects relative saved
roots. The [earlier wrong-receiver test](/design/performance-safety/adr-continuation0.gpt63a.md#2-same-cursor-different-receiver)
now passes. Use a trusted matching build and preserve policy and route
settings: [the 24 December recheck](/design/performance-safety/recheck2.gpt63a.md#experimental-continuation)
found a V7-to-V7 decoding mismatch and reproduced custom-policy drift.

Delivered in **Slices 3–5A** (`0.13.0`) and hardened in **Wave 1 (`PartsV7`)**,
[`QuiescentSync`](/transfer/sync/src/stream/checkpoint.rs) is the
**opt-in, forward-only** writer continuation wrapper over
[`SyncStream`](/transfer/sync/src/stream/mod.rs) and
[`Walker`](/tree/compare/src/walker.rs). All legacy `Coordinated` (`Parts` v3),
`SyncCursor` (`SyncParts` v4–v5), and earlier `PartsV6` checkpoints are retired
with zero compatibility or migration shims.

- **Zero overhead for in-process callers:** Consumers that do not pause/resume
  (such as `jj-waltz` or `mirror()`) run `SyncStream` directly with zero
  checkpoint state, zero `Arc<DirectorySelection>` allocation, and zero context
  hashing.
- **Saved state and limits:**
  `PartsV7<C>` stores `version = 7` (`PARTS_V7_VERSION = 7`), roots, `FailPolicy`,
  a fingerprint of the caller-supplied `DirectoryInput`, optional policy identities,
  per-lane quiescent accounting/outcomes (including accumulated `observed`
  partiality such as `observed.scoped`, `caller_pruned_children`,
  recipe evidence when collected, and `materialized_lazy_ancestors`),
  and handle-free `QuiescentFrame<C>` stacks (`relative`, `unvisited`, lane
  contexts, per-frame `focused_scope`, and unentered `pending_children`).
  Current checkpoints preserve [typed effect errors and cleanup events](/transfer/sync/tests/streaming_sync.rs#L18474),
  visible credit, stopped paired descent and [reserved stage names](/transfer/sync/tests/streaming_sync.rs#L18216)
  for pending private creates.
  Live metadata, `AcquisitionCell`s, `StreamScope`s, `AdmittedRoute`s, FDs,
  `ExpandStage`s, `LazyConditional` chains, `RemoveDir`s, `PrivateStage`s, and
  unfinalized `CreateDir`s never cross a checkpoint boundary.
- **Hard pause vs. draining pause:**
  - Both pause methods return `Result<_, CheckpointError>`.
    `QuiescentSync::pause()?` checks `is_pinned()`: at a quiescent paired boundary
    (or completion) it returns `PauseStatus::Paused(PartsV7)`; inside any pinned
    region (`CreateDir`, `CreateIfNeeded`, `Expand`, `RemoveDir`, `PrivateStage`,
    relaxed-permission or pending-mode paired directories, or any unwinding lane)
    it returns `PauseStatus::BusyPinnedRegion` with **zero extra filesystem writes**.
  - `QuiescentSync::drain_and_pause()` steps through the pinned region until its
    closing `Step::Finish` (or `Step::Cleanup`) settles, restoring any relaxed
    permissions and finalizing modes, then emits `PartsV7`.
- **Strict forward-only `resume()` and policy-drift checks (zero migration):**
  `QuiescentSync::resume()` validates `parts.version == 7` (`PARTS_V7_VERSION`),
  rejecting legacy `v3`/`v5`/`v6` checkpoints with
  `CheckpointError::UnsupportedVersion`, rejects mismatched input fingerprints
  or supplied descriptors/identities before route I/O (`CheckpointError::PolicyMismatch`),
  and re-admits all active routes afresh from disk via chained
  `RouteValidator::admit_child` across nested frames so parent-route invalidation
  propagates under `RouteValidation::RevalidateOnChildMutation`. Two absent
  descriptors compare equal. Custom callers must freeze policy and identify
  behavior changes themselves.
- **Fresh-process consumer (`examples/reconcile`):** Runs on `QuiescentSync`
  and `PartsV7` (`examples/reconcile/src/transport.rs`,
  `examples/reconcile/tests/process.rs`), verifying fresh-process pause/resume
  across multi-receiver cohorts, hard `BusyPinnedRegion` vs. `drain_and_pause()`
  inside pinned scopes, caller-prune survival, preserve/refusal lane isolation,
  pre-mutation rejection of mutated policies, and rejection of legacy `v5`/`v6`
  checkpoints.

---

## Retired legacy continuation archive (`Coordinated` / `SyncCursor`, deleted in `0.13.0`)

> [!NOTE]
> The sections below are retained solely as historical provenance for the retired
> `Coordinated<C>` (`Parts` v3) and `SyncCursor<C>` (`SyncParts` v4–v5) model,
> which was completely removed in `0.13.0`. Do not code against `Parts`/`SyncParts`
> or `SyncCursor`; use `QuiescentSync` and `PartsV7` above.

An accepted immediate assessment can coexist with
an unfinished directory, an unstarted application and a lane waiting at an ancestor.
Read those dimensions separately before deciding whether a run can advance or
whether its result is sufficient for a consumer.

The [walk tutorial](/examples/walk/TUTORIAL.md) instead imagines the broader architecture
through an older, bounded byte-copy/generated-finish specimen. Its request/ack,
retry and generated-output protocol is **not** the production sync cursor API.

## Start with the owner of each obligation

| Question | Inspect | Meaning |
| --- | --- | --- |
| Which trees and interpretation? | `Parts.bindings` | Stable target IDs, absolute native roots, policy descriptor, policy/context-schema/comparator identities and initial context. Matching descriptors promise matching caller behavior; they do not inspect code. |
| Where can each lane continue? | `heads()`, `Parts.frames` | Accepted partial ancestors and lane-local positions, not a global scalar offset. |
| Which descendants remain? | `GroupFrame.remaining`, `ChildEdge.members` | Ordered paired-child suffixes with target indices and inherited contexts. Indices refer to the original bindings, not a compact live runtime. |
| What has already been learned? | `LaneFrame`, lane summaries | Direct/subtree divergence and accepted reductions. Active ancestor evidence need not yet be folded into closed summaries. |
| Is control still open? | `Parts.window`, `current_token()` | The current group's prune window. Saved sequence/subsets survive; the runtime token does not. |
| Which current applications remain? | `SyncCursor.current()`, `pending()`, `SyncParts.current` | A barrier of exact selections and per-lane dispositions, separate from comparison acceptance. |
| Why did a lane end? | Comparison `LaneStatus`, sync `LaneTotals.end` | Complete, failed or explicitly abandoned are different outcomes. Failed/stopped lanes are not reattached by resume. |
| What actually happened? | `reports()` and `LaneTotals.completed` | Returned effect progress, including partial failures; not inferred from planned work or comparison counts. |

`parts()` provides owned data; `into_parts()` transfers it. For comparison,
`prefix_summaries()` projects active ancestor evidence without closing frames.
Sync's `reports()` uses that projection. Neither is a request to inspect more files.
Use these APIs for live diagnostics; they do not require introducing serialization.
The concrete JSON below belongs only to the example's transport.

An active child's edge stays at its parent's `remaining` front until return.
Seeing that edge and a deeper frame is therefore **not duplicate queued work**.
Another lane can wait above that child because it is not a member of the edge.
Inherited `context` is accepted policy input/residual obligation, not a reconstructed
filesystem fact. Resume does not readmit all ancestors to rediscover it.

## Four different meanings of accepted

1. **Assessment accepted:** a successful immediate group contribution is committed
   before delivery, including clean outcomes. Child edges and ancestors may still
   be open. Comparison alone never acknowledges filesystem mutation.
2. **Application disposed:** `ApplicationState` is `Unstarted`, `Accepted`, `Failed`
   or `Abandoned`. Only `Unstarted` blocks advancing the current barrier.
   `Accepted` means this selected batch has no outstanding application obligation;
   it does not finish its paired children or certify root equality.
3. **Directory returned:** once its participating child obligations are disposed,
   the lane's directory can fold into its parent. Different lanes can return at
   different times on the shared DFS stack.
4. **Lane satisfied:** successful root exhaustion without terminal end reason or
   explicit traversal prune. This is the sync report's `satisfied`, not a synonym
   for a clean pre-application comparison.

`ApplicationNeed::None` is accepted directly without dispatching effects. Otherwise
apply the cursor's pending batch via `apply`/`apply_many`, even if immediate
`work()`/`planned` is zero: a retained target-only container can still owe recursive
descendant work. Never implement a zero-count shortcut instead of this contract.

`prune_here` abandons selected paired-child memberships, not the immediate batch.
`stop_lanes` abandons future lane obligations. Visitor preservation is different:
it is a declared policy choice and can coexist with successful policy satisfaction.
After every current application is disposed, `settle()` closes the window and
folds ready returns **without** inspecting a new directory. A subsequent pull can
start the next group. All started I/O work joins before returned boundaries;
there is no saved interior cursor inside an opaque recursive copy or removal.

## Inspect a real A-accepted/B-unstarted checkpoint

The fixture uses existing real paired directories so `d` remains a traversal
obligation rather than becoming an opaque source-only copy. From the repository root:

```sh
cargo build --offline --manifest-path examples/reconcile/Cargo.toml
fixture=$(mktemp -d /tmp/opencode/continuation-guide.XXXXXX)
mkdir -p "$fixture/source/d" "$fixture/a/d" "$fixture/b/d" "$fixture/checkpoints"
printf payload > "$fixture/source/root"
printf child > "$fixture/source/d/leaf"
examples/reconcile/target/debug/reconcile start \
  --source "$fixture/source" --target A="$fixture/a" --target B="$fixture/b" \
  --copy-policy copy --cursor "$fixture/checkpoints/run.json" \
  --groups 1 --applications 1
```

Inspect, but do not hand-edit, the semantic fields in the saved JSON:

```sh
python3 - "$fixture/checkpoints/run.json" <<'PY'
import json, sys
snapshot = json.load(open(sys.argv[1]))
state = snapshot["state"]
comparison = state["comparison"]
ids = [target["id"] for target in comparison["targets"]]
print("versions:", snapshot["version"], state["version"], comparison["version"])
print("lanes:", [(name, lane["status"]) for name, lane in zip(ids, comparison["lanes"])])
for frame in comparison["frames"]:
    print("partial frame:", frame["relative"], "remaining:", frame["remaining"])
current = state["current"]
print("applications:", [] if current is None else [
    (ids[app["target"]], app["state"]) for app in current["applications"]])
print("control window:", comparison["window"])
PY
```

Expected reading at this boundary:

- Transport/sync/comparison versions are independently **4 / 4 / 3**. They are not
  crate versions. Use the example's decoder followed by production `from_parts`;
  syntactically valid JSON alone does not validate semantic consistency.
- A and B remain `active`; the root frame's native relative path is empty.
  Its remaining `d` edge has members 0 and 1. On Unix, `d` is units `[100]`;
  these are native bytes, not a replacement-character string encoding.
- A's application is `accepted`; B's is `unstarted`. A has copied `root` once,
  B has not. Both have accepted the immediate comparison, neither has visited `d`.
- The control window is still open. Both `satisfied` reports are false.
  An active root may already appear in projected `changed_dirs`; that is known
  divergence evidence, not proof its return has been folded.

Continue with three independent process invocations:

```sh
examples/reconcile/target/debug/reconcile resume \
  --cursor "$fixture/checkpoints/run.json" --groups 0 --applications 1 --apply-only B
examples/reconcile/target/debug/reconcile resume \
  --cursor "$fixture/checkpoints/run.json" --groups 0 --applications 0
examples/reconcile/target/debug/reconcile resume \
  --cursor "$fixture/checkpoints/run.json" --groups 10 --applications 10
```

| Boundary | Accepted state | Remaining obligation |
| --- | --- | --- |
| Start | A applied; B pending | B's immediate root batch, then paired `d` for both |
| Apply-only B | Both root applications accepted; control open | Paired `d`, then root returns |
| Zero budgets | Control settled; no new inspection | Same unvisited `d` edge; roots still incomplete |
| Final drive | One new `d` group, two applications; both lanes satisfied | None in this lineage |

Verified on Linux: both destinations end with two copied files / 12 copied bytes
each; resumed structural-root hook counts are zero. Final `observed.files_added`
remains 2 per lane: it describes **pre-application observations**, not current drift.
The CLI's visitor also conservatively marks assessment `scoped`, even with no
preserve rule; this run demonstrates policy satisfaction, not `Summary::is_clean()`.
The existing [process tests](/examples/reconcile/tests/process.rs) additionally
exercise different deep heads, return-before-sibling, failures and terminal resume.

## What restoration validates, refreshes and trusts

`from_parts` validates data without filesystem access. Rebuild compatible runtime
policies/appliers, explicitly `bind`, then obtain a new `current_token()` if control
is needed. Restoring does not reemit the accepted group or replay accepted ancestor
and root admission. Terminal continuation needs no access to missing tree roots.

An outstanding `DirectoryDecision<C>` is an `Arc<DirectorySelection<C>>`, owned by
inspection's common semantic validator. It retains the complete selected name
union, presence/kinds, comparison, baseline/action, authority, inherited interior
context and coverage. It contains **neither old metadata nor file bytes**.
Restored unstarted lanes refresh together; every refreshed selection is compared
with its saved decision before any refreshed effect. Valid peers remain runnable
when another lane refuses. Accepted applications are not refreshed or replayed.
Necessary physical routing checks still occur; avoiding policy replay is not
avoiding every metadata lookup.

Matching selected decisions are **not historical content identity**. Two different
size/mtime observations can still select the same `Different`/install action, and
no saved digest is checked. The caller must keep trees and frozen policy stable
across voluntary pauses. Binding, validation and refresh do not turn arbitrary
external edits into a supported fresh scan or authenticate forged accepted results.

Opaque application failure is terminal for its lane, with actual partial effects
counted and no same-continuation retry. Start a fresh comparison after addressing
the cause. Old/forked snapshots can repeat effects. Tree writes and separate cursor
publication are not one transaction, a crash-recovery journal or exactly-once work.

## Coverage: choose the predicate that answers your question

| Need | Current evidence | Does not prove |
| --- | --- | --- |
| Traversal exhausted | `Summary::is_exhausted()` / `state == Complete` | Complete assessment or successful effects |
| Complete assessment | `Summary::is_complete()` additionally rejects pruning, scoped/excluded coverage, stopped paired descent and not-assessed/unsupported/unresolved slots | Equality or full recursive observation of opaque one-sided interiors |
| Clean comparison | `Summary::is_clean()` adds no known differences, under the bound comparator | Byte identity, ownership, reflink sharing or post-effect verification |
| Selected ordinary sync succeeded | Every required `LaneReport.satisfied`; inspect live failures and terminal `end` | Full-root equality outside selected policy; absence of original differences |
| Declared desired/owned program covered | Successful listed lane outcome **and** `ManifestCoverage.complete` | Native workspace/cache adoption or resumable listed interior work |

`Stop::Done` and `is_terminal()` mean no active lane remains: failed or abandoned
lanes can also be terminal. Read every lane's result. `planned` counts immediate
selected namespace work, `completed` actual returned effects, `deviated` action
choices different from baseline, and `retained` intentional boundaries; none is a
recursive payload census. `Comparison::NotAssessed`, `Unsupported` and `Unresolved`
must not be silently interpreted as equality because they emit no normal delta.

## Prospective consumer examples: identity, timestamps and dirents

The following are **example opportunities, not new implemented examples in this
slice**. Existing APIs supply useful pieces; stronger predicates and cross-platform
experiments need their own explicit evidence.

### An up-to-date decision with an honest identity claim

Show identical bytes with different mtimes, then changed bytes with restored
size/mtime. `StatKey` uses regular-file size + exact available mtime; `StatComparator`
selects `mtime,size,mode`, and `SizeAndLink` omits mtime. Symlinks use literal native
targets, while directory equality is structural and still requires child descent.
These are metadata heuristics, not content hashes. A content-identity consumer
would need its own independently justified content evidence/integration; the
current finite fact-demand interface does not supply a built-in digest service.
Changing comparison meaning on resume requires a compatible identity or refusal,
not silently swapping in a stronger or cheaper predicate.

A useful extension would contrast `RefreshOwned(StatChecks)` in-place acceptance
with explicit `RenewOwned` private installation and exact ownership authority.
Equal metadata never grants ownership or private-inode authority. Inode identity,
content equality and reflink extent sharing are separate claims; a dirent inode
alone proves none of the latter two.

### Timestamp preservation versus verified timestamp installation

Demonstrate source mtime preservation on copy/reflink, an unchanged repeat, then
target timestamp precision loss. `Postcheck::Mtime` opts into exact read-back before
publication; default `None` avoids that verification lookup and does not promise
exact representability. It is frozen per sync lane in version4 parts. Directory
mtimes are neither copied nor subtree fingerprints: a child content edit need not
change its parent directory's mtime. No mtime-only pruning example should suggest
otherwise. The historical metadata contract is in `git show cf5dadf5:transfer/sync/README.md`
under “Replacement, permissions, and metadata”; see the [current postcheck
contract](/transfer/sync/README.md#streaming-synchronization-syncstream-and-effectpolicy).

### The same selection over native Linux and other dirents

| Listing backend | Already-available early facts | What an example must not assume |
| --- | --- | --- |
| Default std Unix | Inode hint; kind conservatively `Unknown` | Hidden `file_type()` fallback is not used to fill early kind. |
| Opt-in native Linux | Cached `d_type` and `d_ino`; `DT_UNKNOWN` remains unknown | No size/mtime in dirents; admitted stat-key leaves still require metadata. Linux feature builds require nightly. |
| Windows std | Cached enumeration metadata, reused when needed late | Same syscall costs or Unix inode semantics; runtime verification is still separate. |
| Other std platforms | Hints may be unavailable | An unavailable hint is not absence, exclusion or an unsupported observed kind. |

Build a name/type routing example with explicit Unknown handling, compare default
and native feature results, and count listing, admitted fact, route-check, resume
refresh and postcheck acquisitions separately. Hint accessors perform no fallback
I/O. Early exclusion can avoid child observation; preservation after late metadata
cannot undo that cost. A cached kind is not final replacement authority. Backend
parity and acquisition counts are worthwhile evidence, not automatic latency wins.
The [observation owner](/tree/observe/README.md) and
[feature contract](/README.md#optional-cached-linux-dirents) provide the starting seams.
