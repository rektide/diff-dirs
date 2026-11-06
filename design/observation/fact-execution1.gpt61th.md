---
type: ArchitectureProposal
title: Build forward with backing resolution, layout fingerprints and fan-out dedupe
description: Human-directed expansion of the independent synthesis into a cohesive selectable observation, comparison and authorized source-to-many effect capability.
resource: /design/observation/fact-execution1.gpt61th.md
status: proposed
generated: { by: "model:openai/gpt-6.1-terra#high", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human clarifies deduplication was a misunderstanding and comparison alone is intended
  - resource: "opencode://ses_e60a79350ffezqPiG8ixrplNin"
    title: Human corrects conservative synthesis and commissions an independent broader capability addendum
  - resource: /design/observation/fact-execution0-syn0.gpt61th.md
    title: Earlier independent synthesis, code checks, kernel evidence and conservative first-slice recommendation revised here
  - resource: /design/observation/fact-execution0.gpt6am.md
    title: Independent typed-fact and finite-acquisition account
  - resource: /design/observation/fact-execution0.sol61h.md
    title: Independent fact-consumer model and resource expectations
  - resource: /tree/inspect/src/acquire.rs
    title: Private acquisition seam, typed fact masks and source-cell ownership
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary staged and LegacyFull acquisition and comparison schedules
  - resource: /tree/inspect/src/declared.rs
    title: Declared route guards, comparisons and selected execution inputs
  - resource: /tree/inspect/src/prepared.rs
    title: Prepared union facts and immutable selection separation
  - resource: /tree/compare/src/coordinated/mod.rs
    title: Joined group inspection, lane acceptance, pure lowering and control window
  - resource: /transfer/sync/src/coordinated/mod.rs
    title: Per-lane application barrier and prepared-plan lifecycle
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Conditional FIEMAP backing semantics and compressed representation limitations
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Earlier relation-fixture, result accounting and experiment synthesis
  - resource: file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md
    title: Human-directed fan-out dedupe and held layout-hash motivating research
  - resource: file:///home/rektide/src/bolderfs/experiments/extent-same-bench/README.md
    title: Existing bounded single-destination benchmark and limitations
  - resource: file:///usr/local/src/linux/fs/remap_range.c
    title: Local 7.3 generic dedupe comparison and per-destination return handling
  - resource: file:///usr/local/src/linux/fs/btrfs/reflink.c
    title: Local 7.3 Btrfs remap and writeback path
  - resource: file:///usr/local/src/linux/fs/ioctl.c
    title: Local 7.3 request-size and copyout behavior
verification:
  method: Reconsidered prior independent account under human correction and traced coordinated inspection and sync group boundaries; Markdown and provenance check
  scope: Design only; no implementation, new benchmark, host mutation, privileged operations or reading of concurrent addenda and hash shortlist
---

> **Scope correction, 2026-11-06:** There is no intent to perform deduplication;
> `FIDEDUPERANGE` and fan-out merge were a misunderstanding. Effect proposals
> and their implementation choices below are historical, not current plans. See
> the [comparison-only direction](equality-checks-pitch0.gpt6ax.md).

# A bigger, useful build

My [previous synthesis](/design/observation/fact-execution0-syn0.gpt61th.md)
was too cautious in its recommended delivery. It treated held layout hashes as
something to measure later and verify-and-merge as a prospective effect. The
human wants a more aggressive, tuned system that can **resolve real work**. I
now recommend a coordinated build with three first-class selectable capabilities:

1. **Exact backing correspondence:** conditional read-only comparison of
   supported actual snapshot counterparts, using normalized FIEMAP data.
2. **Held layout fingerprints:** acquire and hold a compact canonical FIEMAP
   fingerprint, reuse the source result across destinations, and compare either
   as a fast filter for exact verification or as an explicitly probabilistic
   backing-layout answer with a named risk contract.
3. **Authorized source-to-N verify-and-merge:** issue bounded
   `FIDEDUPERANGE` batches with independent destination outcomes and honest
   partial-effect receipts. This is a useful selectable job, not a hidden
   comparator or a future footnote.

These are proposals for a broader implementation commission, not accepted APIs
or authority to mutate a host in this documentation task. Keep current stat,
JW and sync defaults unchanged: a user opts into a profile and, separately,
grants any mutation. Hash selection awaits the independent hash study; this
addendum does not read it or choose an algorithm by intuition.

## The system: resolve once, select work, receive outcomes

An operation binds source and destinations, chooses a **resolution profile**
and resource limits, and selects a consumer that interprets typed facts. A
finite acquisition recipe obtains only demanded facts; pure assessment reports
the named relation and selects authorized work; a group executor carries out
selected effects; a reducer reports both comparison coverage and effect receipts.
One source can feed N target lanes. This is a common *resolution vocabulary*
joining existing owners, not a second scheduler or an untyped provider registry.

The critical distinction is not "small check versus later mutation": it is
that a check and an effect can cooperate within the same selected job without
confusing their claims. A fingerprint can decide which peers merit exact backing
comparison or dedupe. A successful dedupe establishes a range-specific
verify-and-merge receipt, not proof of preexisting sharing. A read-only result
never manufactures permission to rewrite a target.

### Concrete proposed surface

The following is contract sketch, not completed Rust signatures:

```text
LayoutRequest { range: WholeFile | Range, profile, sync,
                output: Fingerprint | Map | FingerprintAndMap,
                exposure: Assessment | Policy | Prepared }
LayoutFact = NotRequested | Available {
    scope, object_binding, observed_eof, profile, fingerprint?, map?
} | Unsupported(reason) | Unresolved(reason)
LayoutFingerprint { schema, algorithm_id, width, seed_id, digest }
resolve_backing(source_fact, target_fact, mode) -> BackingResult
mode = Exact | HashThenExact | HashRiskAccepted
BackingResult = Equal | Different | Unsupported(reason) | Unresolved(reason)
```

Ordinary I/O failures are structured errors, not another spelling for an
unsupported map. A directly usable bounded descriptor reader and inspection's
private physical acquisition seam invoke **one implementation**. A pure
post-metadata demand requests this typed family; regular-file size mismatch
can avoid an ioctl. Preserve `Demand::FULL`'s old meaning and forward new
methods through borrowed consumers. `SideFacts` exposes the selected typed
observation under consumer-specific masks; no path-keyed secondary lookup.
Compile out the family and backend when the capability is absent. The build
with capability enabled but stat selected must make zero map opens, ioctls,
allocations or budget reservations; separately measure added struct layout
and demand dispatch, because Cargo feature unification can enable them widely.

The reader paginates once, incrementally canonicalizes, and feeds a hash sink,
a map collector, or both. Consumers with compatible profiles in a joined
acquisition are unioned before the read, so map plus hash costs one FIEMAP
walk, not two. A digest can be derived from an already retained canonical map.
If a map is requested **after** a hash-only stream has been discarded, it
cannot be reconstructed: explicitly reread under a fresh binding or return
unavailable; never silently call I/O from a fact accessor. Hash-then-exact
therefore chooses up front between retaining maps for likely matches, streaming
fingerprints and reacquiring only matches, or lockstep pair streaming; the
profile exposes that cost and stability choice. The same physical fact family
supports all three without pretending they have identical lifetimes.

### Fingerprint meaning, not just a fast hash

Hash a versioned, unambiguous canonical stream: supported-domain/profile and
sync semantics are bound in the fingerprint metadata; encode EOF, requested
range, logical data/hole runs and checked normalized filesystem addresses, with
lengths and explicit framing. Coalesce adjacent equivalent linear address runs
and adjacent holes so kernel record segmentation does not alter a digest. Clip
at EOF, distinguish data from holes, and reject unknown/nonlinear encodings
before hashing; empty/all-hole outcomes remain explicitly vacuous. Exclude
incidental `SHARED` and pagination/LAST flags from the semantic stream: an
unrelated third-party clone can change SHARED without changing corresponding
addresses. If a profile *requires* SHARED as a separate predicate, represent
and validate that observation separately; do not claim the stable layout hash
proved it.

Compare fingerprints only if schema, algorithm, output width, seed identity,
range/profile and the verified **live filesystem address domain** agree. The
scope binding is not a raw physical identifier to equate across filesystems;
subvolume-qualified inode identity binds observations to objects, while the
canonical stream deliberately excludes object identity so different snapshot
inodes can match. Collision risk applies even to a fast wide hash. Two explicit
policies are useful:

* **Filter + exact:** hash mismatch proves the complete canonical streams
  differ; matching hashes are candidates for exact interval comparison. Report
  a confirmed result only after the latter. The cost can be a second FIEMAP
  walk for matches unless the maps were retained.
* **Probabilistic comparator:** matching complete fingerprints can be returned
  as `Equal` **under a distinct semantic identity and collision-risk contract**;
  result metadata must make this weaker claim visible. Specify algorithm,
  width, schema and seed handling in the identity, and limit this to a declared
  non-adversarial workload unless the selected hash supports the relevant
  adversarial model. A fast unkeyed hash is not an authenticity primitive.
  Unknown/stale/incompatible fingerprints are unresolved, not equal or different.

Choose actual algorithm/width after the commissioned independent study and
measure tiny and fragmented maps. The `algorithm_id`, width, seed/version and
wire encoding must be stable and reproducible where comparison is intended;
per-process random seeds improve some threat models but prevent cross-process
comparison unless the exact seed binding is shared. No performance claim here
selects a particular hash. Layout hashes do **not** hash file content:
equal-byte independent copies usually have different layout fingerprints.
Content digests, including filesystem-checksum extraction, are separate optional
candidate evidence, not part of the first layout-hash semantics.

Held means bounded reuse within an explicit stable observation scope, not a
permanent proof. Tie each held fact to descriptor-derived object/domain and
profile plus a declared stability lease. Invalidate after any source or target
write, remap, truncation, punch, clone/dedupe, defrag or unknown effect that
could change mappings; external changes remain a caller stability premise.
Do not place live map or fingerprint proof in the current cross-call metadata
success cache simply because source session generation matches. A digest kept
past scope is historical or a candidate requiring fresh validation, not current
evidence. A completed verify-and-merge invalidates destination layout facts;
also invalidate donor SHARED-sensitive observations and any affected peers,
including uncertain attempts. Obtain a fresh observation if a later job needs
new backing truth; a dedupe receipt is not an invented new FIEMAP map.

## Selectable verify-and-merge as real execution

Propose a typed work request such as `VerifyMerge { source_range,
destinations: [(lane, target_range, grant)], on_different, on_unsupported }`.
The grant identifies the live effect binding, destination object/range and
permitted mutation; it is not inferred from matching hashes or a comparison
result. Fallbacks such as clone/replacement require separately validated
authority and remain explicit. The kernel compares bytes and can merge sharing;
the operation does not imply private inode or preserve sharing forever.

For a joined group, validate all selected sibling work, route bindings, source
and target types, relevant privacy/alias policy, compatible offsets/ranges,
filesystem scope, resource reservations and fallback grants before effects.
Then group by the same bound source file, compatible source range and permitted
filesystem; open and pin a bounded set of descriptors, split target groups to
the runtime/kernel request capacity and split ranges to supported limits and
alignment. Issue ioctl chunks only after validation, join started work before
returning, and map each response to its exact destination and range. Destination
errors need not erase successful peers; document lane termination versus retry.
Ranges unprocessed, differing, unsupported, errored or uncertain are not
successfully resolved. A full-file receipt requires complete, independently
credible range coverage including EOF/tail rules; partial verified ranges are
useful but not whole-file satisfaction.

Proposed receipt is per lane and range: `MergedVerified`, `Different`,
`Unsupported`, `Failed(cause)`, `Uncertain` or `NotAttempted`, with explicit
requested/established coverage, call and binding identity, plus which effects
may have occurred. Retain evidence of earlier effects even if a later chunk
fails. Kernel status and returned byte fields are inputs to this accounting, not
an unconditional full-success oracle. The inspected Linux 7.3 code continues
after ordinary destination errors but may stop for a fatal signal after
preinitializing later statuses; zero-length SAME is not coverage. Its generic
path assigns the clamped request length to `bytes_deduped` on nonnegative
return, not the filesystem's returned progress; copyout may fail after effects.
Where the interface cannot establish exact progress, mark uncertainty and use a
justified postcondition check, not optimistic retry or invented completion.
Request capacity is page-size and ABI dependent: 127 is only the 4 KiB,
24-byte header/32-byte entry example. Kernel behavior must be revalidated on
the actual supported versions.

### Group architecture: two viable choices

**A. Compose a group executor over the current barrier — recommended.**
[`next_group_prepared`](/tree/compare/src/coordinated/mod.rs) first inspects
admitted lanes, invokes *pure* per-lane lowering, then preflights and accepts
their local results. [`SyncCursor::next_group`](/transfer/sync/src/coordinated/mod.rs)
retains plans only for applications with `application_need`, creates a barrier,
and refuses the next group while applications are pending. Extend selected
work/need and its owner so explicitly authorized merge requests are not dropped
as clean no-work plans; gather compatible lane requests **after** group return,
while the barrier still protects the group; execute and record per-lane
dispositions before advancement. The existing lane-by-lane application model,
plan retention, effect binding and resume/refresh logic need concrete changes
to represent a joint invocation and partial per-lane completion. Guard and
error precedence stay lane-local where possible; a group-wide source failure
and peer-continuation rule must be specified rather than assumed.

**B. Insert an explicit resolution stage into group acceptance.** A staged
group object could collect observations, decide cross-lane work, execute and
only then finalize aggregate results. This makes effect-derived outcomes
available before acceptance and naturally expresses a shared source request,
but changes the present pure comparison/acceptance boundary, summary timing,
failure precedence and checkpoint semantics. It risks making ordinary
comparison pay for an effect-driven scheduler. Choose it only if A cannot
correctly express a required same-group dependency, not to make the APIs look
uniform.

I favor A **with a small common resolution request/result vocabulary** between
inspector and executor. This is a more substantial integration than merely
adding an ioctl: actual lifecycle, selected-work publication, coordinated
application state and restoration must evolve. Do not run the ioctl inside
lowering; callbacks can precede another lane's failure and are explicitly pure.
Preserve no-effect clean groups, physical routes versus logical paths, declared
guards, whole-batch validation, selected execution enrichment and `LegacyFull`
per-name error ranking. Test the group contract, not only a standalone ioctl.

## Example: one source, five targets

Assume a stable source and five independently authorized destinations in one
actual filesystem. The selected job is **fingerprint filter plus exact backing
check, then verify-and-merge where authorized**. It is not the default job.

| Destination | Resolution | Explicitly selected merge job and final report |
| --- | --- | --- |
| A: already shared, supported mapping | Fingerprint matches; exact normalized intervals confirm corresponding backing. | Policy may skip dedupe to avoid repeated work; report confirmed preexisting backing, no effect. |
| B: equal bytes, independently allocated | Fingerprint differs: known different layout/backing, not byte inequality. | Candidate goes to authorized dedupe; if complete SAME/merge is established, report prior backing difference and verified merge receipt separately. |
| C: different bytes | Fingerprint may differ or collide; neither decides byte difference. | Dedupe reports DIFFER for its range; report byte difference for that attempted range, no implied replacement unless explicitly granted. |
| D: compressed or inline representation | Layout profile cannot soundly establish corresponding backing; report unsupported, even if the raw tuple looks equal. | If separately eligible and authorized, dedupe can still compare/merge bytes using kernel semantics; record its receipt and coverage, not a fabricated FIEMAP proof. Unsupported effect remains unsupported. |
| E: destination permission or I/O error | Report available fact/error honestly. | The applicable per-destination failure is reported, other valid peers continue under the selected policy; a request-level/copyout ambiguity may instead leave multiple receipts uncertain. |

Here B, C and D cannot be discarded merely because the layout hash differs or
is unsupported: this job seeks verification plus reclamation, not only existing
backing matches. Another profile may instead use a content-digest filter, but
must pay for its production and define what candidates it may exclude. A pure
probabilistic backing profile would stop at matching fingerprints with its named
risk and would never invoke dedupe.

## Tuning and staged delivery

The ambitious scope still needs discriminating gates, but hashing and dedupe
are **landings**, not open-ended follow-ups:

1. **Resolution contract and one-pass facts.** Feature-gated typed request,
   outcome, scope, masks, budgets and common physical reader. Include
   streaming canonicalization and configurable hash implementation chosen
   after the independent study, plus map, hash and combined output. Synthetic
   tests cover segmentation, holes, EOF, flags, cross-domain, profiles,
   failures, demand forwarding, no hidden I/O and feature-off/stat overhead.
2. **Useful read-only profiles.** Deliver direct exact backing, held fingerprint
   comparison and hash-then-exact; add the explicitly risk-accepted hash-only
   profile if the human selects its contract. Ordinary and Exact inspection,
   source-to-N reuse, group output, unsupported/unknown traversal coverage and
   preserved error ordering are integration gates, not post-delivery wishes.
3. **Verify-and-merge effect.** Deliver the opt-in source-to-N group request,
   explicit grants/fallback, bounded batching, per-destination/range receipts,
   invalidation and cancellation/ambiguous-return handling in the chosen group
   composition. Exercise partial failure and restoration with healthy peers. No
   JW default or automatic dedupe change is needed to make the capability real.
4. **Real fixtures and tuning across the combined job.** Use small explicitly
   owned Btrfs subvolumes and snapshots, supervised sudo for setup/cleanup only;
   use loop mounts only when separate filesystem or mount control is genuinely
   needed. Configure compression before new writes and verify actual extent
   flags; snapshots do not recompress old extents. Test shared, independent
   equal, different, partial, compressed/inline, unknown, error and multi-target
   cases, with relation evidence independent of the tested result.

At each landing keep bounded per-file, group and operation resources. Measure
the absent feature and enabled-stat path; fixed overhead for tiny maps; hash
incremental cost and canonicalization on fragmented maps; source hash/map/fd
reuse across N; matching-map reread versus retained-map peak; syscalls per group
versus kernel work **per destination**; active and completed-but-held results;
invalidation/reacquisition; cancellation, budget refusal and deterministic
versus schedule-dependent coverage; and full traversal/output cost, not just
hash throughput. A hash-only stream may save memory but lose when exact matches
force rereads. A held map can help many destinations while extending leases.
Nonblocking budget refusal avoids deadlock but can make coverage depend on
scheduling; reserved ordered shares improve determinism at utilization cost.
Report these as observable resolution tradeoffs, not implementation trivia.

The existing benchmark measures one destination on a single host with
incompressible PRNG data; it does not establish compressed coverage or fan-out
speedup. The inspected local Linux 7.3 path reads folios and compares bytes with
`memcmp`, exiting on mismatch; the 7.1 benchmark's early mismatch timing does
not prove checksum-only refusal or no physical I/O. Measure batching, early and
late mismatches, cache state, sharing and fragmentation before claiming a win.

## Decisions and remaining evidence

The consequential human choices are: whether to commission all three opt-in
capabilities as proposed; whether hash-only probabilistic equality is useful
and under which collision/adversary contract; whether SYNC/writeback is
acceptable for the read-only profile; and whether verify-and-merge may change
sharing topology, with what destination authority and fallback policy. Budget
coverage determinism is a further operating choice. Exact algorithm, ABI and
version support, live cross-subvolume domain identification, full-range receipt
feasibility, and group state representation are technical work to resolve during
the build. None of those unknowns justifies excluding hashes or fan-out from the
forward scope.
