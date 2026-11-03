---
type: Synthesis
title: Independent fact-execution synthesis with a resolving/check answer ladder
description: Compares the two fact-execution waves, corrects them against current source, adds the under-designed resolving strategies (layout fingerprints, staged candidate filtering, fan-out dedupe verify+merge), and resolves the checksum-versus-memcmp dedupe evidence tension against the local kernel tree.
resource: /design/observation/fact-execution0-syn0.glm53max.md
status: proposed synthesis
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e60a793bdffe1L227QSXE22JzQ"
    title: Independent G synthesis of both fact-execution waves, code verification, kernel-source resolution of the dedupe compare mechanism, and the added resolving-strategy ladder
  - resource: /design/observation/fact-execution0.gpt6am.md
    title: Input wave one — typed backing facts, bounded evidence lifetimes, acceptance setup
  - resource: /design/observation/fact-execution0.sol61h.md
    title: Input wave two — parent expectations, lifetime obligations, multi-level performance
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Prior integration assessment, read as historical context
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Standing conservative sharing predicate and kernel findings
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Prior dedupe/FIEMAP synthesis — landing checkpoints and decision menu
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Prior Astra wave — bounded storage stage, ABI receipt trap, campaign design
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Prior Terra wave — boundaries, dedupe quarantine, two campaign matrices
  - resource: /doc/architecture/README.md
    title: Maintained component ownership and immediate-batch contract
  - resource: /tree/inspect/src/acquire.rs
    title: Verified Demand, SideFacts, LiveFacts, private Acquire, SuccessfulCell charges
  - resource: /tree/inspect/src/comparison.rs
    title: Verified Comparator trait, Comparison variants, stat family and borrowed forwarding
  - resource: /tree/inspect/src/shared.rs
    title: Verified staged engine, LegacyFull StatKey restriction, NotAssessed rejection, execution enrichment
  - resource: /tree/inspect/src/declared.rs
    title: Verified ordered check/compare/select loop and missing NotAssessed rejection
  - resource: /tree/inspect/src/policy.rs
    title: Verified Policy stages, demand masking in Choices, Mirror refusal semantics
  - resource: /tree/inspect/src/prepared.rs
    title: Verified runtime-only facts, live binding, immutable selection separation
  - resource: /tree/inspect/src/source.rs
    title: Verified successful-only cross-call cache, lease lifetime, capacity accounting
  - resource: /tree/compare/src/pair.rs
    title: Verified worker-side clean-plan release after child lowering
  - resource: /tree/compare/src/frontier.rs
    title: Verified completion-driven frontier, no-permit-waiting discipline, retained published plans
  - resource: /transfer/sync/src/apply.rs
    title: Verified PhysicalExecutionDemand and require_execution_inputs sibling rule
  - resource: /transfer/sync/src/opaque.rs
    title: Verified parent-batch drop before child execution and finish frames
  - resource: /tree/observe/src/facts.rs
    title: Verified EarlyFacts hint provenance discipline
  - resource: /tree/observe/src/resources.rs
    title: Verified idle enumeration buffer limits, absence of live map budget
  - resource: /measure/phases/src/lib.rs
    title: Verified reserved observe.fiemap, compare.extent_map, compare.inode_privacy, effect.dedupe classes
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md"
    title: Cross-repo dedupe intel hub — fan-out semantics, cost model, ideation read for this synthesis
  - resource: "file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md"
    title: Cross-repo extent-same benchmark — scenarios, results and caveats read for this synthesis
  - resource: "file:///usr/local/src/linux/fs/remap_range.c"
    title: Local 7.3-debplus tree — vfs_dedupe_file_range_compare folio memcmp, 1 GiB clamp, per-dest continuation, bytes_deduped receipt
  - resource: "file:///usr/local/src/linux/fs/btrfs/reflink.c"
    title: Local 7.3-debplus tree — btrfs dedupe prep, NODATASUM precondition, 16 MiB chunking, send-in-progress refusal
  - resource: "file:///usr/local/src/linux/include/uapi/linux/fs.h"
    title: Local 7.3-debplus tree — file_dedupe_range 24-byte header and 32-byte info entries
verification:
  method: Both input waves read in full; consequential claims checked against the named diff-dirs sources; dedupe compare mechanism, fan-out continuation, clamp/receipt behavior and uapi sizing read directly in the local 7.3-debplus kernel tree; explicit Markdown and OKF provenance check
  scope: Independent synthesis only; no implementation, host mutation, privileged operation, snapshot, mount or benchmark; Terra's concurrent synthesis not read
---

# Verdict and the question this synthesis answers

The two completed inputs converge on a sound **extension** of the existing
fact/consumer system — typed extent facts, one finite post-attribute stage, a
bounded reader, a read-only policy — and I verified their load-bearing claims
against current source. Where they differ, it is emphasis and completeness, not
conflicting architecture; this synthesis records the common ground, the
corrections, and then supplies what both left thin: the question the steering
asked is *whether the outputs address actual resolving/check strategies or
mostly fact size*. Honest answer: **mostly fact plumbing plus one well-designed
read-only predicate.** Neither wave designed held fingerprints, staged candidate
filtering, or multi-destination dedupe verify+merge; Astra deferred dedupe as a
contingent follow-up and Sol quarantined it on authority grounds without
designing it. That quarantine was right — dedupe is an authorized mutating
effect, not a `Comparator` — but "not now" is not a design, and the check ladder
was missing its upper rungs.

So the larger model I recommend is an **answer ladder** for "are these files the
same data, and what am I willing to pay or do to establish it":

| Level | Strategy | Kind | Exists? |
| --- | --- | --- | --- |
| L0 | Metadata heuristic (StatKey family) | Pure comparator over cheap facts | Delivered |
| L1 | Read-only pairwise backing proof (FIEMAP) | Pure comparator over typed expensive facts | Designed by both inputs |
| L1.5 | Held fingerprint candidate filtering | Caller-owned index, filter only, never proof | Not designed before; sketched here |
| L2 | Fan-out verify+merge (FIDEDUPERANGE) | Authorized mutating effect with per-destination receipts | Not designed before; sketched here |

Each rung is separately selectable, honestly reported, and invalidates the
rung(s) below it for the objects it touches. The build shape in
[Build shape and my recommendations](#build-shape)
commissions L1 now and leaves L1.5/L2 designed-but-uncommissioned.

# 1. Common ground of the two inputs (source-verified)

Both waves independently reached the same extension shape, and I verified each
claim against the tree:

- **Typed extent facts in existing structs.** `Demand { attributes, literal_link }`,
  `SideFacts` with `Available<&Metadata>`/`Available<&Path>`, `LiveFacts` owning
  `Arc`s ([acquire.rs](/tree/inspect/src/acquire.rs)). An `extents` field of the
  same shape — borrowed view over an owned payload — is the natural continuation.
  `Demand::FULL` stays the legacy compatibility demand; a new typed request
  (range/profile/sync) rides a default-none method, so no existing consumer's
  demand silently grows. Verified: `FULL` is literally
  `{attributes: true, literal_link: true}` and legacy projection depends on it.
- **Acquisition is a private seam, not a registry.** `Acquire` is `pub(crate)`;
  `Physical` decorates actual backend calls after cache decisions and records
  them under `phase-diagnostics`. Extent acquisition extends this trait and
  `tree/observe`; no public provider protocol exists or is needed. Verified.
- **One finite post-attribute stage.** The staged engine runs
  shapes → shape policy → unioned acquisition → comparison → selection →
  validation → selected-execution enrichment ([shared.rs](/tree/inspect/src/shared.rs)),
  with per-file parallelism via `indexed_map` (threshold 64 under `parallel`).
  A default-none expensive-fact request slots between cheap conclusions and
  selection without a request-more-facts loop. Verified the stage order and the
  `Assessment::Omit` short-circuit that suppresses comparison work.
- **Both schedules share mechanics, not contracts.** Declared inspection
  ([declared.rs](/tree/inspect/src/declared.rs)) parallelizes acquisition the
  same way but runs its guard/check/compare/select loop in order, and refuses
  source demand for `NotRequested` declared inputs. Verified. A shared
  request/acquire/evaluate leaf helper preserves distinct admission, guard and
  error authority.
- **Maps stay out of `SuccessfulCell`.** The cross-call cache retains successful
  metadata/link observations with a capacity charge and LRU trim
  ([source.rs](/tree/inspect/src/source.rs)). Sharing topology can change under
  clone/dedupe/defrag without a stat-key change, so map evidence has no stable
  cross-call key. Verified the cache shape; both inputs' refusal is correct.
- **Read-only policy for the first consumer.** `Mirror` refuses
  unassessed/unresolved inputs rather than inventing Keep
  ([policy.rs](/tree/inspect/src/policy.rs)); a backing-check policy must supply
  legal nonmutating actions and tolerate Unsupported/Unresolved leaves. Verified
  the masking discipline (`SelectionChoice::facts()` hides unsolicited facts).
- **Budget refusal over blocking.** The frontier's discipline is that *no worker
  ever waits for a permit* ([frontier.rs](/tree/compare/src/frontier.rs) header
  comment; dispatch publishes, reserves, unlocks, spawns). A map budget that
  blocks a pool worker while it holds prepared facts others need can deadlock;
  `Unresolved(Budget)` is an answer, and both inputs say so — the frontier code
  confirms why.
- **Acceptance rig.** Both accept the human's direction: small explicitly owned
  Btrfs subvolumes/snapshots with sudo for setup, ordinary access for the probe;
  the loop rig stays for mount-policy isolation. No privileged helper install.

# 2. Corrections and sharpened facts against the inputs

1. **LegacyFull cannot meet a new comparator today.** Astra's flow step asks
   LegacyFull to "reach this stage when used with a new comparator," but
   `validate_request` hard-rejects any lane whose policy profile is `LegacyFull`
   with a non-StatKey comparator (`SharedInputError::InvalidProfile`,
   [shared.rs](/tree/inspect/src/shared.rs) `validate_request`). The real choice
   is: keep the restriction (recommended — new comparators require `Staged`
   policies, and the legacy full schedule has no extent seam) or lift it
   deliberately with its own full-schedule semantics. The input treated as
   settled something that is currently impossible.
2. **The `NotAssessed` asymmetry is real.** Ordinary dispatch turns a
   comparator's `NotAssessed` into a refusal; declared dispatch assigns
   `candidate.comparison = compared` with no such check
   ([declared.rs](/tree/inspect/src/declared.rs)). Verified. A shared dispatch
   helper closing this is the one genuinely justified refactor (see
   [lifecycle decision](#lifecycle-decision)).
3. **Clean-batch map retention is already mostly bounded.** `ComparedPair` drops
   the whole plan for clean batches in the worker — "publish only when changed
   or application need ≠ None" ([pair.rs](/tree/compare/src/pair.rs)); the
   coordinated frontier's `ReadyPair` retains plans only for published
   ([frontier.rs](/tree/compare/src/frontier.rs)). Astra's worry about "keeping
   every returned prepared lane" is true of the joined-group API (all lanes
   return `PreparedDirectory` to the caller simultaneously) but not of the
   coordinated walk: there, publication is the retention boundary. This sharpens
   the retirement question to: *published batches and returned lane groups*, not
   "everything assessed."
4. **Selected-execution enrichment is post-selection and already whole-batch.**
   `require_execution_inputs` checks every sibling's selected demands —
   including fallible mtime extraction — before any immediate effect
   ([apply.rs](/transfer/sync/src/apply.rs)); opaque execution drops the parent
   batch before children run, and finish frames borrow no fact slab
   ([opaque.rs](/transfer/sync/src/opaque.rs)). Verified. This is the seam a
   fan-out effect composes with (see [L2](#l2-fanout)).
5. **Reserved diagnostics already name the classes.** `observe.fiemap`,
   `compare.extent_map`, `compare.inode_privacy`, `effect.dedupe` exist as
   `Reserved` phase classes ([measure/phases](/measure/phases/src/lib.rs)) —
   activation accompanies implementation, not a new recorder. Verified.
6. **`ObservationResources` bounds idle buffers only.** 16 idle buffers / 1 MiB
   idle capacity / 64 KiB read size, lazy non-waiting leases
   ([resources.rs](/tree/observe/src/resources.rs)). No live-map, descriptor or
   extent budget exists; the inputs' "extend, don't redefine" stance is correct
   and necessary. Verified.

Neither input made a claim I found false; the corrections above are precision,
not refutation. Sol's expectations doc is thinner on the identity domain and the
receipt vocabulary; Astra's proposal is the more decision-grade artifact but
occasionally asserts integration details that are actually open choices
(LegacyFull above). Sol's sharpest contribution is the three-event lifetime
distinction (last semantic use / last owner release / allocator reuse) and the
insistence that extra tracking justify itself; Astra's is the two honest
retention modes (retained typed facts vs assessment-only evidence) and
budget-as-answer-behavior. I adopt both and add the frontier/publication
precision from correction 3, which neither had.

# 3. The resolving/check ladder (the steering ask)

The human's question — pairwise backing check against a counterpart in another
snapshot — is L1. But a *useful* system needs to know which pairs to ask (cost
control) and what to do when the answer must be enforced physically (L2). The
levels below are stated in the full contract vocabulary the steering requested;
L1.5 and L2 are my additions, not commissions.

## L1 — read-only pairwise backing proof (designed by both inputs; commission)

- **Input fact:** typed `ExtentObservation` per side, bound to the admitted
  opened object (not `ComparisonInput`'s logical display paths — both inputs say
  this and `compare`'s signature makes it necessary).
- **Acquisition:** one bounded FIEMAP stage through the private `Acquire` seam
  and `tree/observe`, after cheap conclusions (equal EOF, eligible kinds); a
  directly usable public reader function in observe shares the implementation.
- **Predicate/receipt:** normalized corresponding-interval backing equality
  under a versioned `SemanticId` (e.g. `btrfs-corresponding-backing-v1`); result
  is `Comparison::Equal` / `Different` (known backing mismatch — *not* asserted
  byte mismatch) / `Unsupported{reason}` (compressed, inline, encoded, cross-
  domain) / `Unresolved{reason}` (budget, dirty, unknown flags, race detected).
  Reason counters ride diagnostics, distinct from the enum.
- **Domain:** one verified live mounted Btrfs filesystem; object identity is
  (subvolume, inode), never inode alone; `st_dev`/copied-UUID equality is not
  domain proof. The exact descriptor-associated identification procedure is the
  one genuinely open implementation-research item both inputs flag correctly.
- **Reuse/invalidation/lifetime:** source map shared across the immediate joined
  group's lanes via lease-held cells; receiver maps lane-local; retained through
  publication under the typed-facts contract (see
  [lifetime decision](#lifecycle-decision)); never in
  `SuccessfulCell`; invalid discussion of persistence — saved selections carry
  decisions, not certificates.
- **Group shape:** source→N lanes acquire the donor map once (both inputs'
  claim, and the lease structure supports it directly).
- **Action on unsupported/difference/error:** report and descend; the read-only
  policy never converts a non-answer into an action; I/O error fails the lane
  with its cause (an error is not permission to replace a possibly-changed
  object).

## L1.5 — held fingerprint candidate filtering (sketched; not commissioned)

Distinguish the two fingerprints the steering named, because conflating them is
the classic error here:

- **Layout fingerprint (hash of normalized extent map):** derived from L1 maps
  or from a FIEMAP-only pass. Domain is *one filesystem instance* — physical
  addresses are fs-local, so layout hashes never compare across mounts or
  images. Two independently-received identical replicas have *different*
  layouts until deduped; a layout-hash join finds "possibly the same physical
  placement," which is a reclaim-targeting tool, not content identity.
- **Content digest:** either read the bytes (expensive, defeats the purpose) or
  capture at a verified point (receive/send time — the jj-waltz braindump's
  parent assessment reaches the same "capture at receive, not post-hoc scan"
  conclusion for bolderfs) or read the Btrfs csum tree via `TREE_SEARCH`
  (privilege model unverified here — an open item, not a design).

Contract for whichever is held: **input fact** — fingerprint bytes keyed to an
observation scope (filesystem domain + generation/invalidation epoch), held in a
caller-owned index, *outside* the inspection source cache; **mechanism** — none
at comparison time: it is consulted before requesting L1 for a pair, a pure
pre-screen; **predicate** — none: a collision promotes a candidate, a miss
demotes it, and neither is an answer (collision-averse hashing makes collisions
rare, not impossible); **reuse/invalidation** — a stale fingerprint is worse
than no fingerprint if it *suppresses* a needed check: any effect that can
change sharing (clone, dedupe, defrag, rewrite) must invalidate affected
entries, which is the same fence problem that keeps maps out of
`SuccessfulCell`; **group shape** — arbitrary N×M hash join, no live
descriptors; **action** — none; it only steers which L1/L2 questions get asked.

I do **not** recommend building this now: at diff-dirs' and JW's scale the
candidate set is already chosen by path correspondence, so the filter has no
measured cost to remove. It becomes interesting when whole-tree backing audits
exist. Recording the contract prevents it from being reinvented as proof later.

<a id="l2-fanout"></a>

## L2 — fan-out verify+merge as an authorized effect (designed here; not commissioned)

The steering is explicit that dedupe's relevance survives its quarantine. It is
an **authorized mutating check**: the kernel compares and, on equality, re-points
the destination's extents at the source's. Verified against the local
7.3-debplus tree (`/usr/local/src/linux`):

- **Input fact:** one source fd + up to `floor((PAGE_SIZE − 24)/32)` = **127
  destinations per call on 4 KiB pages** (24-byte `file_dedupe_range` header,
  32-byte `file_dedupe_range_info`; verified in uapi). The cap is page-size
  arithmetic, not a universal constant — compute it at runtime; larger pages
  admit more. Over-set `dest_count` fails loudly (`-ENOMEM` from the one-page
  copy), never truncates.
- **Acquisition/mechanism:** `FIDEDUPERANGE` ioctl; same-filesystem only
  (`i_sb` equality — cross-pool fan-out is structurally impossible); both files
  must agree on `NODATASUM`; refused with `-EAGAIN` while a send is using the
  destination root; destination needs write permission/authority
  (`may_dedupe_file`).
- **Predicate/receipt:** per-destination `{status, bytes_deduped}`. Critical
  receipt discipline, now source-verified: the request length is clamped to
  1 GiB (`len = min(len, 1 << 30)`), and on success the kernel writes
  `bytes_deduped = len` — the *clamped request*, not the filesystem's actual
  merged bytes, and `REMAP_FILE_CAN_SHORTEN` can shorten the real range further.
  **Coverage comes from status + request shape, never `bytes_deduped` alone.**
  Btrfs internally chunks at `BTRFS_MAX_DEDUPE_LEN` = 16 MiB.
- **Concurrency:** the destination loop continues after per-destination errors,
  recording each status; it breaks only on `fatal_signal_pending` — a partial
  batch is a real result shape (earlier SAME destinations stay merged; no
  rollback, no atomic whole-batch claim).
- **Compare mechanism (tension resolved below):** generic folio-by-folio
  `memcmp` with early exit on first difference; folios come from the page cache
  (`read_mapping_folio`), so "no data read" is true only when warm.
- **Domain:** one filesystem; subvolume-crossing is fine (that is the point).
- **Reuse/invalidation/lifetime:** any L1/L1.5 evidence for touched inodes is
  invalidated by the merge itself (sharing topology changed); the effect is
  call-local, like all effects here — resumable serialization carries requested
  work and reacquires bindings, never a proof.
- **Group shape:** source→≤127 per call; multiple calls for more.
- **Action on DIFFERS:** recorded per destination, that destination untouched,
  others proceed. **On error:** lane failure with cause; earlier merged
  destinations remain effects with truthful partial-progress accounting.

**How current source-to-many execution expresses fanout safely:** the joined
group (`inspect_group` lanes) is the natural fanout unit, and the existing
whole-batch validation-before-publication rule (`require_execution_inputs` over
*all* siblings before any immediate effect) extends verbatim to "validate every
destination's authority, nlink and identity before the first ioctl." What is
genuinely new if L2 is ever commissioned: a multi-destination effect type with
per-destination receipts in `transfer/sync`, an execution-demand variant that
requests opened destination objects for a selected group, and receipt parsing
that applies the clamp/continuation rules above. What is **not** needed: any
`Comparator` change, any scheduler/frontier change, any new permit system — the
frontier already runs effects through published batches and drops parent facts
before children. That is the whole delta; it is an effect-authority question,
not an architecture question, which is exactly why it was right to quarantine it
from the L1 design.

# 4. The evidence tension, resolved against source

The [jj-waltz braindump](file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md)
and the [bench README](file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md)
assert the ~1.6 µs/call refusal floor is "detected from extent checksums, no
data read." The prior diff-dirs kernel account
([dedupe-fiemap0.gpt6a.md](/design/comparison/dedupe-fiemap0.gpt6a.md)) says
folio/memcmp with early exit and no already-shared shortcut. **Primary source
says the prior account is right and the checksum attribution is wrong in this
tree.** In `/usr/local/src/linux` (7.3-debplus):

- `vfs_dedupe_file_range_compare` walks folio pairs and `memcmp`s them,
  breaking on the first difference (`fs/remap_range.c`).
- `btrfs_remap_file_range_prep` does writeback/ordered waits, requires equal
  `NODATASUM` *flags* (a precondition, never a comparison mechanism), then calls
  the generic prep — there is no csum-tree shortcut anywhere in the dedupe path
  (`fs/btrfs/reflink.c`).

The measurements do not distinguish the two stories — the `differ` fixtures
differ in the first block, so early-exit memcmp on a warm page cache costs
exactly the observed ~1.6 µs/call (4 KiB) and ~36 µs (4 MiB, one folio compared).
Caveats kept honest: the *running* kernel is 7.1.0-debplus.1 while the local
tree is 7.3; the prior Astra wave independently rechecked upstream v7.1 with the
same memcmp description, so both primary sources agree, and the debplus delta
is unverified — but the burden now sits on the checksum claim, which no read
source supports. If a future kernel adds a csum shortcut, refusals only get
cheaper; nothing in this ladder depends on either mechanism. Three more
evidence-rank rulings from the same steering: single-destination timing
establishes nothing about fan-out speedup (the 127-way claim is arithmetic, not
measurement); the bench's PRNG payloads are incompressible on a `compress=zstd:3`
mount, so its results say **nothing about compressed dedupe coverage** — do not
promote that; and the "fixed ~18 µs/call merge cost, repeat-dedupe not free"
findings stand as host-specific facts, useful only as orders of magnitude.

<a id="lifecycle-decision"></a>

# 5. Lifecycle and schedule refactoring decision (explicit)

**No lifecycle or schedule refactoring is justified. Minimal targeted changes
only.** Reasoning from verified ground:

- Check-only retention is already bounded by the clean-plan drop
  (correction 3). The marginal cost of retained typed facts is confined to
  published batches and returned lane groups — the places where the promised
  facts contract *requires* the data. Per-map done/gone tracking would add
  bookkeeping to learn what the publication boundary already enforces.
- The three lifetime events (last semantic use / last owner release / allocator
  reuse — Sol's framing, Astra's modes) are served by: RAII ownership for (2),
  a budget lease released on final drop for accounting, and *nothing* for (1)
  beyond existing coarse boundaries. "Assessment-only evidence" remains a
  measured-path-later option, not a first implementation
  ([both inputs agree; I concur](#1-common-ground-of-the-two-inputs-source-verified)).
- The one change I do recommend inside existing modules: a **shared
  comparison-dispatch helper** used by `shared.rs` and `declared.rs` — same
  `ComparisonInput` assembly, masking, phase-aware dispatch, error translation,
  and the `NotAssessed` refusal that declared currently lacks. It is an
  assessment-recipe helper inside inspection; sync remains the effect owner.
  Estimated as a leaf-sized extraction, not a scheduler merge.
- Explicitly rejected: a parallel map-lifecycle scheduler, a public provider
  registry, per-map retirement registries, budget permits that block pool
  workers, any `SuccessfulCell` extension, and any change to JW defaults or
  dedupe effects in this slice.

<a id="build-shape"></a>

# 6. Build shape and my recommendations

**Commission now (Phase A+B, L1 only):**

1. Typed extent fact family + `ExtentRequest`/`ExtentObservation`/
   `MappingOutcome` vocabulary (Astra's contract, which I adopt), feature-gated
   with compile-out guarantees (no field, no ioctl dependency, no stage walk
   when absent) and enabled-but-unused guarantees (stat comparator ⇒ zero
   opens/ioctls/allocations). Keep `Demand::FULL` as legacy compatibility.
   Decide LegacyFull by *keeping* the StatKey-only restriction and documenting
   that new comparators require Staged policies.
2. The shared comparison-dispatch helper (closes the `NotAssessed` gap).
3. Bounded FIEMAP reader in `tree/observe` (private `Acquire` extension +
   public direct-use function; injected page source for deterministic tests),
   pure interval evaluator, read-only backing-check policy with truthful
   Unsupported/Unresolved handling, phase classes activated at implementation.
4. Direct-subvolume acceptance fixtures with explicit small sudo setup; loop
   rig retained for mount-policy cases; relation matrix per the inputs
   (cross-subvolume snapshot positive, independent copy negative,
   both-shared-with-thirds, segmentation/holes/EOF, compressed/inline as
   *unsupported* positives-of-honesty, budget/failure/race injections). No
   privileged helper.

**Designed, not commissioned (recorded above so they stop being blanks):**
L1.5 fingerprint index (only if candidate-set cost is ever measured as a
problem; capture-at-receive beats post-hoc scanning for content digests);
L2 fan-out effect with the receipt rules of §3 (needs an owner for the mutating
intent and the multi-destination receipt type; nothing in inspection or the
scheduler blocks it).

**Gated acceptance:** synthetic reader tests (pagination, overflow, flags,
budget) → injected integration (demand suppression, source reuse, callback
order, NotAssessed both schedules) → real subvolume relation fixtures →
measurements at the seven levels (absent / enabled-unused / pair / wide
directory / source-to-many / parallel jobs / whole operation) using the phase
recorder's `Physical` channel, separating acquisition spans from evaluation.

**Human decisions that remain decisions:** SYNC profile (observational writeback
vs unresolved-dirty); whether the first comparator keeps the extra SHARED-bit
requirement; deterministic vs schedule-dependent budget coverage; published-maps
vs assessment-only lifetime (recommend published first); the cross-subvolume
identity mechanism (implementation research); and whether L1.5/L2 are wanted at
all. My recommendation is L1 now, both others parked with contracts recorded.

# 7. Connections

- [fact-execution0.gpt6am.md](/design/observation/fact-execution0.gpt6am.md) and
  [fact-execution0.sol61h.md](/design/observation/fact-execution0.sol61h.md):
  the compared inputs; their agreement is §1, my corrections are §2.
- [backing-integration0.sol61h.md](/design/observation/backing-integration0.sol61h.md):
  prior assessment whose "extension over framework" lean both inputs validate;
  its cross-subvolume acceptance-first ruling stands.
- [reflink0.gpt6a.md](/design/comparison/reflink0.gpt6a.md): owns the
  conservative predicate and the compressed/inline exclusions L1 inherits
  unchanged; its same-subvolume scope is what the cross-subvolume identity
  research must *extend*, not relabel.
- [dedupe-fiemap0.gpt6a.md](/design/comparison/dedupe-fiemap0.gpt6a.md): the
  v7.1 kernel account this synthesis confirms against the 7.3 local tree,
  settling the tension in its favor; its ABI receipt trap is here re-verified
  line-by-line.
- [dedupe-fiemap0-syn0.glm53max.md](/design/comparison/dedupe-fiemap0-syn0.glm53max.md):
  the earlier checkpoints 1–5; Phase A+B here is its checkpoint 2 plus the
  policy, with checkpoint 4 (dedupe) given a designed shape in §3 instead of
  deferral.
- [doc/architecture/README.md](/doc/architecture/README.md): the ownership map
  every level above fits inside unchanged.
- [dedupe-braindump0.glm53m.md](file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md)
  and [extent-same-bench README](file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md)
  (cross-repo): the intel this synthesis corrects and builds on; the checksum
  attribution and fan-out-speedup overreach in §4 belong to their authors to
  fix, not to this wave.
