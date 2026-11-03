---
type: ArchitectureProposal
title: Typed backing facts in the existing execution system
description: Independent source-grounded design for pairwise snapshot backing checks, finite fact acquisition, bounded evidence lifetimes and a simpler filesystem acceptance setup.
resource: /design/observation/fact-execution0.gpt6am.md
status: proposed
generated: { by: "model:openai/gpt-6-astra#medium", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e60d9de24ffejKL0z1Z1uydB53"
    title: Independent commissioned account of typed backing facts, actual execution boundaries, multi-level resource costs and direct-subvolume testing
  - resource: /doc/architecture/README.md
    title: Maintained owner map and immediate-batch decision contract
  - resource: /tree/observe/README.md
    title: Physical observation and caller-owned enumeration resources
  - resource: /tree/observe/src/facts.rs
    title: Actual early facts and provenance
  - resource: /tree/inspect/src/acquire.rs
    title: Concrete fact views, private acquisition, per-inspection outcomes and successful cross-call cache
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary staged and full-profile acquisition, lane ordering and execution enrichment
  - resource: /tree/inspect/src/declared.rs
    title: Declared acquisition, expectation checking and comparator dispatch
  - resource: /tree/inspect/src/comparison.rs
    title: Comparator identity, demand, comparison results and borrowed forwarding
  - resource: /tree/inspect/src/policy.rs
    title: Pure shape and whole-batch selection contracts
  - resource: /tree/inspect/src/prepared.rs
    title: Runtime-only facts and immutable semantic selections
  - resource: /tree/inspect/src/source.rs
    title: Original listing hints, shared source acquisition and retained-capacity accounting
  - resource: /tree/compare/src/pair.rs
    title: Worker-side clean-plan release after child lowering
  - resource: /transfer/sync/src/apply.rs
    title: Selected execution demand and whole-batch input validation
  - resource: /transfer/sync/src/opaque.rs
    title: Existing effect dispatch and release of parent facts before child execution
  - resource: /measure/phases/src/lib.rs
    title: Existing recorder and reserved extent observation/comparison classes
  - resource: /support/filesystem/README.md
    title: Current loop-rig contract and explicit skip limitations
  - resource: /support/filesystem/src/guardian.sh
    title: Actual loop setup and cleanup lifecycle
  - resource: /support/filesystem/tests/btrfs.rs
    title: Existing clone smoke coverage rather than backing-relation fixtures
  - resource: /design/observation/facts0.gpt6am.md
    title: Historical finite-demand rationale, now substantially realized
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Prior-wave integration proposal examined critically, not accepted policy
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Prior synthesis and relation-correctness campaign distinctions
  - resource: /design/comparison/dedupe-fiemap0.gpt6a.md
    title: Prior finite storage stage, bounded maps and version-specific kernel findings
  - resource: /design/comparison/dedupe-fiemap0.gpt61tm.md
    title: Independent prior mechanism/effect separation and fixture requirements
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Prior normalized-address proof and compressed/inline limitations
verification:
  method: Current named source inspection and explicit document/provenance check; no implementation, filesystem experiment or benchmark
  scope: Independent design at checkout parent ca5ab685; kernel semantics are attributed to prior research, not reverified here
---

# Recommendation and situation

**Extend the typed fact system, with an optional bounded extent reader beneath it.**
The two are complementary: a directly usable physical reader is a mechanism;
`SideFacts` is the existing consumer interface. Giving maps a typed field does not
require a second lookup system, a public provider registry, or a new execution
architecture. Compile-out support is a credible way to preserve the default path.

The requested result is a pairwise check of a file against its counterpart in
another snapshot, eventually selectable in diff-dirs. It is not yet an instruction
to deduplicate, replace, require a private receiver inode, or adopt a stronger JW
refresh policy. Those can consume the result later. Actual Btrfs snapshots cross
subvolumes; the older same-subvolume proof profile is an exploratory subset, not
completion of this request.

The bigger system already joins discovery, explicit acquisition, pure comparison,
selection, ordered traversal and selected effects. Preserve that successful model.
Its immediate batch is a publication and validation boundary; its runtime facts
are deliberately separate from saved decisions. The important architectural work
is to fit **an expensive, variable-sized, short-lived fact** into those contracts.
That is more specific than rebuilding assessment or inventing generic providers.

This is an independent account. The concurrent parent account was not read. The
prior [integration review](/design/observation/backing-integration0.sol61h.md)
correctly identifies snapshot scope and the missing acquisition seam. I differ in
emphasis: a typed field extension is a sound architectural starting point, not a
merely mechanical alternative to a bounded reader. Public replaceable-provider
infrastructure is not a prerequisite for either.

## 1. What the current system actually supplies

| Layer | Source-grounded behavior | Implication |
| --- | --- | --- |
| Observation | `Entry` exposes already-returned hints; explicit metadata/link functions perform I/O. Native listing is optional, independent of other observations. | FIEMAP should not be a new directory-listing backend. |
| Early facts | `EarlyFacts` has kind, optional inode and origin. `AcquisitionCell` retains hints; `LiveFacts` exposes resolved kind/origin but not the original whole hint value. | Carrying hints forward is inexpensive in concept, but is a separate value/layout change, not a new probe. |
| Late facts | `Demand` has attributes/link booleans; `SideFacts` has typed borrowed `Available` fields; `LiveFacts` owns corresponding `Arc`s. Legacy `Facts` supplies full metadata/link projections. | Yes, present late fact families follow concrete fields and explicit demand. No, there is not a uniform public provider plug-in protocol. |
| Acquisition | `Acquire` is crate-private; `Physical` delegates to observe and records actual operations after cache decisions. Cells retain outcomes within an inspection. | Add one physical operation deliberately, including errors, demand masking and diagnostics. Do not describe this as registering a public provider. |
| Source reuse | Shared `AcquisitionCell`s serve immediate peers; `SuccessfulCell` retains only successful metadata/link observations across calls. | Immediate source-map reuse can fit without putting volatile maps into cross-call retention. |
| Ordinary inspection | Names admission, shapes, shape policy, unioned acquisition, comparison, batch selection, semantic validation, then selected-execution enrichment. LegacyFull is an explicit alternate schedule. | A post-attribute extent phase has a clear insertion point; there is no existing arbitrary dependency solver. |
| Declared inspection | Exact/census admission and route guards precede real lookup, expectation demands, comparison and declared selection; execution inputs follow selection. | Reuse a small assessment kernel, preserving these different admission and authority contracts. |
| Runtime publication | `PreparedDirectory` holds facts plus an `Arc<DirectorySelection>` and live binding. Selections do not contain maps or OS metadata. | New evidence belongs to the runtime side; an extent field does not require a serialization format change. |

These findings are the current counterparts of the historical
[fact-demand proposal](/design/observation/facts0.gpt6am.md). Its old full-acquisition
counts and old paths must not be repeated as today's behavior. Searching the tree
Rust sources for FIEMAP found no implementation. Reserved phase classes are names
for future instrumentation, not a backend.

### Execution already performs part of the proposed consolidation

[PhysicalExecutionDemand](/transfer/sync/src/apply.rs) requests source attributes
for installed regular files, source link text for symlinks, and platform-specific
extra facts. Inspection fills those inputs **after selection and before batch
publication**. `require_execution_inputs` then checks all siblings, including
fallible mtime extraction, before an immediate effect. This is not a second
filesystem assessment pass. Normal execution consumes a prepared batch; the
public refresh boundary has a different reason to inspect again.

[Opaque dispatch](/transfer/sync/src/opaque.rs) already prepares immediate slots,
drops the parent batch, and then runs children whose finish frames do not borrow
the fact slab. [Paired comparison](/tree/compare/src/pair.rs) lowers child context
and drops clean facts in the worker instead of under the frontier mutex. These are
valuable existing lifetime boundaries. Extending them is better than creating a
parallel map-lifecycle scheduler.

There is nevertheless real duplicated **comparison dispatch**: ordinary and
declared paths both assemble `ComparisonInput`, mask facts, dispatch phase-aware
comparison and translate errors. Their surrounding loops differ. Ordinary staged
inspection parallel-maps acquisitions/comparisons; declared acquisition can use
`indexed_map`, but its check/compare/select loop is ordered. Ordinary comparison
explicitly rejects a comparator returning `NotAssessed`; declared dispatch lacks
that same explicit local check. A helper can make the requested-comparison rule
consistent without merging route guards, expectations, policy callbacks or effects.

Do not call this helper “execution” if that implies filesystem effects. It
executes an **assessment recipe** inside inspection; sync remains the effect owner.

## 2. Alternatives, without a false dichotomy

### A. Typed extent facts plus a physical reader — recommended

Add a feature-gated borrowed extent observation to `SideFacts` and owned storage
to the corresponding live acquisition representation. The physical reader lives
in observe, with a direct-use function accepting a bound regular file, request and
resource owner. Inspection invokes the same implementation through its private
acquisition seam. No callback looks up a second path-keyed map collection.

This is coherent with current metadata/link facts. The reader can be directly
useful without making every inspector fact externally injectable. A private page
source or reader substitution seam supports deterministic tests. A public reader
trait should wait for a concrete external backend consumer; a direct public read
function alone already supplies useful composition.

### B. Independent pair checker only

A direct `check_backing(a, b, limits)` can stream two maps and promptly drop pages.
It is attractive for one-off callers and early backend validation. As the sole
diff-dirs integration, however, it either hides I/O in a comparator or establishes
a parallel scheduling/failure/cache channel. It also loses easy donor reuse.
Use it as a composition of the reader and pure relation evaluator, not as a second
engine that inspection secretly invokes from pure callbacks.

### C. Generic provider registry or typed generic fact bundle

A registry can add independent families without editing every struct; a generic
fact bundle can compile unused families out. Both need consumer-demand composition,
masking, error ordering and cross-lane reuse rules. Generics would also spread
through policy, prepared data and execution signatures. Neither is justified by
the present one-family addition. Revisit with a second substantial family whose
requirements cannot be expressed cleanly; do not prepay for hypothetical plugins.

### Compile-out and enabled-but-unused are separate requirements

Gate the extent family, native dependency and extra stage behind an additive
capability feature forwarded through relevant crates. A build without it should
have no extent field, allocator/resource owner, ioctl code or extra demand walk.
With it compiled in but the stat comparator selected, there should be no map
allocation, opens, ioctls or extent budget acquisition. There may still be a field
size and branch cost; measure that configuration separately. Cargo features are
unified across dependencies, so “optional” is not a per-caller layout promise.

Preserve `Demand::FULL` as the existing compatibility profile, not “all future
facts.” A new typed `ExtentRequest` can be returned by a default-none post-attribute
method and still produce a normal `SideFacts.extents` field. Separate request
stages do not entail fractured consumer lookup. A simple bool is sufficient for
presence of demand only if range, synchronization and limits are immutable inputs
elsewhere; otherwise the request needs those typed parameters.

## 3. Proposed contract and hypothetical flow

The following vocabulary is a proposal, not a compiled API:

```text
ExtentRequest: logical range/profile + synchronization choice
ExtentObservation: observed scope/object identity + EOF + mapping outcome
MappingOutcome: Supported(Map) | Unsupported(reason) | Unresolved(reason)
SideFacts.extents: NotRequested | Known(&ExtentObservation)
Acquisition failure: original operation/path/I/O cause, separate from outcomes
```

Limits belong to the run/resource owner as well as any per-request cap. A request
cannot enlarge its operation budget. Empty supported maps are meaningful; `None`
cannot stand simultaneously for empty, omitted, unsupported and failed. Map records
are immutable and owned; physical-reader buffer borrows do not leak into facts.

The optional post-attribute method is pure and runs once. For the first backing
comparator it asks for maps only for regular pairs with equal EOF and suitable
known scope inputs; final comparison repeats cheap conclusions when maps were not
needed. It must not reject a raw check because receiver nlink is greater than one.
Both ordinary and declared paths use the same request/acquire/evaluate helper,
but retain their present admission, error precedence and final selection order.
LegacyFull must also reach this stage when used with a new comparator; its old
full schedule does not itself supply extents. Forward new methods through `&M`.

1. **Admit and resolve.** Enumerated pairs retain original hints. Exact lookup
   pairs use acquired-metadata provenance; no synthetic listing is added. Omitted
   comparisons and one-sided structural results incur no map acquisition.
2. **Acquire ordinary facts.** Existing cells satisfy shape/attribute/link demands.
   Determine cheap conclusions before opening files for maps.
3. **Request and acquire extents once.** Acquire using admitted physical cell
   coordinates or handles, not `ComparisonInput`'s logical display paths. Private
   staging and logical destinations can differ. Establish identity from opened
   objects, bind to the admitted observation and reject detected substitution.
4. **Evaluate purely.** Normalize supported maps and return a backing-specific
   result under its `SemanticId`. No hidden I/O in `compare` or fact accessors.
5. **Select and validate.** Existing policies receive the promised fact views.
   A read-only backing-check policy explicitly handles Unsupported/Unresolved
   while retaining their result and reason; it supplies legal nonmutating actions
   and directory descent rather than relying on Mirror's missing baseline.
6. **Prepare or lower.** Selected execution inputs still come from the existing
   demand seam. Read-only output can lower to comparison/coverage and release
   facts. An executor receives only facts its actual contract requires.

The read-only policy needs tests that report a Different backing result without
installing anything, and report an unresolved leaf without failing merely because
there is no default action. A diagnostic command must expose incomplete answer
coverage, not turn every non-Equal result into one undifferentiated “different.”

### Meaning and actual snapshot scope

Use a semantic identity such as `btrfs-corresponding-backing-v1`, with explicit
rules for EOF, holes, supported representation and synchronization. Within that
meaning, known backing mismatch is **`Comparison::Different`**. It is not forced
to be Unresolved because independent copies could have identical bytes. Equal
means this particular predicate, not every conceivable equality.

The [prior proof account](/design/comparison/reflink0.gpt6a.md) supports ordered
interval normalization: at each corresponding logical offset compare the supported
filesystem addresses, allowing different record segmentation. SHARED identifies
sharing with someone, not with this counterpart. Whether to retain its conservative
additional requirement is an explicit profile decision; it cannot replace the
pairwise check. Hole/data mismatch differs under a representation-sensitive rule;
matching holes and empty files are vacuous data satisfaction, not allocated shared
bytes. nlink/privacy and intended metadata are independent policies.

For cross-subvolume Btrfs snapshots, bind both observations to the same **live
filesystem address domain**, and object identity to subvolume plus inode, not
inode alone. `st_dev` equality or a copied filesystem UUID is not a complete
domain proof. The exact descriptor-associated identification procedure needs
implementation research and real tests. Restricting initial supported cases to
subvolumes reached within one verified mounted filesystem is reasonable; silently
requiring equal subvolume IDs is not. General cross-mount aliases/cloned images
can remain unsupported. Existing consumer route authority is separate from this
observer-domain identity; do not casually weaken it.

Prior kernel research reports compressed mappings can omit decompressed offsets,
and inline physical zero is not a data address. These encodings cannot earn a
general positive proof from matching FIEMAP tuples. Unsupported remains an honest
answer on compressed snapshots. This wave neither reverifies those kernel details
nor proposes a byte comparator. SYNC can cause writeback despite the check being
nonmutating in intent; its selection is part of the observation contract.

Pre/post descriptor stamps detect some races, not an atomic pair snapshot. An
opened descriptor prevents name substitution from changing that descriptor, not
concurrent mapping changes to its inode. Caller stability remains a premise.
Saved semantic results remain historical decisions, not certificates; re-preparing
unstarted work must reacquire backing observations if that decision relies on them.

## 4. Multi-level cost and lifetime model

Let `M(f)` be a map's charged **capacity**, not logical file bytes; `P(f)` its ioctl
pages; `E(f)` its extents; `L` active destination lanes; and `J` active inspection
jobs. These symbols describe accounting, not measured performance.

| Level | Cost to control | Proposed control / retained strength |
| --- | --- | --- |
| Feature absent | Layout, dispatch and dependencies | Compile out field and stage; compare layouts/builds, not just syscall counts. |
| Feature present, unused | Larger fact slabs, default-method dispatch, extra loops | Default-none request, avoid materializing a storage work list for a stat-only batch; measure this mode separately. |
| Facts | Outcome/Arc headers, masks, conversion and error storage | Typed borrowed view; one owned payload per observation; no path-keyed public side table. |
| Per file | Open/identity queries, SYNC, `P(f)` ioctls, `E(f)` normalization, allocation | Fixed page buffer, checked progress, per-file extent/page/capacity limits, early cheap rejection. |
| Directory | Full fact slab plus many maps until batch selection | Explicit batch budget; do not mistake per-file limits for a directory bound. |
| Source-to-many | Repeated donor reads versus retained donor maps and Arc operations | Share immediate acquisition outcome across requesting lanes; masks still hide unsolicited facts. |
| Active jobs | Up to `J` batches, descriptor/page buffers and queued prepared results | Shared operation owner charges live allocations, including handed-off facts; idle pool limits are insufficient. |
| Whole operation | Aggregates, retained frames/results, retries, backref costs and cancellation | Explicit result retention and runtime boundary; current frontier/effect join ownership remains in charge. |

Without a shared budget, a rough eager-directory payload is
`sum_source M(f) + sum_lanes sum_target M(f)` per joined group, then multiplied
across simultaneously live jobs/groups. Source sharing saves acquisition, not
necessarily peak retention. Ordinary `shared.rs` assesses lanes sequentially
after their names callbacks; parallel per-file work happens within a lane. Keeping
every returned prepared lane holds its target maps even when those lanes are not
simultaneously being assessed. “Only active readers” accounting misses this.

### Retirement: specify the contract before adding a counter

There are three different events:

1. Last semantic use: comparator, later policy, public prepared consumer or effect
   no longer needs the observation.
2. Last ownership release: all references to a map have gone.
3. Allocator release/reuse: its memory becomes reusable; RSS need not fall.

Existing RAII ownership expresses (2). A budget lease attached to the owned map
can return its charge once on final drop. Neither requires per-map done/gone flags,
a consumer bitmap, timestamps or a retirement registry. Charge allocations on
growth and release, and aggregate counters per job where possible; do not emit a
diagnostic event for every interval solely to understand lifetime.

Early retirement at (1) is harder than “drop the map after compare.” Today batch
`Policy::select` sees runtime facts, and `PreparedDirectory::facts` exposes the
published union. If the new field follows that contract, maps remain until the
last promised reader. Clearing a requested field while still advertising it as
available would violate the design that makes the facts system useful.

Two honest modes are possible:

- **Retained typed facts:** keep maps through existing batch/publication lifetime,
  with bounded admission and clean-plan lowering. This is the simplest first
  implementation and preserves the familiar consumer contract.
- **Assessment-only evidence:** explicitly distinguish comparator demand from
  policy/export demand; after all relevant pure callbacks, retain only a compact
  result and live scope binding where required. This can drop comparator-only
  maps before effects, but it is a new exposure/lifetime contract, not a free
  internal optimization. Batch selection still delays release when it requests
  maps itself.

Recommend retained typed facts first, with a measured path to assessment-only
evidence if peak memory or eligible coverage demands it. Do not add per-file
completion tracking just because maps are large. Coarse release at a directory or
joined group boundary can cost less and still meet a useful bound. Exact per-source
last-lane retirement requires either knowing future lane demand, a prepass, or
reference ownership that lasts through the group; all have costs. Start with the
already shared immediate cells and coarse group lifetime.

### Budget behavior is also answer behavior

The first implementation should decline a map with `Unresolved(Budget)` rather
than block a pool worker holding other maps until a sibling releases them. Such
blocking can deadlock when retained prepared facts cannot drop until the blocked
inspection returns. Distinguish deterministic per-file limits from operation
pressure: parallel admission can make the latter's coverage schedule-dependent.
Either promise that explicitly or assign deterministic bounded reservations to
jobs/ordered entries; do not silently claim identical coverage across schedules.

Choose and record budget defaults from measurements later. A strict small retained
batch budget may make wide directories unresolved even when every individual map
is tiny. That is a reason to evaluate assessment-only or chunked assessment, not a
reason to break whole-batch validation. Chunking may acquire/evaluate incrementally
while deferring effects until the complete batch is selected and validated, but
batch-wide policy fact access constrains what can actually be discarded.

Maps should not enter `SuccessfulCell`. Its existing metadata/link charge and cache
eviction do not establish a stable backing lifetime. Clone/dedupe, external writes
or defragmentation can change evidence without a useful stat-key change. A source
generation is bookkeeping, not a filesystem fence. Broader reuse requires an
explicit stable observation scope and independent justification.

### Measurements that discriminate the design

Use the existing [phase recorder](/measure/phases/src/lib.rs): `Physical` records
actual acquisition after reuse decisions, pure evaluation records map comparison.
Distinguish per-observation spans from ioctl page counts. Collect requested/eligible
pairs, source reuse, supported/unsupported/budget outcomes, pages/extents, active
and retained capacity high-water marks, opens, and total elapsed work. Diagnostic
instrumentation is not the timing baseline. Test disabled, enabled-stat, single
pair, wide directory, source-to-many and concurrent jobs separately. Count map
leases/allocations to evaluate bookkeeping cost before adding more bookkeeping.

The prior [synthesis](/design/comparison/dedupe-fiemap0-syn0.glm53max.md) remains
useful on relation-correct resets and different campaign postconditions. It does
not supply measurements of this proposed implementation. Fewer bytes retained,
fewer opens, or more reuse each can coexist with worse total latency.

## 5. Rethinking the acceptance setup

**Prefer a tiny explicitly owned directory on an available Btrfs filesystem,
with direct subvolumes and snapshots, for the first real relation fixtures.**
Use explicit sudo for setup/cleanup operations when needed, then run the probe
with ordinary intended access. A permanent capability-bearing helper is not
needed merely because setup needs privilege. No setup or host mutation was done
in this wave.

The current [support crate](/support/filesystem/README.md) is a direct-capability
loop builder with an external shell guardian. It checks for effective
`CAP_SYS_ADMIN`; it does not itself provide a bespoke installed privileged helper.
Its [tests](/support/filesystem/tests/btrfs.rs) create fixtures and demonstrate
clone bytes, separate inode and CoW behavior. They do not yet establish the full
pairwise relation matrix. A setup skip is printed and counted as `ok` by the
standard harness; retain the output and distinguish executed from skipped cases.

### Direct subvolumes versus loop filesystems

| Setup | Best use | Limit |
| --- | --- | --- |
| Owned directory/subvolumes on existing Btrfs | Real cross-subvolume snapshots, tiny pair fixtures, rapid developer acceptance | Shares filesystem-wide mount policy, allocator/backrefs and background activity with host; not isolation or performance evidence. |
| Owned loop image, explicit sudo lifecycle | Need a distinct filesystem, chosen mount options, no existing Btrfs, or cross-filesystem negatives | More setup/cleanup and loop/mount failure modes; still not representative production-storage timing. |
| Existing guardian builder | Useful unattended owned-loop cleanup where its privilege model fits | Direct-capability requirement can make developer tests skip needlessly; do not infer a need to install a privileged helper. |

Keep relation recipe construction separate from obtaining an owned test root.
Both setups should supply the same fixture recipes; tests need not care how that
root was obtained. There is no reason to delete the working loop implementation
or redesign its lifecycle before learning whether direct subvolumes cover the
first acceptance matrix. An explicit script with recorded created resources and
specific cleanup is sufficient for a small supervised setup.

### Compression is an observed representation, not a fixture label

Btrfs subvolumes on one filesystem are not independent mounts with independently
chosen filesystem-wide compression options. Prefer per-directory/inode compression
policy for test data created **after** the policy is set. Verify inheritance and
actual resulting encoding; policy assignment does not rewrite old extents.
Disabling compression must not be implemented by casually enabling NOCOW, which
also changes CoW/checksum behavior relevant to the experiment.

The exact supported command/property spellings should be checked against installed
btrfs-progs at implementation time. A compression property can choose an algorithm;
do not assume it offers the same compression-level control as mount configuration.
Incompressible data can remain uncompressed under an enabled policy. Tiny files
may be inline. A snapshot or reflink preserves backing representation; changing a
property on its destination does not recompress those shared extents. If a case
needs different storage representation, construct new bytes under the policy and
verify them; intentional rewriting/defragmentation is a different fixture action.

Consequently “compressed snapshot pair” needs observed encoded extents, and
“uncompressed pair” needs supported ordinary mappings. Use sufficiently sized,
compressible payloads for the former, explicitly configured newly created data
for the latter, and flush before observation under the selected contract. Record
kernel, btrfs-progs, filesystem/mount and policy details alongside raw observations.
Use loop filesystems only when isolated mount-level controls are actually needed.

### Small meaningful relation matrix

- Original and actual snapshot in distinct subvolumes, supported uncompressed
  extents: positive corresponding backing, including potentially equal inode
  numbers that must not collapse object identity.
- Independent equal-byte copy, with cloning disabled in construction: known
  backing mismatch once independently established. Equal bytes are not the oracle
  for sharing; fixture topology and raw map evidence are required as well.
- Each file shared with a different third party: SHARED on both must not create
  pairwise equality. Include partial CoW and offset-shifted sharing.
- Different record segmentation but identical corresponding supported addresses;
  holes, allocated zeros, empty/all-hole files and exact-EOF tails.
- Real compressed and inline representations: explicit unsupported outcomes,
  even for a successful clone/snapshot. A lack of suitable encoding is a fixture
  coverage failure/skip, not a positive proof.
- Cross-filesystem/domain rejection, pagination limits, unknown flags, unsupported
  ioctl, real I/O failure, and injected identity changes.

Synthetic reader tests establish arithmetic, pagination, overflow, masks, failures
and budget release. Real relation fixtures establish that the kernel/provider
contract meets the intended scope. Ordinary and Exact inspection tests establish
integration, omitted-demand suppression, source reuse and callback ordering.
None substitutes for the other. The bytes oracle is outside timing and checks
fixture intent; the system under test's final boolean is not its own sharing oracle.

## 6. Coherent first slice and remaining choices

Commission one bounded **read-only pairwise backing capability**:

1. A typed extent family, compile-out feature, bounded directly usable reader and
   pure corresponding-map evaluator. Prove synthetic decoding and demand behavior.
2. One optional post-attribute acquisition phase in both inspection schedules,
   preserving legacy full ordering, real physical routing, shared source outcomes,
   whole-batch validation and selected-execution enrichment. Keep maps out of the
   cross-call success cache and serialized selections.
3. A selectable nonmutating check policy exposing Equal/Different/Unsupported/
   Unresolved under its own semantic identity. Verify actual cross-subvolume
   snapshots before naming snapshot support complete; report compressed coverage
   honestly. Runtime selection should use one capable build, not separate binaries
   per comparator.
4. Direct-subvolume relation fixtures with explicit small setup, and capacity/
   acquisition measurements at the levels above. Preserve the loop setup as an
   alternative root provider when required by the test.

This is a focused extension, not a sweeping rebase. Changes justified immediately
are typed facts, one finite stage, a shared comparison-dispatch helper, resource
ownership and result policy. A generalized provider framework, streaming/chunked
whole-batch policy contract, exact per-map retirement graph, dedupe effects and
stronger native refresh are contingent follow-ups.

Before fixing the public API, settle these genuinely consequential choices:

- Does the first comparator retain the older extra SHARED requirement, or is
  supported pairwise address correspondence sufficient after kernel verification?
- Is SYNC permitted for the check, or does nonflushing observation report unresolved
  dirty mappings? Both must be explicit profiles, not an invisible fallback.
- Do callers need maps in published prepared facts, or only during assessment?
  Start with the normal typed contract unless a measured retention problem or a
  concrete consumer justifies changing it.
- Is schedule-dependent budget exhaustion acceptable, or must answer coverage be
  deterministic under parallel execution? The memory bound alone does not decide.
- What exact live-filesystem identification permits the intended snapshot topology?
  This needs backend evidence, not a same-subvolume escape hatch.

The expected payoff is a new truthful predicate that composes with the system
already in use. The first result may expose limited compression coverage or show
that mapping cost exceeds cloning for some workloads. Those would be useful
findings about the capability, not reasons to blur its meaning or replace the
existing successful fact/consumer architecture.
