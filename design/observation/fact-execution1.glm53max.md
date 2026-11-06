---
type: Synthesis
title: Forward build addendum — correspondence, layout hashing, and source-to-N verify+merge as first-class capabilities
description: Forward build addendum making backing correspondence, held layout hashing, and source-to-N verify+merge first-class selectable capabilities in one staged plan; codesigns a shared storage-resolution seam, a pluggable layout-hash contract with honest collision-risk modes, and a group fan-out effect with real structural accounting.
resource: /design/observation/fact-execution1.glm53max.md
status: proposed synthesis
generated: { by: "model:zai-coding-plan/glm-5.3#max", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies deduplication was a misunderstanding and comparison alone is intended
  - resource: "opencode://ses_e60a793bdffe1L227QSXE22JzQ"
    title: Human correction that both recommendations were too narrow; commissions this aggressive forward-build addendum defining the hash interface ahead of the parallel Astra algorithm study
  - resource: /design/observation/fact-execution0-syn0.glm53max.md
    title: My prior conservative synthesis — evidence base preserved; this addendum changes its scope recommendation, not its verified facts
  - resource: /design/observation/fact-execution0.gpt6am.md
    title: Input wave one — typed backing facts, bounded lifetimes, acceptance setup
  - resource: /design/observation/fact-execution0.sol61h.md
    title: Input wave two — parent expectations and lifetime obligations
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Prior integration assessment read as historical context
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Standing conservative predicate, compressed/inline exclusions, kernel findings
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Prior dedupe/FIEMAP synthesis checkpoints
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Prior wave — storage stage, ABI receipt trap, campaign design
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Prior wave — dedupe quarantine and effect boundaries
  - resource: /doc/architecture/README.md
    title: Component ownership, group barrier, cursor restoration contracts
  - resource: /tree/inspect/src/acquire.rs
    title: Demand/fact structs and private acquisition seam verified this session
  - resource: /tree/inspect/src/shared.rs
    title: Staged engine, demand unioning, LegacyFull restriction, NotAssessed rejection verified
  - resource: /tree/inspect/src/declared.rs
    title: Ordered schedule and missing NotAssessed check verified
  - resource: /tree/inspect/src/comparison.rs
    title: Comparator trait, Comparison variants, borrowed forwarding verified
  - resource: /tree/inspect/src/policy.rs
    title: Policy stages, masked facts, ExecutionDemand seam verified
  - resource: /tree/inspect/src/prepared.rs
    title: Runtime-only facts and live binding verified
  - resource: /tree/inspect/src/source.rs
    title: Cross-call successful cache and lease lifetime verified
  - resource: /tree/compare/src/pair.rs
    title: Worker-side clean-plan release verified
  - resource: /tree/compare/src/frontier.rs
    title: No-permit-waiting frontier and published-plan retention verified
  - resource: /transfer/sync/src/apply.rs
    title: PhysicalExecutionDemand and whole-batch input validation verified
  - resource: /transfer/sync/src/opaque.rs
    title: Parent-batch drop before children verified
  - resource: /tree/observe/src/resources.rs
    title: Idle-buffer-only resource bounds verified
  - resource: /measure/phases/src/lib.rs
    title: Reserved storage/dedupe phase classes verified
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md"
    title: Cross-repo dedupe intel — fan-out semantics, cost model, ideation
  - resource: "file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md"
    title: Cross-repo extent-same benchmark scenarios, results, caveats
  - resource: "file:///usr/local/src/linux/fs/remap_range.c"
    title: Local 7.3 tree — memcmp compare, 1 GiB clamp, per-dest continuation, pre-format SAME trap, bytes_deduped receipt
  - resource: "file:///usr/local/src/linux/fs/btrfs/reflink.c"
    title: Local 7.3 tree — NODATASUM precondition, 16 MiB chunking, send refusal
  - resource: "file:///usr/local/src/linux/include/uapi/linux/fs.h"
    title: Local 7.3 tree — 24/32-byte uapi sizing behind the page-size fan-out cap
verification:
  method: Addendum reasoning over sources already read and verified in this session (both waves, code, kernel tree, braindump, bench); no implementation, benchmark, privileged operation or host mutation; concurrent Terra addendum and Astra hash study not read
  scope: Forward-build recommendation only; nothing here is a human-accepted implementation contract; hash algorithm selection deferred to the parallel Astra shortlist via a pluggable profile contract
---

> **Scope correction, 2026-11-06:** There is no intent to perform deduplication;
> `FIDEDUPERANGE` and verify-and-merge were a misunderstanding. Effect proposals
> and their implementation choices below are historical, not current plans. See
> the [comparison-only direction](equality-checks-pitch0.gpt6ax.md).

# What changed and why

The prior [synthesis](/design/observation/fact-execution0-syn0.glm53max.md) answered
"what is the sound minimal extension" and parked hashing and verify+merge as
designed-but-uncommissioned appendices. The human's correction is fair on the
architecture question even where the facts were right: a system whose center of
gravity is *resolving* — deciding, cheaply and in bulk, which of N receivers
still correspond to a source, and enforcing that physically when authorized —
is a different and more useful product than a pairwise predicate with
quarantined cousins. This addendum keeps every verified fact from the prior
synthesis and replaces the **scope recommendation**: backing correspondence,
held layout hashing, and source-to-N verify+merge become first-class selectable
capabilities in one staged forward plan, codesigned around a shared
storage-resolution seam. Defaults stay unchanged; opt-in selection carries the
new capabilities.

The human's two questions anchor the design: *did we get the hash for fiemap
comparison?* — no wave had one; this defines it. *Do we have FIDEDUPERANGE at
all?* — no; this makes it a real effect with real structural accounting, not
the prior "nothing in the scheduler blocks it" hand-wave, which I withdraw and
replace with traced group semantics in
[§4](#4-verifymerge-execution-codesign).

# 1. The forward capability set

Three selectable capabilities over one evidence layer, all inside the existing
owner map (`tree/observe` physical, `tree/inspect` facts/assessment,
`tree/compare` traversal, `transfer/sync` effects):

| Capability | Kind | Selection surface | Default |
| --- | --- | --- | --- |
| **C1 exact backing correspondence** | Pure comparator over expensive typed facts | comparator profile | StatKey unchanged |
| **C2 held layout hash** — acquire, compare, retain digests | Typed fact + prefilter policy or a *probabilistic* comparator profile (see [§3](#3-hash-modes-prefilter-vs-probabilistic-answer)) | demand/profile | not requested |
| **C3 verify+merge (FIDEDUPERANGE)** | Authorized group effect with per-destination receipts | effect intent + per-lane authority | never |

C2 and C1 share one physical traversal and one canonicalization; C3 consumes
the same admitted objects and invalidates C1/C2 evidence for everything it
touches. None of this fractures the consumer model: all three express their
needs through the same unioned-demand mechanism that attributes and links
already use.

# 2. Storage evidence model — one seam, not three lookups

## Request, outcome, and the union rule

The verified pattern in [shared.rs](/tree/inspect/src/shared.rs) is that
comparator demand and policy demand are **unioned before one acquisition
pass**, then masked per consumer. Storage evidence must follow exactly that
rule or it degenerates into repeated ioctls:

```text
StorageRequest { pair-shape, profile, evidence: Map | Digest | MapAndDigest }
StorageOutcome {
  scope:        opened-object identity + observation domain,
  eof:          u64,
  map:          Option<CanonicalLayout>,        // present iff Map requested & supported
  digest:       Option<LayoutDigest>,           // present iff Digest requested & supported
  status:       Supported | Unsupported{reason} | Unresolved{reason},
}
```

One bounded reader traversal per pair per group computes the request actually
asked for: `Digest` streams the canonical runs through the hasher and retains
16–32 bytes, never the map; `MapAndDigest` hashes the same stream it retains.
A comparator that later wants the map when only a digest was requested is a
profile bug caught by the union step, not a second ioctl. Acquisition failures
carry their original cause, distinct from all outcome statuses, exactly as the
waves specified for C1.

## Canonical layout — what the hash is over

The pure evaluator normalizes raw FIEMAP pages into a canonical stream, and
**the digest is defined over that stream, not over raw records**:

- Merge adjacent extents whose physical addresses continue the logical sequence
  (`physical + (x − logical)` constant across the boundary). This makes the
  representation invariant to extent **segmentation** — CoW splits and merge
  boundaries are implementation detail, not identity.
- Holes are explicit runs (`logical, len, HOLE`), clipped to exact EOF; EOF is
  part of the stream. Empty and all-hole files hash their (meaningful) vacuous
  stream.
- **SHARED and other incidental flags are excluded from the canonical stream.**
  A third party cloning or deduping elsewhere flips SHARED on extents whose
  address mapping did not change; a hash that included it would invalidate for
  reasons unrelated to correspondence. A sharing-aware variant is a separate
  profile id if ever wanted.
- Unsupported encodings — compressed, inline, encoded, unwritten, unknown
  flags — have no address interpretation, so they have **no digest**: outcome
  is `Unsupported`, `map`/`digest` absent. Hashing an opaque tuple would be a
  false-equality factory (the compressed-offset trap the standing predicate
  already refuses).
- The stream is prefixed by the profile header (domain/scope identity, sync
  mode, canonicalization version, hash profile id — see below) so digests from
  different profiles never compare equal by accident.

**Layout ≠ content, kept explicit:** the layout digest says "same physical
correspondence function." An independently received byte-identical replica has
a different layout until something merges it. Content digests (csum-tree reads,
receive-time capture) are a genuinely different, optional capability with an
unresolved privilege/capture model; this build names the slot and does not
design it — the reclamation gap it would fill is stated honestly in
[§6](#6-end-to-end-one-source-n-destinations).

## Pluggable hash profile (algorithm deferred)

The parallel Astra study picks candidates; the interface must accept whatever
it lands:

```text
HashProfile { algorithm_id: string, width_bits, seed, version }  // carried in SemanticId parameters
LayoutDigest { profile: HashProfile, bytes }                     // equality only defined within one profile
```

The hasher is a pure fold over canonical runs — no I/O, no map retention
required, incremental for fragmented maps (cost ∝ merged runs, not raw extent
count). No performance claim is made here for any algorithm; the profile makes
any choice swappable and comparable in measurements.

## Facts, compile-out, and enabled-but-unused

`SideFacts` gains `storage: Available<&StorageOutcome>` (borrowed view) and
`LiveFacts` the owned payload, feature-gated so a build without the feature
has no field, backend dependency, or extra stage walk — same discipline the
waves specified for maps, now covering digests too. With the feature compiled
in and no consumer requesting storage, the default-none request produces zero
opens/ioctls/allocations; the masked views add one `Available` check per side.
`Demand::FULL` remains the legacy compatibility demand; storage requests ride
the new post-attribute stage (cheap conclusions first: unequal EOF or
ineligible kinds never open files).

# 3. Hash modes: prefilter vs probabilistic answer

The prior synthesis reflexively said "a hash is never an answer." That is too
coarse. Determinism gives an asymmetry worth building on:

- **Digest inequality proves layout inequality** (a deterministic function of
  equal inputs yields equal digests). Mismatch is a *certain* `Different` for
  the correspondence semantics — as certain as the exact comparator, at
  digest cost.
- **Digest equality proves nothing** — collision risk only, quantified by the
  named profile (width/algorithm/seed) and by the threat model: layouts are
  kernel-chosen, but a writer with tree access can shape layouts, so an
  adversarial domain cannot assume collision resistance.

Two policy modes fall out, both first-class and selectable:

- **Mode P — prefilter + exact verify (reporting paths).** Hash mismatch ⇒
  answer `Different` immediately. Hash match ⇒ request the map and run the
  exact comparator before reporting `Equal`. Cost: maps only for candidates;
  certainty: exact. This is the right default for anything whose result is
  *reported as truth*.
- **Mode Q — probabilistic comparator profile (reclamation paths).** A
  comparator whose `SemanticId` names `layout-digest-eq` plus the hash profile
  and states plainly: `Equal` means "no collision detected at width W." The
  decisive observation is what the terminal consumer does with a false
  positive: **C3's kernel memcmp re-verifies everything** — a hash
  false-positive costs one refused ioctl (~µs), never corruption. When the
  pipeline's end is verify+merge, Mode Q is not a compromise; it is the
  correct cost/risk point, and forcing exact maps before a call that memcmps
  anyway is pure overhead. Where the end is a read-only answer to a human,
  Mode P or exact-only applies.

This is the honest framing the correction asked for: probabilistic equality is
a *named contract with a bounded, self-correcting failure cost* in
reclamation pipelines, and a poor fit for reporting pipelines.

# 4. Verify+merge execution codesign

My prior claim that "nothing in inspection or the scheduler blocks" fan-out was
too fast. Tracing the actual group semantics:

- `inspect_group` returns one `PreparedDirectory` **per lane**; selection,
  validation and execution inputs are per-lane; effects dispatch per lane
  through `LaneCall::apply_ready`. There is no selected entity spanning lanes.
- The coordinated cursor holds a **group control window** while each
  destination's application is accepted or terminated
  ([architecture](/doc/architecture/README.md)); `next_group_with` hands a
  consumer the whole group's validated plans. That barrier is the natural fan-out
  site — but today's application loop treats each lane independently, and
  healthy-lane semantics ("returned failures end their lane; healthy lanes
  retain their heads") is defined per lane.
- So a cross-lane call is a **real structural change**: one syscall spanning
  lanes whose per-destination receipts must decompose back into per-lane
  dispositions inside the group window, preserving each lane's independent
  fate. It is localized in the sync application step — not a scheduler rebuild
  — but it is new code with new invariants, and I will not pretend otherwise.

**Option A — group-barrier collector (full fan-out).** At the group window,
collect every lane's selected verify+merge entries whose source coordinate and
binding agree, validate all lanes' grants **before the first call** (extending
the verified whole-batch `require_execution_inputs` sibling rule to "all N
destinations before any ioctl"), open descriptors under the live epoch, issue
batches of ≤ `floor((PAGE_SIZE−24)/32)` destinations (127 on 4 KiB pages —
computed at runtime, not hardcoded), fold receipts per lane. Costs: the
cross-lane disposition code; interleaving with per-lane staging must be
deliberate; descriptor set bounded per batch. Gains: one syscall (and one
inode-lock acquisition) per ≤127 destinations.

**Option B — per-lane effect, batch-of-1 (same receipts).** Each lane runs
verify+merge against the shared source through ordinary per-lane effect
dispatch; the receipt type is already the per-destination vector, length one.
Expressible with today's dispatch shape; costs N syscalls where A costs N/127;
kernel compare work is per-destination either way — fan-out amortizes
syscall/lock overhead, **not** memcmp work, and the honest gain is the fixed
~18 µs/call merge overhead plus lock traffic, not the data path.

**Option C — standalone owned-range tool** (the old quarantine shape). Not the
recommendation: it rebuilds identity/route/epoch discipline outside the system
that already owns it, which is exactly the fracture the human is pushing back
on.

**Recommendation: B then A, one receipt vocabulary.** Land the effect with
Option B's shape and Option A's types — per-destination receipts, batch
chunking helpers, eligibility gates — so A is an execution-site change, not a
redesign. Sequence: B in stage 4, A in stage 5 ([§8](#8-staged-landings)).

**Kernel receipt discipline (source-verified this session, 7.3 local tree):**
request length clamped to 1 GiB and `bytes_deduped` written as the *clamped
request*, never actual merged bytes — coverage comes from status + request
shape. Per-destination errors continue; only a pending fatal signal breaks the
loop, and the kernel **pre-formats every slot to `status=SAME, bytes=0`** — so
an unreached destination (fatal-signal break) is indistinguishable from a
zero-length success. Contract: `SAME` with zero `bytes_deduped` is ambiguous,
treated as unresolved and re-issued, never counted merged. Eligibility gates
before any ioctl: distinct inodes, receiver `nlink==1`, matching `NODATASUM`
flags, one filesystem; `EAGAIN` (send in progress) and `EPERM` recorded as
per-destination errors. Fallback on `DIFFERS` or error is an **explicitly
authorized branch** (e.g. replace-using-required-clone), validated before the
first effect, never an implicit default. Btrfs chunks internally at 16 MiB —
invisible except in cost; our profile keeps the prior waves' aligned-interior
≤1 GiB requests with an equal-EOF tail. No ioctl ever enters a pure lowering
callback: comparators and policies stay I/O-free; the effect owns every
mutating call.

**Common resolution abstraction?** Yes, and small: C1/C2/C3 all express
"what evidence do I need for this pair" through the same
`StorageRequest`-union seam — comparator `demand()`, policy `request()`, and a
storage-aware `ExecutionDemand` variant all feed one `resolve_storage` helper
whose results live in the existing demand-masked `EntryRuntime` views and the
shared source lease. That is the same unification pattern the attributes/links
facts already implement, extended to expensive evidence; it needs no scheduler
change and is what keeps three capabilities from becoming three pipelines.

# 5. Invalidation and retained-fact updates

A merge changes the destination's layout to point at the source's extents, and
can flip SHARED flags on extents of both files. Rules:

- Every verify+merge effect **invalidates all retained storage evidence — maps
  and digests — for every touched inode** in the live scope: the merged
  destinations (layout changed), and conservatively the source (flags may have
  changed; even a SHARED-excluding digest stays valid in principle, the simple
  contract wins — re-derive, it is one traversal). Cost is O(touched inodes)
  drops against the lease-held cells.
- Evidence never enters the cross-call `SuccessfulCell` cache
  ([source.rs](/tree/inspect/src/source.rs)) — sharing-changing effects can
  occur without any stat-key change, so there is no stable cross-call key.
  Cross-call digest reuse, if ever measured to matter, is a separate proposal
  with its own invalidation fence, not a quiet extension.
- Persisted selections and cursors are untouched: they carry decisions, not
  certificates; restored unstarted work re-derives evidence through the
  existing fresh-preparation path.
- Clean-batch retention stays bounded by the existing worker-side plan drop
  ([pair.rs](/tree/compare/src/pair.rs)): digest-only requests make even
  published batches retain ~32 bytes per entry rather than maps.

# 6. End-to-end: one source, N destinations

Source `S` (regular file, uncompressed, flushed), snapshot-subvolume receiver
with five corresponding destinations; Mode P reporting pass, then an explicitly
authorized C3 reclamation group:

| Dest | Ground truth | L0 stat | Layout digest | Action and result |
| --- | --- | --- | --- | --- |
| d1 | shares all extents with S (snapshot peer) | Equal | **digest equal** → candidate; exact verify: maps correspond | Report `Equal` (backing). C3: `SAME`, merged (idempotent re-walk), receipt recorded |
| d2 | byte-identical, independently written | Equal | **digest differs** (different placement) → *certain* layout `Different` | Reported "not correspondingly backed (bytes may be equal)." C3 still a candidate **only via content**, which this build does not hash — see note |
| d3 | same size+mtime, bytes differ | Equal (heuristic miss) | digest differs → `Different` | Report `Different`. C3: `FILE_DEDUPE_RANGE_DIFFERS`, untouched; authorized fallback (replace) if selected |
| d4 | compressed representation | Equal | `Unsupported` (no address meaning) | Report `Unsupported` honestly. C3 skipped at *our* eligibility gate — no false claim either way |
| d5 | dest hits `EAGAIN` (send in progress) | Equal | digest equal → candidate | C3: per-dest error recorded; lane fails with cause; d1–d4 receipts stand (no rollback, no batch-atomic claim) |

Note d2: layout hashing cannot find content-equal-but-unshared reclamation
candidates — that is the content-digest slot ([§2](#2-storage-evidence-model--one-seam-not-three-lookups)),
deliberately out of this build. The walk, not the primitive, dominates cost
here; the strategies decide *which* opens/ioctls happen at all.

# 7. Performance lens across the model

| Level | Expectation / control |
| --- | --- |
| Feature absent | No field, dependency, or stage walk (compile-out); verify layouts, not syscalls |
| Enabled, unused | Default-none request ⇒ zero opens/ioctls/allocs; one `Available` check per masked view |
| Per pair | Cheap conclusions before opens; digest-only = fixed ~digest-size retention, cost ∝ merged canonical runs (fragmented maps fold linearly) |
| Wide directory | Batch budget declines with `Unresolved(Budget)` — never block a pool worker (frontier's no-permit-waiting discipline); digest-only makes whole-directory audits retention-cheap |
| Source-to-many | Source map/digest acquired once per joined group via the lease; per-lane receivers independent |
| Fan-out vs per-dest | Option A amortizes syscall+lock overhead across ≤127 dests/call; kernel memcmp stays per-dest — don't credit fan-out with data-path wins |
| Peak lifetime | Clean plans already drop in the worker; published batches retain only requested evidence; post-merge invalidation frees touched entries |
| Determinism | Budget exhaustion is schedule-dependent by construction — promise it explicitly or assign deterministic per-job reservations; either is honest, silence isn't |
| Attribution | Phase recorder separates acquisition (`observe.fiemap`) from evaluation (`compare.extent_map`, digest mode included) from effects (`effect.dedupe`) — classes already reserved |

# 8. Staged landings

Gates that include the new capabilities rather than postponing them;
defaults unchanged throughout:

1. **Skeleton + canonicalizer + hash interface.** Storage request/outcome
   types, pure canonicalization (segmentation/holes/EOF/flag exclusions —
   property-tested), pluggable `HashProfile` fold, feature gate with
   compile-out and enabled-unused tests, shared comparison-dispatch helper
   (closes the declared-path `NotAssessed` gap). No ioctl.
2. **Reader + C1 exact comparator + reporting policy.** One bounded FIEMAP
   traversal serving map/digest/both; direct-use function in `tree/observe`;
   read-only policy with truthful Unsupported/Unresolved; direct-subvolume
   fixtures with explicit sudo setup, real compressed representations verified
   from actual extents (no compression claims from incompressible fixtures —
   carry the correction); cross-subvolume identity research lands here or the
   scope says same-subvolume out loud.
3. **C2 modes.** Mode P prefilter policy; Mode Q probabilistic comparator
   profile with the named collision contract; digest facts retained per §5;
   measurements of digest-only vs map retention on a wide directory.
4. **C3 effect, batch-of-1 (Option B).** Per-destination receipts, gates,
   ambiguity rule (`SAME`+0 bytes ⇒ unresolved), authorized-fallback
   validation before first effect, invalidation of touched evidence; fixtures
   for DIFFERS/EPERM/EAGAIN/partial-batch shapes with injected fd providers.
5. **Group fan-out (Option A).** Barrier collector, cross-lane grant
   validation, ≤127 batching at runtime page size, per-lane disposition
   folding preserving healthy-lane semantics; paired measurement B vs A on
   source-to-many; then the strategy comparison the human actually wants
   (stat-only vs Mode P vs Mode Q vs verify+merge) at whole-operation level.

# 9. Consequential human choices and remaining evidence

Choices that shape the build, not library details: hash algorithm/width/seed
(parallel Astra shortlist → pick through the profile contract); whether Mode Q
is admitted for reporting or reclamation-only (my recommendation:
reclamation-only); SYNC in digest acquisition (observational writeback vs
unresolved-dirty); budget determinism contract; cross-subvolume identity
mechanism (still the one genuine research item); C3's intent spelling and its
fallback authorization; whether the content-digest slot is ever commissioned.
Remaining evidence: no compressed-dedupe coverage data anywhere (PRNG
fixtures said nothing — settled this session); no fan-out timing (arithmetic
only); the running kernel is 7.1-debplus while the verified tree is 7.3 — the
memcmp finding holds for both primary sources, the debplus delta unverified.

# Delta from the prior recommendation

- Was: C1 now; hashing and verify+merge "designed, not commissioned."
  **Now:** all three first-class in one staged plan; stages 3–5 *include*
  hashing and verify+merge with concrete gates.
- Was: "hash is never an answer." **Now:** mismatch is certain `Different`;
  Mode Q is a named probabilistic contract that is the correct cost point when
  the terminal consumer is a memcmp-verifying effect.
- Was: "nothing in the scheduler blocks fan-out." **Now:** withdrawn; traced
  group semantics, real per-lane disposition work at the group barrier, B-then-A
  landing with one receipt vocabulary.
- Unchanged: every verified fact in the prior synthesis; owner map; defaults;
  the no-lifecycle-refactoring decision (the `resolve_storage` seam is an
  evaluation helper in the existing demand-union pattern, not a scheduler);
  SuccessfulCell quarantine for evidence; fixture honesty.

Connections: [fact-execution0-syn0.glm53max.md](/design/observation/fact-execution0-syn0.glm53max.md)
(evidence base), [fact-execution0.gpt6am.md](/design/observation/fact-execution0.gpt6am.md)
and [fact-execution0.sol61h.md](/design/observation/fact-execution0.sol61h.md)
(inputs), [reflink0.gpt6a.md](/design/comparison/reflink0.gpt6a.md)
(predicate and exclusions), [dedupe-fiemap0.gpt6a.md](/design/comparison/dedupe-fiemap0.gpt6a.md)
(receipt trap), [dedupe-fiemap0-syn0.glm53max.md](/design/comparison/dedupe-fiemap0-syn0.glm53max.md)
(checkpoints this plan subsumes), [doc/architecture/README.md](/doc/architecture/README.md)
(owner map), [dedupe-braindump0.glm53m.md](file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md)
and [extent-same bench](file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md)
(cost model, corrected attribution), kernel sources
[remap_range.c](file:///usr/local/src/linux/fs/remap_range.c) and
[reflink.c](file:///usr/local/src/linux/fs/btrfs/reflink.c) (receipt semantics).
