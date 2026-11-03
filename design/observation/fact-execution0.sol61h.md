---
type: DesignBrief
title: Fact-driven execution with bounded expensive observations
description: Independent parent expectations and a hypothetical extent-fact integration, preserving the existing fact/consumer model while making lifetime and multi-level performance obligations explicit.
resource: /design/observation/fact-execution0.sol61h.md
status: independent-hypothesis
generated: { by: "model:openai/gpt-6.1-sol#high", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e61a523a6ffef0z5ECCK5z73dC"
    title: Human commissions independent Astra-medium and parent accounts, favors typed extent facts, requests whole-system performance reasoning and reconsiders privileged loop-rig complexity
  - resource: /tree/inspect/src/acquire.rs
    title: Concrete demand masks, borrowed fact fields, live payloads and private acquisition substitution
  - resource: /tree/inspect/src/shared.rs
    title: Ordinary admission, staged and compatibility acquisition, comparison and selected execution inputs
  - resource: /tree/inspect/src/declared.rs
    title: Exact lookup and census schedule, guards, comparison and declared selection
  - resource: /tree/inspect/src/comparison.rs
    title: Explicit comparator meaning, finite demand and diagnosed borrowed dispatch
  - resource: /tree/inspect/src/policy.rs
    title: Existing policy stages, demand masking and execution-owned additional input requests
  - resource: /tree/inspect/src/source.rs
    title: Shared source cells, active versus idle cache accounting and existing diagnostic costs
  - resource: /tree/inspect/src/prepared.rs
    title: Runtime facts separated from immutable semantic selections
  - resource: /tree/compare/src/frontier.rs
    title: Existing completion-driven scoped execution and bounded retained frontier results
  - resource: /support/filesystem/src/lib.rs
    title: Current loop fixture builder, direct privilege check and guardian lifetime
  - resource: /support/filesystem/src/guardian.sh
    title: Existing loop image, mount and cleanup ownership
  - resource: /design/observation/backing-integration0.sol61h.md
    title: Prior integration assessment whose extension-versus-framework alternatives are reconsidered here
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Prior pairwise backing predicate, compressed mapping limitation and narrower snapshot scope
  - resource: /doc/architecture/README.md
    title: Existing component owners and composition model to preserve rather than restart
verification:
  method: Current source reading and independent design reasoning; explicit Markdown/provenance checking
  scope: Expectations and hypothetical construction only; no implementation, benchmark, new kernel verification or privileged filesystem operation
---

# Ask and model

**Make more useful questions available through the working fact/consumer system,
without making its cheap questions expensive.** The immediate question is whether
two corresponding files have matching backing, including across actual Btrfs
snapshots. The larger system is demand-driven tree execution: observe once where
reuse is valid, expose honest typed facts, assess with explicit meaning, select
authorized work, and retire runtime resources at their last necessary use.

This is my independent expectation brief, written without reading Astra's
concurrent account. It revises my conversational preference for a more separate
observation unit. A directly usable native acquisition function and a field in
the existing fact context are complementary, not competing architectures.

The [maintained architecture](/doc/architecture/README.md#components-and-ownership)
already has the important owners. I do not propose replacing its execution model.
The test for a structural change is whether it improves that model for a concrete
use, not whether FIEMAP can be made into a self-contained new subsystem.

# What the existing context already gets right

[Acquisition](/tree/inspect/src/acquire.rs) supplies concrete `attributes` and
`literal_link` fields through `Demand`, `SideFacts` and retained `LiveFacts`.
`Available::NotRequested` distinguishes an unrequested field from an absent side.
Consumer masks prevent a comparator or policy from seeing another consumer's
opportunistically acquired facts. The physical implementation is behind private
`Acquire`/`Physical`, not a public provider registration system.

Thus, yes: **typed extent facts fit this model**. Their acquisition cost and
lifetime differ from metadata; their field-based exposure need not differ.
Compile-gating their fields and implementation is a credible option, especially
to preserve default entry size. Capability compilation and runtime demand remain
separate: enabling a feature must not request maps for stat-only callers.
`Demand::FULL` must remain the existing compatibility demand, not silently acquire
every expensive future fact.

Enumeration and Exact lookup feed the same interpretation without being the same
physical operation. Original hints retain their provenance; no additional listing
should be introduced to supply hints for Exact inputs. Live descriptor identity,
not listing inode hints, establishes the scope of a backing observation.

# Hypothetical construction, not a settled signature

1. Add a feature-gated typed extent observation field to the existing borrowed
   facts and runtime storage. Its result must distinguish supported mapping,
   unsupported representation and exhausted/incomplete acquisition; real I/O
   errors retain their causes. A requested unsupported field is not NotRequested.
2. Preserve the initial metadata/link demand stage. Add one finite post-metadata
   request for expensive facts, with a default of none for existing consumers.
   Size mismatch can terminate a backing comparison without two FIEMAP queries.
   Accessors and comparison remain I/O-free; no implicit request-more-facts loop.
3. Acquire maps through the physical observation layer, using admitted opened
   objects, explicit synchronization and caller-owned bounds. Give that mechanism
   a directly usable function; the inspector calls the same implementation.
4. Compare corresponding intervals purely. Matching backing, known differing
   backing and unavailable evidence remain distinct. `Comparison::Different` is
   valid for a backing-specific semantic identity; it does not imply byte
   inequality. Privacy, metadata obligations and fallback are separate consumers.
5. Report through an explicit read-only selection policy which continues descent
   and tolerates unsupported leaves without pretending they match. Do not change
   ordinary Mirror or introduce effects merely to make the comparator run.

The maps remain facts, while pairwise compatibility is assessed using both sides.
Actual snapshots need a verified same-filesystem domain and subvolume-qualified
object identities; equal inode numbers across subvolumes do not imply aliasing.
The [older proof profile](/design/comparison/reflink0.gpt6a.md#conservative-initial-btrfs-profile)
is deliberately narrower and cannot be relabeled snapshot support unchanged.

For [ordinary](/tree/inspect/src/shared.rs) and
[declared](/tree/inspect/src/declared.rs) inspection, share the newly introduced
request/acquire/compare mechanics where contracts agree. **Do not consolidate the
entire schedules merely because both execute stages.** Admission, guard order,
legacy error ordering, source sharing and selected execution inputs already have
owners. One leaf helper might suffice; rewriting the scheduler is not implied.

Borrowed comparator implementations must forward new request methods, as they
already forward diagnosed comparison. Feature-off and feature-on/no-demand cases
need explicit tests rather than assumptions about generic dispatch optimization.

# Resource lifetime without a second lifecycle engine

There are three different events: assessment has finished, the last runtime owner
has released the allocation, and the allocator/kernel has reclaimed underlying
resources. The first does not guarantee either of the others or an RSS decrease.

My initial preference is lexical ownership and RAII, not per-map Done/Gone events:

- Receiver maps die after their last comparator/policy use unless an explicit
  selected consumer requests continued access. Do not acquire a fact and then
  invalidate its promised borrowed view before that consumer runs.
- Donor maps can be shared within a bounded live joined group. Whether retaining
  them across lanes beats re-querying is an explicit cost/lifetime choice, not a
  reason to put them in the successful cross-call metadata cache.
- A capacity reservation follows the owning allocation, including shared owners;
  dropping the final owner returns that reservation. Releasing a fact slot while
  an `Arc` still owns the vector must not release its budget prematurely.
- Keep full maps out of long-lived prepared frontier results when no remaining
  consumer needs them. Retain a compact assessment/result if that is sufficient;
  a future effect may require fresh binding, not a stored historical proof.

Global active-byte/descriptor limits require some enforcement cost. Prefer bounded
reservation/release per allocation or acquisition, not atomics per extent or a
second object registry. Rich allocation/deallocation event streams should be
optional diagnostics. Existing source counters already have costs; extra tracking
must justify itself. No new lifecycle protocol is accepted merely by naming it.

# Performance expectations at several levels

These are properties to test, not measured speed claims:

| Level | Expected discipline and discriminating evidence |
| --- | --- |
| Feature absent | No extent storage fields, backend dependency or map-budget work on default paths; inspect representative layouts/builds. |
| Feature compiled, stat selected | Zero map opens/ioctls/allocations; check layout growth, branches and demand dispatch, not only syscall counts. |
| One pair | Reject known size mismatch before mapping; bounded pagination, no count-then-fetch prerequisite, interval merge linear in returned records. Kernel sharing/backreference work is not captured by that userspace complexity. |
| Wide directory | Do not retain all maps through whole-batch preparation unnecessarily; bound aggregate active capacity, not just each file's vector. Preserve the existing error/effect boundary. |
| Source to many | Reuse donor acquisition where the live scope permits; charge physical acquisitions once and comparisons per receiver. Include reference-counting, contention and retained-capacity costs. |
| Parallel frontier | Bound active plus completed-but-unconsumed storage; do not wait for map permits while holding resources peers need to complete. Budget refusal must remain visible. |
| Whole operation | Compare useful answer coverage, wall time, churn and preparation/revalidation cost separately. Small primitive wins do not establish whole-command improvement. |

The [frontier](/tree/compare/src/frontier.rs) already owns completion-driven work;
map acquisition runs within it. A new resource semaphore or nested job system is
not automatically an improvement. Keep detailed diagnostics separate from timing
controls and preserve the existing cheap stat baseline. Compressed/inline mapping
exclusions may dominate useful coverage regardless of implementation speed.

# Simpler correctness fixtures first

Accept the human's sudo-backed setup direction. **A new capability-installed
helper is not necessary for this delivery.** The existing loop rig still offers
isolation and independent mount policies, but that does not make loop images a
prerequisite for FIEMAP or snapshot checks.

On an explicitly granted, freshly owned Btrfs scratch parent, create small test
subvolumes, a snapshot relationship, independent copies and controlled rewrites.
Use sudo only where setup/cleanup actually needs it; keep ordinary test execution
unprivileged where practical. No arbitrary host tree becomes a fixture because
sudo is available. Root selection and narrowly scoped cleanup remain deliberate.

Subvolume/directory compression properties can select future-write policy; they
must not be confused with fully independent per-subvolume mount options or with
the representation of already-written extents. Establish policy before payload
writes, choose suitable data, synchronize as required and verify actual returned
extent flags. Snapshotting does not recompress inherited extents. Keep loop-based
tests for cases genuinely needing independent mounts/filesystems rather than
rebuilding that infrastructure for every relation fixture.

# What I want to compare later

The important comparison is not which author recommends the smallest patch:

- Does the proposal preserve typed fact context and demand masking while making
  scope, unsupported results and lifetime honest?
- What changes in the normal stat path, per-entry layout and source-to-many path?
- Is shared assessment reducing actual duplication or creating a competing
  execution abstraction?
- Can maps retire naturally without losing promised facts or adding ubiquitous
  tracking overhead?
- Does the first implemented check answer the named snapshot question, and can
  its fixtures demonstrate that without unnecessary privileged infrastructure?

My proposed next slice is codesign within the current architecture: typed extent
facts, a finite expensive-fact stage, pure backing comparison and read-only
integration, backed by small owned subvolume fixtures. Exact public signatures,
feature layout and reuse/retirement granularity remain choices for the later
comparison. No broad rebase, new privileged helper or stronger refresh default
is selected by this brief.
