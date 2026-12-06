---
type: ImplementationReview
title: Review and major-version enrichment of assessment-first traversal and scoped publication
description: Architectural critique, contradiction fixes, and major-version reforms to assessment-first-rfc0.gpt62a.md covering ObservationPolicy/EffectPolicy separation, streaming scope-backed execution, active-ancestry route admission, and umask-0022-capable two-tier private publication for diff-dirs and jj-waltz.
resource: /design/architecture/assessment-first-rfc0-review0.gem4nh.md
status: draft
generated: { by: "model:google/gemini-4-neon#high", at: "2026-12-06" }
sources:
  - resource: /design/architecture/assessment-first-rfc0.gpt62a.md
    revision: 9de3972
    title: Target implementation RFC under review (R1-R4 and five-slice build order).
  - resource: /design/architecture/transfer-boundaries0.gpt62a.md
    revision: 6e775ddb
    title: Two rounds of directory transfer and traversal experiments.
  - resource: /design/execution/assessment-lowering1.sol62h.md
    revision: 3da80888
    title: Mixed-coordinate action-free observation, late demand, and prepared child handoff.
  - resource: /design/performance/private-subtree0.sol62h.md
    revision: 06769f72
    title: First-wave private direct construction and the cross-parent 0550 rename counterexample.
  - resource: /design/performance/private-subtree-jw1.sol62h.md
    revision: a0f6bb42
    title: Real JW private publication timings, 0700 parent authority matrix, and rollback boundaries.
  - resource: /design/performance/parent-memo1.sol62h.md
    revision: 43ea8a39
    title: Descriptor-free parent memo factorial, user vs. system CPU breakdown, and replacement limits.
  - resource: /design/observation/route-lifetime0.sol62xh.md
    revision: 8b6afced
    title: Route admission traces for fresh add and clean reseed, eager child lookahead, and active-only replay.
  - resource: /doc/consumer/jj-waltz.md
    title: Full jj-waltz consumer needs across add, N1/N2 reseed, listed tracked renewal, and sharing retention.
  - resource: /tree/inspect/src/shared.rs
    title: Current three-stage inspection pipeline and eager post-inspection child route seeding.
  - resource: /tree/inspect/src/epoch.rs
    title: Current flat Mutex<BTreeMap<PathBuf, ...>> route index and parent invalidation on child mutation.
  - resource: /tree/inspect/src/acquire.rs
    title: Per-field AcquisitionCell outcome isolation and demand-masked LiveFacts views.
  - resource: /transfer/sync/src/opaque.rs
    title: Current opaque recursive execution, conditional chains, Expand/Collapse, and parallel flags.
  - resource: /transfer/sync/src/opaque/cohort.rs
    title: Secondary cohort coordinator for promoted opaque children.
  - resource: /transfer/sync/src/kernel.rs
    title: DirectoryScope leases, staging arenas, leaf publication, and remove_private cleanup.
---

# Review: Turning `assessment-first-rfc0` into a Major-Version Leap

**Verdict: endorse the core direction, reform four load-bearing seams before building.**
[The draft RFC](assessment-first-rfc0.gpt62a.md) makes the right foundational call:
observation should be the unit of a directory walk, mirror actions should be an
optional lowering step, and write publication should move to the absent-root
boundary when the caller owns it.

Where the RFC stops short is ambition and structural unification. As written, it
reads like a cautious additive minor release that leaves four expensive dualities
standing:

1. **An observation seam too narrow for `jj-waltz`.** Splitting only before
   action finalization—and starting with unfiltered `StatKey`—leaves early
   pruning (`Policy::names`) and comparison recipes (`Policy::shape`) coupled to
   the old action-producing path.
2. **An unresolved tension between R1 and R2.** Zero queued prepared batches
   (`R2`) conflicts with handing prepared descendants to today's recursive
   opaque `copy_directory` while sharing donor listings across mixed
   source-only/paired lanes (`R1`).
3. **A narrow bolt-on memo (`R3`) over two unaddressed root causes in
   `InspectionEpoch` and `shared.rs`.** The measured ~1 second of user CPU tax
   and 24,026 clean-reseed ancestor rereads come from the flat
   `Mutex<BTreeMap<PathBuf, ...>>`, conflating route-kind with volatile
   directory attributes, and eager seeding of 1,500 unentered child routes.
4. **A `0700`-only private-publication gate (`R4`) that disqualifies normal
   Linux users and nested payloads.** Under default `umask 0022` (or any nested
   tracked `0755` directory like `packages/app/node_modules`), the RFC's rule
   refuses private publication—even though a `0700` wrapper arena unlocks the
   same 29–47% speedup safely for every owner-writable donor root.

For a **significant new major version** that delivers a step-change for both
`diff-dirs` and `~/src/jj-waltz`, we should resolve all four seams up front so
the workspace converges on **one traversal engine, one active-ancestry route
model, streaming scope-backed execution, and two-tier private publication**.

---

## 1. Review of Decisions R1–R4

### R1 · Public walk: Split `Policy` into `ObservationPolicy` + `EffectPolicy`, and fix the Rust pull contract

**What the RFC gets right.** Read-only callers must never construct `Action` or
`InstallLeaf` just to observe a tree. Missing lane, known-absent path,
unrequested fact, and failed read must stay four distinct states.

**Gap 1: Unfiltered `StatKey` observation leaves `jj-waltz` on the old path.**
In [`shared.rs`](/tree/inspect/src/shared.rs#L478-L757), inspection is not a
single observation block followed by action construction; it has three distinct
stages:

1. `admit()` (`Policy::names`) runs *before* statting children so callers like
   JW's `Auxiliary` visitor can prune `.git`, `.jj`, tracked trees, and
   unselected paths without I/O.
2. `Policy::shape()` runs *after* kind resolution and *before* metadata/content
   reads to choose `Assessment::Omit`, extra `SideDemands`, or a
   `ComparisonRecipe` (sampled XXH64/XXH3-128, exact bytes, Btrfs extents).
3. `Policy::select()` lowers `(Shape, Comparison, Facts)` into `Action`,
   `InstallAuthority`, and `Interior<Context>`.

The lowering prototype (`assessment_lowering.rs`) bypassed stages 1 and 2
entirely. If the major-version neutral walk does the same, JW cannot adopt it
without either losing early pruning or maintaining two parallel inspection
engines.

**Proposed reform:** Split today's monolithic `Policy` trait into two composable
traits:

- **`ObservationPolicy` (`tree/inspect`, read-only, `Sync`):**
  - `Context`: inherited region state (e.g., JW's `Search` vs. `SelectedMirror`,
    or `()` for plain walks).
  - `names(&Context, &mut NameAdmissions)`: early admission returning
    `Observe` or `Prune`—an *observation boundary*, never an `Action::PreserveTree`.
  - `shape(&Context, &mut ShapeDemands)`: chooses `Compare(Recipe)` vs. `Omit`
    and any consumer `SideDemands` before metadata/content acquisition.
  - Default `ObserveAll` + `StatKey` requires zero boilerplate for plain callers.
- **`EffectPolicy` (`transfer/sync` or selection layer, optional):**
  - Pure lowering from a live borrowed `ObservedLane<'_>` + `Context` to a
    validated `DirectorySelection<C>` / `PreparedDirectory<C>`, enriching only
    the lane's extra `ExecutionDemand` (e.g., `literal_link`, source `mtime`) on
    the same live `AcquisitionCell`s.

**Bonus unlock for `jj-waltz`:** Separating observation from effect lowering
cleanly resolves the [October 28 retention-vs-sharing gap](/doc/consumer/jj-waltz.md#october-28-fit-gaps):
an `EffectPolicy` can see `Comparison::Equal` plus a Btrfs/extent fact and lower
it to an explicit `RenewOwned` install *without* falsifying the baseline
comparison as `Different`.

**Gap 2: Pull-vs-push contradiction and Rust borrowing ergonomics.**
The RFC says *"The walker is pulled by the consumer. A live group is lent only
until its choices are committed"*, then sketches push callbacks (`on directory`,
`on finish`). In Rust, a pull iterator cannot implement `std::iter::Iterator`
while lending a `LiveGroup<'_>` tied to `&mut walker`, and dual `FnMut`
callbacks (`on_directory` + `on_finish`) cause chronic double-borrow conflicts
when both need `&mut AppState`.

**Proposed reform:** Expose an explicit **pull step state machine** as the
primary API, with a thin `drive()` push helper layered on top:

```rust
enum Step<'w, C, A> {
    Group(GroupVisit<'w, C, A>), // lends live donor/target observations + lowering seam
    Finish(DirFinish<C, A>),     // postorder completion for one (lane, coordinate)
}
```

- Calling `walker.next_step()?` returns `Option<Step<'_, C, A>>`.
- `GroupVisit` exposes per-lane `ObservedLane<'_>` views (and optional
  `prepare_lane(lane, &effect_binding)`). Calling `visit.commit(decisions)`
  consumes the borrow, drops the live fact slab, pushes only compact chosen
  child edges (`(OsString, SmallVec<(LaneIdx, Sides, C)>)`) and per-lane
  accumulators `A`, and releases the `SourceLease`.
- Dropping `GroupVisit` without committing is explicitly defined (either default
  no-descent + lane-abandon, or explicit `abort()`), preventing silent partial
  state.
- `Step::Finish` yields the lane's folded accumulator `A` and `Coverage`
  postorder—even for empty directories—and hands the parent's mutable
  accumulator back (or yields the root result).
- This shape also maps 1:1 onto [Kubeless `Inline` turns](/design/architecture/kubeless-execution1.gpt62s.md#smallest-useful-receiving-proof)
  and explicit budget stops without fighting closure captures or GAT lifetimes.

**Gap 3: Clean up structural root gating.**
[`shared.rs`](/tree/inspect/src/shared.rs#L295-L365) currently synthesizes a
1-slot fake directory listing (`DirectoryAdmission::RootGated`) to run root
admission through the entry pipeline. For the major version, replace that with
explicit **root binding** that establishes each lane's initial `Sides { source,
target }` and initial `Context` before the first `GroupVisit`.

**Invariant to codify in Slice 1:** [`AcquisitionCell`](/tree/inspect/src/acquire.rs#L324-L330)
already stores `metadata` and `link` outcomes in separate fields and masks
`LiveFacts` per lane's `Demand`. Codify as a hard Slice 1 contract test that a
failed late `literal_link` or `file-comparison` read for lane A **never poisons**
lane B's `kind`/`attributes` observation in the same shared cell, and a
successful late read for lane A **never leaks** into lane B's already-masked
view.

---

### R2 · Retention & Lowering: Resolve the R1/R2 contradiction with Streaming Scope-Backed Execution

**The hidden contradiction in the RFC.**
Trace the RFC's own A/B worked example (`new/{a, empty/, link -> a}`, where A
lacks `new` and B has paired `new`) under R2's rule (*"Start with zero queued
future prepared groups"*):

- If the neutral walker descends into `new` and `new/empty` for both A and B so
  they share one donor listing, **and** A executes via today's opaque recursive
  `copy_directory` invoked at `root`, then either:
  1. A must pin prepared batches for the entire `new` subtree until dispatch
     (violating R2—the exact problem `assessment-lowering1.sol62h.md` flagged
     when it pinned three batches), **or**
  2. A invokes opaque `copy_directory` at `root` without descending in the
     walker, forfeiting shared donor acquisition with B whenever `SourceSession`'s
     idle cache evicts on wide trees (violating R1's mixed-lane goal).

**Proposed reform: Streaming Scope-Backed Execution driven by the ONE neutral walker.**
Because the neutral walker already delivers deterministic **pre-order
`GroupVisit`** and **post-order `DirFinish`** per `(lane, coordinate)` for
*both* paired and one-sided edges, `transfer/sync` no longer needs a second
opaque recursive walker for source-only copies, conditional creation, or
paired/missing cohorts:

1. **On pre-order `GroupVisit` at `root`:**
   - A sees source-only `new` → `Action::Directory { Create }`. Instead of
     launching an opaque recursive copy immediately, A opens a child
     `DirectoryScope` (either visible `Create` or a `PrivateRoot` stage) as its
     child `Context`/frame state and tells the walker: *descend `new` with
     `Sides { source: true, target: false }`*.
   - B sees paired `new` → tells the walker: *descend `new` with
     `Sides { source: true, target: true }`*.
2. **On joined `GroupVisit` at `new` (1 donor listing, 0 queued batches):**
   - A lowers `new`'s live donor view, enriches `literal_link` for `link`, and
     installs `a` and `link` directly into A's open `DirectoryScope`!
   - B compares `new/a` (collision) and `new/empty` using the exact same live
     donor cells.
   - Both descend `new/empty` together (1 donor listing).
3. **On post-order `DirFinish` of `new/empty`, then `new`:**
   - A's `DirFinish` for `new/empty` finalizes `new/empty`'s directory mode and
     drops its `DirectoryScope`.
   - A's `DirFinish` for `new` cleans its arena, finalizes `new`'s mode—or, if
     `new` is a `PrivateRoot`, runs the single `renameat2(RENAME_NOREPLACE)` and
     credits the subtree—and drops its `DirectoryScope`!

**What this single architectural move achieves:**
- **Eliminates the R1 vs. R2 contradiction completely:** zero queued future
  prepared batches *and* zero repeat donor listings on mixed A-missing / B-paired
  workloads.
- **Retires the 3-walker sprawl:** [`PolicyWalk`](/tree/compare/src/walk.rs),
  [`Coordinated`](/tree/compare/src/coordinated/mod.rs), and the duplicate
  cohort scheduler in [`opaque/cohort.rs`](/transfer/sync/src/opaque/cohort.rs)
  all collapse into thin projections over **one neutral traversal core**.
- **Unifies N2 `jj-waltz` cohort sharing:** closes the [fit gap](/doc/consumer/jj-waltz.md#october-28-fit-gaps)
  where source-only copies, conditional `CreateIfNeeded` chains, and mixed
  missing/paired receivers couldn't share donor enumeration in the main frontier.
- **Makes `PrivateRoot` publication a natural `DirFinish` hook** instead of
  threading `private: Option<&PrivateRoot>` through `Applier`, `LaneCall`, and
  `opaque.rs`.

**Honest boundaries for coupled operations and continuation:**
- **`CreateIfNeeded` (conditional wildcard ancestors like `packages/*/node_modules`):**
  Fits streaming cleanly via the same lazy `Conditional` scope chain already in
  `opaque/cohort.rs`—materialize uncreated ancestors on the first actual child
  effect, finalize/drop on `DirFinish`.
- **`Expand` (replace leaf with directory):** Fits streaming cleanly—open a
  staged `DirectoryScope` on pre-order, populate during descent, and on
  `DirFinish` unlink the old leaf + `rename` the finalized stage into place.
- **`Collapse` (replace directory with leaf):** Requires verifying that no
  descendant is preserved before replacing the directory. Keep this explicit:
  either stage the replacement leaf before descending the target-only directory
  (publishing on `DirFinish` only if `kept == false`), or isolate two-pass
  `Collapse` as a bounded helper.
- **Resumable continuation (`SyncCursor` / `Parts`):** Live `DirectoryScope`s,
  open private stages, unfinalized `Create`/`Expand`/`Collapse` regions, and
  unmaterialized `CreateIfNeeded` chains **cannot cross a checkpoint boundary**.
  Define two explicit coordinate classes:
  - *Quiescent coordinates* (paired directories with no open staging/private-root
    or unfinalized creation lease): directly checkpointable.
  - *Pinned regions* (active private root, unfinalized creation/replacement, or
    active conditional chain): calling `pause()` drains/settles the pinned
    region to its closing `DirFinish` (or returns `BusyPinnedRegion` if the
    caller requested a hard non-draining stop) before emitting `Parts`.
  - Crucially, **in-process consumers like `jj-waltz` do not use `SyncCursor`
    persistence at all**—making checkpoint projection an opt-in wrapper over the
    streaming walker eliminates the eager `Arc<DirectorySelection>` allocation
    on clean directories noted in [`doc/consumer/jj-waltz.md`](/doc/consumer/jj-waltz.md#october-28-fit-gaps).

---

### R3 · Parent Identity & `InspectionEpoch`: Fix the root causes, not just a `DirectoryScope` boolean

**What the existing data actually proved.**
The RFC proposes adding a narrow positive-only boolean memo inside
`DirectoryScope` as Slice 5 while leaving `InspectionEpoch` and `shared.rs`
structurally unchanged. Look back at what the experiments actually measured:

1. **User CPU tax of the flat `BTreeMap` ([`parent-memo1.sol62h.md`](/design/performance/parent-memo1.sol62h.md#route-counts)):**
   At 1,500 deep packages, `indexed` spent **1,398 ms user / 752 ms sys CPU**
   vs. `uncached`'s **445 ms user / 1,328 ms sys CPU**—nearly **1 full second of
   pure user-space overhead**! Look at [`epoch.rs`](/tree/inspect/src/epoch.rs#L124-L206):
   every `epoch.directory(path)` call loops over all 37 path components, clones
   `PathBuf`, locks `Mutex<BTreeMap<PathBuf, Arc<OnceLock<...>>>>`, and allocates
   per-prefix cells.
2. **Self-inflicted parent invalidation ([`epoch.rs`](/tree/inspect/src/epoch.rs#L192-L194)):**
   Every leaf `rename` calls `epoch.invalidate_subtree(destination.path)`, which
   unconditionally executes `entries.remove(parent)` solely because the parent's
   `mtime` changed—causing 13,502 parent re-stats even though 16,505 of 19,508
   route checks only needed **route-kind** (is every ancestor still a real
   directory?), not parent `mtime` or permissions!
3. **Eager unentered-child seeding ([`shared.rs`](/tree/inspect/src/shared.rs#L175-L207)):**
   Immediately after inspecting a wide directory, `inspect_group_with_work`
   loops over all 1,500 child directories and calls `epoch.directory()` /
   `epoch.acquired_directory()` on every one *before descending into the first*,
   causing the **1,517 / 3,015** peak index spike in
   [`route-lifetime0.sol62xh.md`](/design/observation/route-lifetime0.sol62xh.md#live-reads-and-replayed-retention).
4. **Clean `jw reseed` throwing away live ancestry ([`route-lifetime0.sol62xh.md`](/design/observation/route-lifetime0.sol62xh.md#live-reads-and-replayed-retention)):**
   Clean ordinary reseed creates **1,503 separate short-lived `InspectionEpoch`s**
   (one per comparison group), forcing **24,026 redundant ancestor route reads**
   on directories that are still live on the DFS stack!

**Proposed reform (replace Slice 5's narrow boolean with a clean 3-part route model):**

1. **Separate Route-Kind Admission from Endpoint Attributes in `InspectionEpoch`.**
   - `admit_route(path)` establishes only that every prefix up to `path` is a
     real non-symlink directory.
   - `read_endpoint_attributes(path)` (used by `ensure_writable`, arena repair,
     and native guards) reads `Metadata` on demand without conflating its
     freshness with ancestor route-kind.
   - Under `RouteValidation::ScopeStable` (default for caller-owned stable
     trees), child creates/renames/unlinks invalidate the parent's *attributes*,
     **not** its *route-kind*. Under `RouteValidation::RevalidateOnChildMutation`
     (opt-in strict mode for callers wanting the ordinary symlink-swap
     recheck), child mutations invalidate parent route-kind too.
2. **Replace the flat `BTreeMap<PathBuf>` with an Active-Ancestry Route Stack.**
   - Active DFS frames carry a lightweight, reference-counted parent-linked
     `AdmittedRoute` node (`parent: Option<Arc<AdmittedRoute>>`, `name: OsStr`,
     `valid: AtomicBool`).
   - Entering a child directory verifies only the *single new component* relative
     to its already-admitted parent route (1 component check instead of 37
     `BTreeMap` lookups + 37 `PathBuf` clones!).
   - Finishing a frame postorder drops its `AdmittedRoute` automatically—directly
     realizing the replayed **3,015 → ~18** peak entries with zero `BTreeMap`
     mutex contention and zero `range()` invalidation scans.
   - Retain a small fallback path-index only for non-DFS / random-access callers
     (e.g., `apply_public` or unsorted listed manifests).
3. **Delete eager unentered-child seeding in [`shared.rs`](/tree/inspect/src/shared.rs#L175-L207).**
   - Admit a child directory's route when the walker *enters* that child, not
     when its wide parent finishes listing.

**Payoff:** This captures `R3`'s parent-reuse win *structurally* across **all**
operations (leaf publish, directory create/remove, listed tracked install) **and**
cuts the ~1 s `BTreeMap` user-CPU tax on `jw add` **and** removes the 24,026
redundant ancestor route reads on clean `jw reseed`.

---

### R4 · Private Publication: Unlock Real-World `jj-waltz` (`umask 0022`, Nested Parents, Multi-Root, Parallelism)

**The critical adoption blocker in the RFC.**
The RFC restricts private publication to:
- immediate parent owned by euid with mode **`0700`**,
- **one** selected root,
- **serial** execution,
- `CopyPolicy::ReflinkRequired`,
- Linux only.

Look at the authority matrix in [`private-subtree-jw1.sol62h.md`](/design/performance/private-subtree-jw1.sol62h.md#parent-authority):
the test shell happened to inherit `umask 0077`, making workspace roots `0700`.
On standard Linux workstations (`umask 0022` or `0002`), a newly created
workspace root is **`0755`** (or `0775`), and tracked routing directories (like
`packages/app/` above `packages/app/node_modules`) are **`0755`**. Under the
RFC's rule, **almost every real `jw add` user and every monorepo nested payload
would silently miss the 23–30% whole-command speedup!**

**Why the `0700` parent restriction existed—and how to lift it safely.**
In [`private-subtree0.sol62h.md`](/design/performance/private-subtree0.sol62h.md#what-ran),
a nested `0700` staging wrapper was rejected for **one specific reason**: when
the donor **root directory itself** had read-only mode `0550`, finalizing the
root to `0550` *inside* the wrapper and then renaming it out of the wrapper into
the parent failed with `EACCES` (because cross-parent `rename` of a directory
modifies its `..` entry, so Linux checks `MAY_WRITE` on the moved directory).

Notice what that counterexample *did not* forbid:
- All **interior** `0550` subdirectories inside `payload/` are NOT reparented
  during the root rename, so they can be finalized to `0550` *inside* the `0700`
  wrapper with zero issue!
- For the 99.9% of real payloads whose **root directory itself is owner-writable**
  (`0755`, `0750`, `0700`—e.g. `node_modules`, `.venv`, `target`), finalizing the
  root inside a `0700` wrapper leaves it owner-writable, so cross-parent
  `renameat2(wrapper/payload, parent/node_modules, RENAME_NOREPLACE)` succeeds!

**Proposed reform: Two-Tier Staging Placement.**

| Tier | Immediate parent precondition | Stage layout | Isolation & mode behavior |
| --- | --- | --- | --- |
| **Tier 1 (Private parent)** | `uid == euid && (mode & 0o7777) == 0o700` | Same-parent sibling: `parent/.diff-dirs-stage-<id>` | Same-parent `renameat2(RENAME_NOREPLACE)`. Supports pre-publish finalization even for read-only (`0550`) donor roots. |
| **Tier 2 (Owner-controlled non-group-writable parent)** | `uid == euid && (mode & 0o022) == 0` (e.g., `0755`, `0750`) | `0700` wrapper arena: `parent/.diff-dirs-stage-<id>/root` | Wrapper `0700` prevents any other non-root user from traversing the half-built subtree (strictly stronger privacy than visible construction!). Parent lacks group/other write bits, preventing third-party renames inside parent. Owner-writable donor roots (`mode & 0o200 != 0`) finalize **before** `renameat2(RENAME_NOREPLACE)`. |
| **Tier 2 + read-only donor root (`0550`)** | Same as Tier 2, donor root lacks owner-write | Same `0700` wrapper | Explicit caller policy choice: `PublishThenRestrictRoot` (all contents + interior `0550` dirs finalized pre-publish; root `chmod 0550` runs immediately post-rename—still strictly tighter than visible construction) **or** `RequirePrePublishRootMode` (refuse/fallback). |
| **Ineligible** | Foreign UID, or group/world-writable parent (`0775`, `0777`, e.g. `/tmp`) | None | Refused (under `RequirePrivate`) or falls back to visible construction before effects (under `PreferPrivate`). Never `chmod`s the parent. |

**Four additional R4 upgrades for the major version:**

1. **Multiple selected absent roots:** Do not hard-code a single-root limit.
   Private publication is a per-absent-root policy on `Action::Directory { Create }`.
   Monorepo workspaces with `node_modules`, `.turbo`, and `packages/*/node_modules`
   publish each absent root independently. Crediting stays honest: each root is
   credited at its own `renameat2`; if root #2 fails, root #1's already-published
   progress is reported in `failure.completed` (matching the RFC's own
   post-publication boundary rule).
2. **Parallel leaf & subdirectory construction inside a private root:** Inside a
   newly owned private root, every target leaf is absent and opened with
   `O_CREAT | O_EXCL` at disjoint names—zero arena mutex contention, zero
   parent-route re-admission, zero collision races. Allowing parallel workers
   inside a private root (just like [`opaque.rs:343`](/transfer/sync/src/opaque.rs#L343)
   already enables for `observed_target_directory.is_none()`) multiplies the
   direct-construction speedup on warm multi-core Btrfs!
3. **Decouple from `CopyPolicy::ReflinkRequired`:** Direct construction removes
   12,000 leaf renames and 1,500 arena mkdir/rmdir pairs under `ReflinkOrCopy`
   and `Copy` as well. Keep publication policy orthogonal to byte-copy policy.
4. **Portable primitive abstraction & operational hygiene:**
   - Name the kernel capability abstractly (`atomic_noreplace_rename`: Linux
     `renameat2(RENAME_NOREPLACE)`, macOS `renameatx_np(RENAME_EXCL)`, explicit
     `Unsupported` on platforms/filesystems lacking it—never a check-then-rename
     fallback).
   - Run `DirectoryScope::reserve_names` against the parent directory's observed
     names so the private stage prefix can never collide with an unrelated sibling.
   - Document the crash boundary clearly for JW: Linux has no `O_TMPFILE` for
     directories, so `SIGKILL` leaves an orphan stage directory; JW may trap
     `SIGINT`/`SIGTERM` for best-effort rollback, while `diff-dirs` makes no
     crash-recovery promise.

---

## 2. Beyond `jw add`: Full-Spectrum Impact on `~/src/jj-waltz`

The RFC's write-side story focuses almost entirely on fresh `jw add`. With the
four reforms above, the major version delivers a compound leap across **all
four** real `jj-waltz` workflows documented in [`doc/consumer/jj-waltz.md`](/doc/consumer/jj-waltz.md):

| `jj-waltz` workflow | Status in `assessment-first-rfc0` | Status with these reforms |
| --- | --- | --- |
| **`jw add` (fresh ignored payload)** | Faster only for single root, serial, `umask 0077` (`0700` parent) | Fast under default **`umask 0022`**, nested tracked `0755` parents, **multiple selected roots**, and **parallel** direct leaf creation inside private roots |
| **`jw reseed` (clean N1 / N2)** | Unchanged; still creates 1,503 per-group `InspectionEpoch`s and eager `DirectorySelection`s | **Active-ancestry route stack** eliminates 24,026 redundant ancestor route checks; **opt-in checkpointing** eliminates eager `DirectorySelection` allocation for clean in-process runs |
| **`jw reseed` (mixed / updating N1 / N2)** | Mixed A-missing / B-paired sharing blocked by R2 zero-queue vs. opaque `copy_directory` | **Streaming scope-backed walk** shares 1 donor listing across missing + paired receivers with 0 queued batches; newly added absent subtrees (e.g., new packages) can also use private-direct above a size/policy threshold |
| **`jw` tracked listed renewal (`ListedPhase`) & sharing retention** | Unmentioned | **Route-kind vs. attribute split** removes repeated parent route invalidation during tracked installs; **observation/lowering split** cleanly unlocks `Equal` + non-shared → `RenewOwned` without falsifying comparison verdicts |

---

## 3. Parallelism Architecture (Filling the RFC's Unspecified Axis)

The RFC omits how parallelism interacts with Slices 1–5 (Slice 4 is explicitly
serial; Slice 2 mentions reusing the ordered frontier without explaining how
caller-owned descent works with parallel prefetch). A major version should state
all three concurrency axes explicitly:

1. **Within-group parallel observation & comparison:** Because
   `ObservationPolicy` (`names` + `shape`) is pure and `Sync`, `tree/inspect`
   continues running metadata acquisition, `StatKey`, and `ComparisonRecipe`
   checks in parallel over wide directories (`items.len() >= 64`) before
   yielding `GroupVisit`.
2. **Inter-directory parallel prefetch (pure read-only / paired walks):**
   When a walk is driven by a pure `ObservationPolicy` with deterministic
   descent rules (like `Walk` or a pure postorder `Reducer`), a parallel frontier
   can prefetch child directories ahead while delivering `Step::Group` and
   `Step::Finish` in deterministic native-name DFS order. When a consumer
   mutates the target tree during streaming sync, target-side prefetch must stay
   sealed against live mutations (while source-side prefetch or disjoint-lane
   work remains safe).
3. **Parallel sibling execution inside writers:**
   - Inside a `PrivateRoot` (or any absent `Create` subtree), sibling leaf
     creation and independent subdirectories run in parallel with zero leaf
     staging and zero parent-route invalidation contention.
   - Across disjoint lanes in an N2 cohort, per-lane `DirectoryScope`s and
     active-ancestry route stacks have zero shared mutable `BTreeMap` lock.

---

## 4. Major-Version Cleanup & Revised Build Sequence

Because this is a **major version**, use the staged parity gates during
development, then cleanly retire legacy complexity before cutting the release:

- **Retire or quarantine `LegacyFull`:** Move `ObservationProfile::LegacyFull`
  out of the hot path in `shared.rs` into a thin compatibility adapter (or
  remove it at the major version boundary if no maintained consumer requires it).
- **Collapse the three walkers into one core:** Make `Walk` / `PlanWalk`,
  resumable `Coordinated` / `SyncCursor`, and in-process streaming `Sync` thin
  projections over the single neutral traversal engine in `tree/compare`.
- **Retire `transfer/sync/src/opaque/cohort.rs`:** Once streaming scope-backed
  execution handles mixed source-only / paired / `CreateIfNeeded` cohorts in the
  unified walker, the secondary opaque cohort scheduler is redundant.
- **Delete eager child route seeding** in [`shared.rs:175-207`](/tree/inspect/src/shared.rs#L175-L207).

### Revised Slice Order and Expanded Gates

| Slice | Owner | Key additions over `assessment-first-rfc0` | Additional verification gates |
| --- | --- | --- | --- |
| **1. `ObservationPolicy` + neutral live group** | `tree/inspect` | Split `Policy` into `ObservationPolicy` (`Context`, `names`, `shape`/recipes) + `EffectPolicy`. Explicit root binding (drop fake 1-slot `RootGated`). Delete eager child route seeding. | Mixed A/B parity **plus** early-pruned `.git`/JW-style `Auxiliary` observation with zero stat on pruned subtrees; `AcquisitionCell` cross-lane error-isolation test (A's failed `read_link` or `file-comparison` never poisons B's `StatKey` view). |
| **2. Pull-step neutral walker + active-ancestry routes** | `tree/inspect`, `tree/compare`, `tree/api` | Pull `Step::Group(GroupVisit)` / `Step::Finish(DirFinish)` API + thin `drive()` helper. Active-ancestry `AdmittedRoute` stack + route-kind vs. attribute split in `InspectionEpoch`. | Replayed peak route entries (`~18` vs. `3,015`) achieved **live**, not just in replay; clean `jw reseed` ancestor route count drops from ~27k to ~1.5k; parallel within-group + pure prefetch parity tests. |
| **3. Streaming scope-backed lowering & execution** | `transfer/sync` | Drive `DirectoryScope` (normal, `CreateIfNeeded`, `Expand`) from neutral `GroupVisit`/`DirFinish` with **0 queued batches**; explicit quiescent vs. pinned-region continuation boundary; opt-in checkpoint projection so in-process JW skips clean `DirectorySelection`s. | Mixed A-missing / B-paired mirror executes in one pass with **0 queued batches and 0 repeat donor listings**; `Collapse` retained-descendant refusal; fresh-process continuation pause/resume at quiescent boundaries + refusal/drain inside pinned regions; `Equal` → `RenewOwned` lowering test. |
| **4. Two-tier private publication (multi-root + parallel)** | `transfer/sync`, JW | Tier 1 (`0700` sibling) + Tier 2 (`0700` wrapper under `0755` euid-owned parent); explicit `PublishThenRestrictRoot` vs. `RequirePrePublishRootMode` for `0550` roots; multi-root; parallel private leaves; `CopyPolicy`-agnostic; abstract `atomic_noreplace_rename`. | Full Tier 1 + Tier 2 matrix (`umask 0022`, `0002`, `0077`; nested tracked `0755` parent; `0550` interior under `0755` root; `0550` root under `0755` parent); multi-root partial failure after root #1 publishes; parallel direct FICLONE verification; `0775` group-writable refusal. |
| **5. Integration & full-matrix benchmarks** | `diff-dirs` + JW | Measure combined effects on real `jw add` (`0077` & `0022`, single & multi-root, serial & parallel), clean N1/N2 `jw reseed`, mixed-update N1/N2 `jw reseed`, and tracked `ListedPhase`. | Full 2×2×2 factorial (private-direct × active-route-stack × parallel-private) on Btrfs; report user CPU, sys CPU, wall time, peak live route nodes, and donor listings separately. |

---

## 5. Summary of Decisions Needed Before Building

To lock the major-version RFC (`assessment-first-rfc1`), four crisp operator
decisions settle every reform above:

| Topic | Recommendation | Alternative |
| --- | --- | --- |
| **D1 · `Policy` split & `LegacyFull`** | Split into `ObservationPolicy` + `EffectPolicy` in core; quarantine or drop `LegacyFull` for the major cut. | Keep monolithic `Policy` and ship a narrower unfiltered neutral walk (leaves JW on the legacy path). |
| **D2 · Streaming execution vs. opaque handoff** | Unify paired + one-sided execution onto streaming `GroupVisit`/`DirFinish` scopes, retiring `opaque/cohort.rs`. | Keep opaque `copy_directory` separate and accept either queued batches or repeat donor listings on mixed A/B cohorts. |
| **D3 · `InspectionEpoch` overhaul** | Separate route-kind from attributes and switch DFS walks to an active-ancestry route stack (fixing both `jw add` user CPU and clean `jw reseed` ancestor rereads). | Keep flat `BTreeMap` and land only the `DirectoryScope` boolean memo (smaller diff, leaves clean reseed and ~1 s deep user CPU untouched). |
| **D4 · Tier-2 `0700` wrapper for `umask 0022`** | Ship Tier 1 + Tier 2 (`0700` wrapper under euid-owned non-group-writable `0755` parent) with `PublishThenRestrictRoot` opt-in for rare `0550` donor roots; support multi-root and parallel private leaves. | Restrict private publication to `0700` immediate parents only (simpler, but inactive for default `umask 0022` users and nested tracked `0755` directories). |
