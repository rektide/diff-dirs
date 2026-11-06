---
type: DesignNote
title: Fail-fast samples for extent and file comparisons
description: Early extent and file samples as inexpensive rejection stages before a complete comparison, with their distinct meanings and open design questions.
resource: /design/comparison/fail-fast0.gpt61t.md
status: proposed
generated: { by: "model:openai/gpt-6.1-terra#high", at: 2026-11-06 }
sources:
  - resource: "opencode://ses_e503d5d5affenySuP15xdDM1ky"
    title: Human proposes sampling an early part of extents and files to fail fast before comparing the remainder
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Proposed conservative pairwise Btrfs FIEMAP sharing proof and its lifetime and encoding limits
  - resource: /design/comparison/dedupe-fiemap0-syn0.glm53max.md
    title: Comparison of sharing observation, stat baselines and separately authorized dedupe effects
  - resource: /design/observation/equality-checks-pitch0.gpt6ax.md
    title: Human-corrected direction for application-selected checks and transient normalized-layout hashes
  - resource: /design/observation/extent-hashes0.gpt6am.md
    title: Extent-range hashing profiles and direct verification
  - resource: /design/performance/opportunity-also.md
    title: Existing optional Btrfs checksum research and accepted size-plus-mtime baseline
verification:
  scope: Idea and related-document review only; no implementation, new kernel verification or measurement
---

# Fail-fast comparison samples

The new idea is to check a small early part first: many unequal candidates may
fail cheaply, so a full comparison is only needed for those that pass. This is
an opportunity to investigate, not a replacement for the existing size-plus-mtime
default or a claim of measured savings. In the original phrasing, hashing the rest
was associated with a sample failing; the useful fail-fast interpretation is the
opposite: **stop on a decisive mismatch; continue when the sample matches**.

## Extent-oriented sampling

The current [equality-checks pitch](../observation/equality-checks-pitch0.gpt6ax.md)
already proposes cheap preliminary checks, demand-driven FIEMAP and transient
normalized-layout hashes shared across counterparts. This note adds an earlier,
partial-layout filtering stage to investigate within that application-selected
composition; it does not select a mutation-oriented scope.

Explore sampling an initial portion or a bounded selection of a file's extent
information, instead of immediately acquiring and comparing its whole extent map.
The selection could be an early logical range, the first few extent records, or
another explicit heuristic. Also consider samples of data or filesystem
checksums *within* extents; these are different evidence from FIEMAP's mapping
records, not interchangeable meanings of “hash an extent.” Choose and measure
sample size and selection rather than assuming the prefix is representative.

For the proposed **full corresponding-sharing** predicate, a validated sample
that establishes different backing or hole layout can reject full satisfaction;
a matching sample is only a candidate and must be followed by complete coverage
and the independent privacy, metadata and lifetime checks. Different backing
does **not** reject logical byte equality. Extent segmentation can differ even
when corresponding backing agrees: compare normalized logical ranges, not raw
record counts or a naive prefix hash. Unsupported, incomplete or unstable
observations are unknown, not matches or sound mismatches. Compressed and inline
data need the restrictions in the [FIEMAP proposal](reflink0.gpt6a.md#conservative-initial-btrfs-profile).

The historical [FIEMAP/dedupe synthesis](dedupe-fiemap0-syn0.glm53max.md)
proposes bounded maps, but its deduplication direction was a misunderstanding;
there is no intent to perform deduplication. Sampling is a possible refinement
to comparison, not an implemented proof.
The [checksum inquiry](../performance/opportunity-also.md#btrfs-checksums-and-change-tokens)
is a separate possible data-evidence source, with important compressed and
inline coverage gaps. Checksum disagreement is not automatically a byte-content
mismatch when representations differ.

## File-content prefix

For an explicitly selected logical-content comparison, read and hash an initial
bounded byte range from each file. A different digest for identical logical
ranges conclusively rules out equal bytes; a matching digest does not prove the
sample bytes equal because hashes can collide, and does not say anything about
the rest. Only on a match proceed to the remainder and the chosen full-equality
method. Define whether that method is a whole-file digest with an explicit
collision model or exact byte comparison; do not call a digest match exact proof.
Reuse the already-read prefix where practical rather than rereading it blindly.

Size, empty and short files, sparse ranges, I/O failures, concurrent writes,
stable object/path identity, and the sample-versus-full observation lifetime
need explicit semantics. A sample may miss suffix-only changes; a full follow-up
must catch them. File prefixes are workload-sensitive and can be a poor filter
for common headers or late edits. Reading content also changes permissions,
I/O and latency relative to metadata-only comparison.

## Evaluation and open choices

- Specify the predicate, evidence and Equal/Different/Unknown outcomes before
  choosing a hash, sample or fallback. A sampling mismatch is only decisive for
  the specific predicate and representation it actually addresses.
- Measure end-to-end cost, not just hashing: file opens, FIEMAP calls/pages and
  SYNC writeback, data bytes read, memory and latency, plus fraction rejected and
  fraction needing full follow-up. Compare against the appropriate full check
  and the existing stat baseline without equating their different guarantees.
- Include equal files, early and late changes, same headers, small and empty
  files, fragmentation, reflinks, independent equal copies, holes, compressed and
  inline extents, and unsupported/error cases. Use an independent byte oracle and
  verified topology where relevant; avoid mutating fixtures between controls.
- Decide whether early checking is worthwhile at realistic mismatch rates and
  sample sizes, how donor observations are reused across receivers, and whether
  cache and continuation boundaries retain valid evidence. A negative performance
  result is useful; no implementation or default change is selected here.
