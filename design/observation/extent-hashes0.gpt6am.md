---
type: DesignRecommendation
title: Fast fingerprints of normalized extent layouts
description: Ranked Rust hash choices, canonical layout encoding, probabilistic equality and a discriminating measurement plan for held FIEMAP fingerprints.
resource: /design/observation/extent-hashes0.gpt6am.md
status: proposed
generated: { by: "model:openai/gpt-6-astra#medium", at: "2026-11-03" }
sources:
  - resource: "opencode://ses_e609725baffeRHqe6T62W3If8L"
    title: Commissioned independent hash recommendation; inspected local crate sources and existing layout designs, without implementation or benchmark runs
  - resource: /design/observation/fact-execution0.gpt6am.md
    title: Typed acquisition, donor reuse and compiled-out versus enabled-unused costs
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Normalized corresponding-address comparison and representation limits; earlier scope and SHARED restrictions are not adopted wholesale
  - resource: "file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md"
    title: Human hash-and-hold direction and reported Ryzen 5800X experiment context
  - resource: "https://docs.rs/crate/xxhash-rust/0.8.19/source/"
    title: Locally inspected registry package README, Cargo.toml, src/xxh3.rs and src/xxh64.rs
  - resource: "https://docs.rs/crate/rapidhash/4.5.1/source/"
    title: Locally inspected registry README, manifest, v3 streaming implementation and seed API declarations
  - resource: "https://docs.rs/crate/blake3/1.8.7/source/"
    title: Locally inspected registry README and Cargo.toml for cryptographic contrast and integration cost
verification:
  method: Read-only source inspection and Markdown/OKF checker
  scope: Design recommendation; no new performance measurements, compilation of candidate APIs or filesystem experiments
---

# Recommendation

**Use XXH3-128, seed 0, as the default held layout fingerprint.** It buys a
16-byte result, true incremental input, an optimized tiny-input path and a
standard algorithm independent of Rust's object hashing. Offer both direct-verified
and explicitly probabilistic layout comparison. Hashing is a useful next capability,
not something that must wait for an unrelated execution redesign.

The ranked **very-fast shortlist is XXH3-128, rapidhash V3-64, and XXH64**.
Rapidhash is the portable scalar challenger, especially for tiny maps; XXH64 is
the simple smaller-state baseline/fallback. BLAKE3-256 is the additional
cryptographic choice when chosen-input resistance matters. This ranking weighs
width and integration fit, **not measured speed on this workload**. No trustworthy
extent-count distribution or head-to-head timing is available here.

## Concrete choices and APIs

Versions below are source snapshots present in the local Cargo registry, not a
claim to have checked the latest release. Paths were inspected under
`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/` after archive discovery.

| Rank / algorithm | Rust API and width | Stable mode | Expected fit and costs to test |
| --- | --- | --- | --- |
| **1. XXH3-128** | `xxhash-rust` 0.8.19, feature `xxh3`; `xxh3::xxh3_128_with_seed(bytes, 0) -> u128`; incremental `xxh3::Xxh3::with_seed(0)`, `update(&[u8])`, **`digest128()`** | Named XXH3-128 algorithm, explicit zero seed, default algorithm secret; serialize `u128::to_le_bytes()`. Do not use `Hasher::finish()`, which returns only 64 bits. | One-shot avoids streaming-state setup on small maps. SIMD is attractive for fragmented maps; streaming state and its buffers are substantially larger than the retained 16-byte result. Best overall risk/footprint compromise. |
| **2. rapidhash V3-64** | `rapidhash` 4.5.1; `v3::rapidhash_v3_seeded(bytes, &secrets) -> u64`; `v3::RapidStreamHasherV3::new(&secrets)`, `write(&[u8])`, `finish()` | Freeze `v3::RapidSecrets::seed_cpp(0)`, V3 variant and output LE. Use the **portable V3** API, not `fast::RapidHasher`, `quality::RapidHasher` or randomized map builders. | Strong scalar candidate for empty/few-record batches and portable builds. True chunk-independent stream exists in this version; source explicitly says it is slower than bulk and copies chunks up to its 112-byte processing scale. 64-bit risk is the important tradeoff. |
| **3. XXH64** | `xxhash-rust` 0.8.19, feature `xxh64`; `xxh64::xxh64(bytes, 0) -> u64`; `xxh64::Xxh64::new(0)`, `update`, `digest` | Standard XXH64, zero seed, LE output | Straightforward scalar implementation, compact streaming state and no SIMD selection. Useful control/fallback, not the presumptive throughput winner over XXH3. Tiny stream setup may matter more than bulk speed. |
| Security alternative: **BLAKE3-256** | `blake3` 1.8.7; `blake3::hash(bytes)`; `blake3::Hasher::new()`, `update`, `finalize`; retain all 32 `as_bytes()` bytes | Standard unkeyed BLAKE3, domain prefix below; no random seed | Fast cryptographic bulk hashing with true streaming, but expect higher tiny-map cost and more state/build machinery. Its security advantage, rather than vendor bulk speed, justifies choosing it here. |

All four support byte streams without allocating the entire map. None requires
hashing each extent separately and combining digests; that would define a different,
unreviewed hash scheme. All comparisons must include algorithm/profile identity.

### Hardware, dependencies and version discipline

- **xxhash-rust:** no normal dependencies or build script in the inspected manifest;
  all algorithm features default off. Rust implementation includes unsafe/intrinsic
  paths. XXH3 SIMD selection is **compile-time**, not runtime dispatch: ordinary
  x86_64 gets SSE2; AVX2 requires appropriate target flags. The reported Ryzen 5800X
  is an AVX2 target, but a native-built binary is not a portable distribution artifact.
  Scalar fallback exists for other targets. The manifest does not declare an MSRV;
  verify the project's chosen compiler rather than inventing one.
- **rapidhash:** declared MSRV 1.71.0, no vector or AES requirement; integer folded
  multiplication suits 64-bit targets. Disable defaults for the fixed portable API
  if std/random map facilities are unnecessary. `unsafe` and `nightly` are optional
  accelerations, not requirements. The README promises portable output stability,
  but also reserves major bumps for output changes: retain vectors and explicitly
  review major upgrades. Do not confuse V3 with micro/nano or the in-memory flavors.
- **BLAKE3:** x86 runtime CPU detection, portable fallback and optional SIMD;
  `rayon` is optional and unnecessary inside each small map when files already run
  in parallel. The inspected release uses edition 2024 (compiler floor at least
  1.85; full dependency MSRV not established here), a `cc` build dependency and
  architecture-specific assembly/intrinsics. `pure` changes build/acceleration
  choices, not the digest. It costs more integration surface than xxhash-rust.

Use the project's lockfile for repeatable builds and algorithm-specific golden
vectors to protect the fingerprint contract. A crate version alone is not the
format version. Keep canonical-input version, semantic profile, algorithm revision,
seed/secret convention and output width explicit in the fingerprint descriptor.
Check one-shot/stream equality across arbitrary chunk boundaries and builds.
Upstream speed claims in the READMEs are vendor evidence, not measured results here.

## Canonical layout bytes: a compact hypothesis

Define one candidate `layout-linear-v1` profile for supported ordinary linear
mappings. It describes **backing addresses at corresponding logical offsets**,
not file contents or clone history. A concrete unambiguous stream is:

```text
ASCII "diff-dirs.layout\0"
encoding_version: u16 LE = 1
semantic_profile: u16 LE = 1       # layout-linear-v1
EOF: u64 LE
zero or more records:
  0x01 | logical_start:u64 LE | length:u64 LE | physical_start:u64 LE  # data
  0x02 | logical_start:u64 LE | length:u64 LE                          # hole
0x00 | normalized_record_count:u64 LE
```

This is 29 header bytes, 25 bytes per data interval, 17 per hole and a 9-byte
trailer: empty input is 38 bytes, a one-extent file 63 bytes. Thus even an
“empty file” hashes metadata, and a header accidentally bloated with strings or
object IDs can change the tiny-input cost regime. Counts go at the end so the
normalizer can emit immediately. Do not encode algorithm identity into every
record; the result descriptor owns it.

Validate monotonically ordered complete coverage and checked address arithmetic;
clip mappings to `[0, EOF)`, emit implicit gaps as holes, and coalesce adjacent
data intervals exactly when logical and physical continuations both match.
Coalesce holes too. Carry **one pending normalized interval across FIEMAP page
boundaries**; flushing at each page would produce false mismatches. Unsupported
compressed, inline, unwritten, unknown/delalloc or otherwise non-linear records
make this profile unavailable, not an empty/partial fingerprint. Reject unknown
semantic flags unless the profile deliberately classifies them. Treat LAST as
pagination information and SHARED as incidental: neither belongs in these bytes.
SHARED changes when another clone appears and does not identify this counterpart.
Raw structs, reserved fields, padding and native-endian `Hash` are excluded.

Store the digest alongside its **live filesystem address-domain binding** and
observation validity/binding evidence. Check the domain exactly before comparing;
it need not be probabilistically folded into the digest. Cross-subvolume Btrfs
snapshots can share that domain; their different `(subvolume, inode)` identities
must not make equal layouts hash differently. Conversely a filesystem UUID alone
does not distinguish cloned images mounted independently. Serialized digest bytes
can remain deterministic while their old live-domain/stability evidence expires:
cross-process reuse needs re-established binding, not trust in a saved mount ID.
File identity, path, observation time and stability checks belong in the evidence
envelope, not the normalized layout payload.

The [earlier relation design](/design/comparison/reflink0.gpt6a.md) supplies the
corresponding-address and hole semantics. This proposal deliberately goes beyond
its initial same-subvolume restriction and does not inherit its auxiliary SHARED
requirement. Map equality is not byte hashing: independently allocated equal bytes
can have unequal fingerprints. A mismatch establishes layout difference only
under equal profiles/valid observations; it does **not** establish content inequality.

## Two legitimate comparator contracts

**A. Filter plus direct verification.** Different fingerprints reject normalized
layout equality. Equal fingerprints select a direct normalized interval comparison;
only that comparison yields a verified relation under the observation's stability
conditions. Keep/replay donor intervals for candidate matches, or reacquire both
sides with a renewed stability contract. A hash alone cannot supply the direct
verification. In an already-shared snapshot population almost everything may
match, so the filter can add work rather than save it; its held grouping/reuse value
must be measured separately.

**B. Explicit probabilistic layout equality.** A named comparator such as
`layout-linear-v1/xxh3-128-seed0/probabilistic` accepts equal fingerprints and
matching exact domain/profile qualifications without interval replay. This is a
useful opt-in policy: retain one compact donor digest, compare N receivers cheaply,
and drop full maps. Report its relation as probabilistic layout equality, including
algorithm/width and observation assumptions. It can drive a selected retention
policy if the user accepts its risk; noncryptographic status alone is not a veto.

For uniform independent b-bit outputs on unequal inputs, Q actual candidate
comparisons have accidental collision risk approximately `Q / 2^b`; an inventory
of n distinct layouts has any-pair risk approximately `n(n-1) / 2^(b+1)` when small.
These are modeling assumptions, not cryptographic guarantees about structured
FIEMAP addresses or adversarial inputs:

| Scale | 64 bits | 128 bits |
| --- | --- | --- |
| One unequal pair | 5.42e-20 | 2.94e-39 |
| One donor against 1 million unequal receivers | 5.42e-14 | 2.94e-33 |
| 1 million distinct layouts, any colliding pair | 2.71e-8 | 1.47e-27 |
| 1 billion distinct layouts, any colliding pair | about 2.67% | 1.47e-21 |

Repeated comparison of the same pair is not a new independent trial. Duplicated
layouts are legitimate equalities, not collisions. Size/EOF gating can reduce Q,
but is not an excuse to quote per-pair risk for an all-inventory grouping operation.
The additional eight digest bytes of XXH3-128 cost about 8 MB per million files
over a 64-bit choice before envelope/alignment costs; often worth the margin.

Public fixed seeds on noncryptographic hashes do not provide chosen-input security.
The rapidhash README explicitly discusses constructible collisions when secrets
are known. Filesystem allocation limits what an attacker can choose, but do not
assume those limits make the hash collision-resistant. For hostile input use direct
verification, or BLAKE3-256 probabilistic equality (generic collision security about
128 bits). A secret process-local rapid seed is a separate, nonpersistent mode;
all participants must share it, caches must be scoped to it, and it is still not
a cryptographic promise. Two 64-bit seeds are not automatically a sound independent
128-bit construction; prefer the actual XXH3-128 API.

## Streaming, reuse and the small measurement plan

Normalize during acquisition, with one pending interval and a bounded encoding
buffer. A small stack buffer can collect the common empty/one/few-record cases
for one-shot hashing; on overflow feed its entire prefix once to the streaming
hasher, then append future batches. The result must be identical whichever route
was taken. Choose the threshold by measurement, not by assuming the ioctl page
size is the best hash chunk. Retain the digest, not per-file hasher state. Each
active reader needs its own state; bounded worker count controls that memory.

The [fact design](/design/observation/fact-execution0.gpt6am.md) explains the
acquisition and shared-donor seam: request this fact only for selected consumers,
reuse a valid donor observation across receivers, and preserve feature-disabled
and enabled-with-stat **zero hash acquisition**. This extends the
[JW hash-and-hold direction](file:///home/rektide/src/jj-waltz/design/coordinated-refill/dedupe-braindump0.glm53m.md)
without treating its dedupe timings as hash timings or dedupe as read-only.

Proposed discriminating measurements, **not run here**:

1. **Canonical equivalence first:** split/coalesced and differently paginated maps
   produce identical bytes/digests; varying SHARED or allocations beyond EOF does
   not change them; holes, address shifts, EOF and semantic-profile changes do.
   Unsupported maps produce no digest. Check one-shot versus 1-byte, record-sized
   and batched streaming updates against golden vectors.
2. **CPU-only matrix:** synthetic normalized maps with 0, 1, 2, 8, 64 and 4096
   intervals, contiguous versus sparse, realistic aligned physical addresses and
   one-field differences. Compare all four algorithms, direct interval comparison,
   encoding-only, and encoding+hashing. Include init/finalize, stack-buffer switching,
   per-record versus 256-byte/4-KiB batching, and fresh versus reused state.
3. **Fan-out and working set:** donor reused for N = 1, 8, 64; all-match,
   mostly-mismatch and grouped-inventory cases. Measure ns/file, cycles/encoded byte,
   allocations, peak active-state bytes, retained bytes and cache behavior. Include
   many tiny maps beyond cache and bounded parallel readers, not only hot bulk input.
4. **Build and acquisition separation:** portable x86_64 versus AVX2/native on the
   5800X, recording compiler/options and library versions. Later time actual FIEMAP
   acquisition separately from normalization/hash and comparator work using opt-in
   diagnostics. Include disabled and stat-selected controls. Collect a real extent
   histogram before weighting a headline result; unsupported compressed/inline maps
   and observation invalidation may dominate useful yield.

Adopt XXH3-128 provisionally; switch to rapid V3-64 only if measured tiny-map or
memory savings justify the explicit 64-bit risk budget. Keep XXH64 as the low-complexity
baseline and BLAKE3-256 as the chosen-input-resistant alternative. No additional
hash zoo or filesystem experiment is needed to make that first forward choice.
