---
type: ToolGuide
title: Production comparison benchmarks
description: Criterion production kernels and warm-file observations, verified profile replay, strict native comparison matrices and coverage-gated reporting.
resource: /perf/comparison/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#xhigh", at: "2026-11-06" }
updated: { by: "model:openai/gpt-6.2-sol#xhigh", at: "2026-11-28" }
sources:
  - resource: "opencode://ses_dde5907f3ffeNK4ZRxkVESSO8L"
    title: Verified serial and width-four trace contents, balanced observer controls and separate locally installed commands
  - resource: "opencode://ses_dde632ec0ffeZ8JQ0Fw5sZ2M7o"
    title: Implemented opt-in localhost Tracy capture and verified worker zones on the wide replay
  - resource: "opencode://ses_dde6e0ec2ffeLLlO6DuVwZhv08"
    title: Implemented verified replay and exercised the shared exact-name and wide enumerated cases
  - resource: "opencode://ses_dde77f5e1ffeUP84YJIVaQGO7T"
    title: Tested the named Criterion reference loop and release-derived Linux perf captures
  - resource: "opencode://ses_e4f756365ffezqRQBSV8YBoKjQ"
    title: Independent review corrections for Criterion case truth, layout binding certification and retained reports
  - resource: "opencode://ses_e4fb24f5fffesL3DEo58vuBJx4"
    title: Fresh Sol xhigh implements Criterion, native production adapters, strict matrices, archived builds and bounded acceptance
  - resource: /design/performance/comparison-bench0.gpt6ah.md
    title: Parent-approved implementation design
  - resource: /tree/inspect/comparison.md
    title: Accepted production recipe, backend, reuse and counter contracts
  - resource: /perf/fixture/README.md
    title: Reused deterministic generator and independent logical/layout references
  - resource: /perf/runner/src/execution.rs
    title: Shared Workload, mirrored chronology, single-control observations and retained process artifacts
verification:
  method: Focused real-file oracle/reuse/failure regressions, workspace package checks, Criterion smoke and bounded native campaigns
  scope: See the implementation receipt for actual executed checks, measurements and exclusions; no cold-cache or arbitrary performance guarantee
---

# Production comparison benchmarks

Development-only `diff-dirs-perf-comparison` is a normal root-workspace package.
It measures the **real core**, never a benchmark-owned fast comparator. It does
not synchronize, deduplicate, mutate, repair or prune fixtures. The
[fixture tool](../fixture/README.md) remains the only generator.

## Build and quick sample

```sh
cargo build --locked --release -p diff-dirs-perf-fixture -p diff-dirs-perf-comparison
target/release/diff-dirs-perf-comparison sample /chosen/reflink/fixture-EXISTING --recipe content-sampled-16k --inspection enumerated --destinations d0,d1
target/release/diff-dirs-perf-comparison sample /chosen/reflink/fixture-EXISTING --recipe layout-full --inspection declared --destinations d0,d1 --supported-layout
```

Every standalone sample verifies the immutable Ready fixture exactly before and
after. Layout samples also acquire independent full raw maps before/after; all
reference work is outside `api_ns`. A failed predicate validation emits its
observation before returning nonzero. Earlier I/O/binding failures retain their
original process error rather than manufacturing an Equal row.

Recipe aliases:

| Family | Aliases |
| --- | --- |
| Metadata heuristic | `stat` / `stat-size-mtime`, `stat-size`, `stat-mode` (size+mtime+mode) |
| Logical bytes | `content-full`, `content-sampled-16k`, `content-sampled-32k`, `content-exact` |
| Normalized layout | `layout-full`, `layout-sampled-16k`, `layout-sampled-32k`, `layout-direct` |

Rows carry the full production semantic identity and its SHA-256, selected
descriptor, guarantee, run/fixture/plan/selection identities and actual outcomes.
Hash methods are XXH64 seed-zero prefix → complete XXH3-128 seed-zero; a matching
sample always follows through to complete evidence. Layout is the checked live
Btrfs linear/SYNC profile, not a byte-equality proxy. Exact/direct controls retain
their different collision guarantees. Stat is a weaker predicate, not fast
content equality.

`sample --run FILE` accepts a strict descriptor, exclusive with shortcut flags:

```json
{
  "recipe": {"stat":"size-mtime-mode","layout":{"method":"sampled","bytes":8192},"content":{"method":"full"}},
  "inspection":"declared", "directory":"", "destination_ids":["d0","d1"],
  "source_mode":"joined", "coverage":{"kind":"union"}, "threads":0,
  "max_outcomes":100000, "max_outcome_bytes":33554432
}
```

`stat`, `layout` and `content` may be `null`, but not all three. `method` is
`full`, `sampled` with nonzero arbitrary `bytes`, or `exact` (direct for layout).
Compounds select the explicit conjunction in fixed stat → layout → content order.
Unknown fields/aliases, bad bounds and unsafe/duplicate coordinates are errors.

## Actual measured scopes

- `immediate`: `inspect_group` on `--directory` (root by default), without
  recursion. The directory must be a real paired route for selected destinations.
- `enumerated`: `Coordinated` with a contextual staged policy and
  `RecipeComparator`, through exhaustion and final postorder reductions. It is
  **not** the StatKey-only `TargetPolicy::full` compatibility adapter.
- `declared`: prebuilt per-lane exact canonical-union names through
  `inspect_declared_group`, including added/removed/renamed coordinates. Core
  route validation/lookups remain timed; plan/reference/declaration construction
  does not. No source or target directory listing supplies hints.

All scopes create fresh source sessions. `--separate-sessions` or a matrix
control's `source_mode: "separate-sessions"` performs N independent runs rather
than a joined source-to-many run. This isolates source reuse from algorithm
changes; it is not target concurrency. `threads: 0` is serial; positive values
select existing within-group execution in a caller-created Rayon pool. Pool
creation is untimed. Inter-group traversal remains serial.

The API timer covers fresh session/runtime binding, actual production acquisition
(including requested FIEMAP SYNC), exhaustion/reductions and bounded compact
outcome allocation/consumption. Parsing, pool, fixture/oracle preparation, warming,
validation, JSON/hash serialization and fixture verification are excluded.
`declaration_setup_ns` and declaration payload capacity are reported separately.
Compact outcomes retain true shape, actual NotAssessed/unsupported/unresolved
codes, selected status and opaque structural-root coverage. Opaque subtrees are
not expanded into invented leaf results.

Declared directory/structural coordinates are genuinely **NotAssessed**. A
target-only coordinate has source **NotRequested**, not fabricated absence.
Only desired compatible leaves are compared. Selected installation/ownership data
merely satisfy core's declaration legality table; no executor receives it.
Desired/owned manifest identities are SHA-256 bindings of the actual canonical
coordinates/kinds, stable reference IDs, run configuration and source-plan/Ready
bindings, not placeholder digests. Both identities are retained in observations.
Consequently different inspection scopes are never paired.

Coverage choices are `{"kind":"union"}`, sorted explicit sparse
`{"kind":"paths","paths":["actual/generated/path"]}`, and
`{"kind":"supported-layout"}`. The last selects the fixed intersection of
independently fully supported regular-file paths across all selected lanes.
Enumeration still visits ordinary paired directories and records omitted entries;
exact declarations contain only selected coordinates and required ancestors.
Narrower coverage has a different identity and cannot silently represent a full walk.

## Seeded substantial fixtures and matrices

The shipped [scaling spec](specs/scaling-1701.json) has 256 source files, 64
directories, 8 literal links, exact depth 16, 32 MiB source ceilings and eight
homogeneous destinations: four early, four middle and four late edits each,
with most coordinates equal. Independent destination selection remains seeded.
The [mixed spec](specs/mixed-1701.json) uses the same source recipe and separate
clean / 100 / 1,000 / 4,000 basis-point profiles. Low rates may round to zero in
general; there is no hidden minimum. These are bounded examples, not substitutes
for the generator's 20,000/100,000-file presets.

```sh
target/release/diff-dirs-perf-fixture plan --spec perf/comparison/specs/scaling-1701.json --output /chosen/reflink/scaling-plan-NEW.json
target/release/diff-dirs-perf-fixture materialize --plan /chosen/reflink/scaling-plan-NEW.json --root /chosen/reflink/scaling-NEW
target/release/diff-dirs-perf-fixture plan --spec perf/comparison/specs/mixed-1701.json --output /chosen/reflink/mixed-plan-NEW.json
target/release/diff-dirs-perf-fixture materialize --plan /chosen/reflink/mixed-plan-NEW.json --root /chosen/reflink/mixed-NEW
```

Reflinks are required; no ordinary-copy fallback. All output roots/plans must be
new with an existing parent. Realization records supply applied/skipped mutations,
bytes, modes/mtimes, inode privacy and independent exact content/link references.
No source mutation or per-candidate fixture recreation occurs.

| Matrix | Fixture / purpose |
| --- | --- |
| [content](matrices/content.json) | Homogeneous N=1/2/8, full/sample16/sample32/exact, joined versus separate, enumeration and exact names |
| [layout](matrices/layout.json) | Same homogeneous fixture; unsupported-inclusive cost plus fully supported N=1/2/8 cohorts, direct/full/sampled |
| [work](matrices/work.json) | Diagnostic build, actual content/layout work and source reuse; never timing ratios |
| [mixed](matrices/mixed.json) | Heterogeneous four-destination demonstration plus isolated stat baselines; not an N-scaling claim |

Finite strict matrix cells select explicit IDs, scope, coverage, threads, bounds,
baseline and typed controls. Aliases resolve before canonical matrix/run identity.
Homogeneous cells reject different requested mutation profiles/quotas. This fixes
strata, not identical changed paths; per-destination streams deliberately differ.
Unsupported layout support may vary with N, so selected cohort identities and
denominators accompany every cell.

## Immutable builds and native campaigns

First commit the complete tool/core stage. `REV` is a full immutable git commit
ID containing this package, **not** a jj change ID or moving bookmark:

```sh
target/release/diff-dirs-perf-comparison build . "$REV" .test-agent/comparison-build-TIMING --measurement timing
target/release/diff-dirs-perf-comparison build . "$REV" .test-agent/comparison-build-DIAGNOSTIC --measurement diagnostic
target/release/diff-dirs-perf-comparison campaign /chosen/reflink/scaling-EXISTING .test-agent/comparison-content-NEW --build .test-agent/comparison-build-TIMING --matrix perf/comparison/matrices/content.json --blocks 8 --seed 1701
target/release/diff-dirs-perf-comparison campaign /chosen/reflink/scaling-EXISTING .test-agent/comparison-layout-NEW --build .test-agent/comparison-build-TIMING --matrix perf/comparison/matrices/layout.json --blocks 8 --seed 1701
target/release/diff-dirs-perf-comparison campaign /chosen/reflink/scaling-EXISTING .test-agent/comparison-work-NEW --build .test-agent/comparison-build-DIAGNOSTIC --matrix perf/comparison/matrices/work.json --blocks 2 --seed 1701
target/release/diff-dirs-perf-comparison report .test-agent/comparison-content-NEW
```

`build` archives the entire committed repository, hashes all archive-relative
inputs (including instrument/fixture/runner), runs the normal workspace build
with **`--locked`**, and verifies unchanged source/lock afterward. It retains
archive, actual lock/dependency graph, compiler/Cargo identities, selected
features/profile, relevant flags, commands, binary hash and build stdout/stderr.
It never synthesizes another workspace. Pre-instrument revisions are unsupported.
The current CLI compares algorithms within one exact artifact; automatic
cross-revision pairing is deliberately not supplied.

Each multi-control cell reuses the runner's unchanged seeded mirrored scheduler
(positive even blocks, at least two controls), Workload, artifact preservation,
process-group timeout, chronological flushed attempt records and `wait4`
wall/CPU/peak-RSS evidence. One-control stat cells use the shared `single`
entrypoint, positive repeats and **no artificial twin or ratios**. Native child
processes inherit the parent's cooperative-lock protocol; standalone samples,
fixture materialization, builds and Criterion take that same host lock.
The lock excludes only cooperating tools, not unrelated host load.

Stop builds/tests before timed campaigns. Do not drop global caches, remount or
evict pages. `preverified` means exact preparation reads before every attempt:
it warms inputs without certifying residency. `--regime warm-repeat` adds one
identical untimed operation, still using a fresh measured core session.
Neither regime is cold cache or guaranteed hot cache.

Output contains immutable matrix/build/fixture/host bindings in `manifest.json`,
one subdirectory per cell with runner `campaign.json`, every scheduled attempt in
`samples.jsonl`, raw child stdout/stderr/process JSON, separate parent/child raw
pre/post layout inventories, and a completed summary. Malformed/nonzero children
remain failed rows; a process failure still receives the independent postcheck.
Detected byte/inode/metadata/layout changes poison the fixture: later slots
record errors **without launching children**. No repair/reflink reset is attempted.
Missing completion or incomplete chronology is an error, not a successful prefix.

Report regeneration binds the typed root manifest/completion, canonical matrix and
resolved cells to each cell's controls, measurement, regime, Ready/plan identities,
resources, seed and exact regenerated single/mirrored schedule. Success is derived
from actual attempt outcomes and final checks; contradictory saved success flags
are errors. It checks preserved executable hashes, original one-row child stdout,
process/run records and the shared live observation identity/coordinate contract.

For layout, reports reconstruct selection/declaration identities from the bound
realization, then independently reassess parent/child raw pre/post maps, initial
starts and metadata/layout predicates. Duplicated certificate booleans alone cannot
admit a ratio. Missing or inconsistent raw evidence is an error, not repaired data.
Reports do **not** read the current fixture or pretend to reconstruct historical
logical bytes/link targets from metadata: those verdicts remain bound to their
original independently validated child records. Keep raw evidence and preserved
artifacts when moving a campaign; a summary-only copy is not a certified report.

## Oracles, ratios and honest quantities

All selected coordinates are checked, not just aggregate changed counts. The
fixture's independent exact byte/stat/link oracle is selected per recipe. Layout
uses its independent raw FIEMAP interval reference, with self-support checks in
production's source-first stage order. A sampled supported early difference may
terminate before an unsupported suffix; full-map/hash acquisition may instead be
unsupported. Those are distinct coverage outcomes, never fabricated equality.

Only identical predicate/coverage/scope/regime/N/resources/fixture timing cells
produce paired ratios. Exact versus probabilistic guarantees remain visible.
All selected layout objects must have supported full **stable** independent maps;
uncertified/unsupported-inclusive cells retain costs and denominators but no
equivalent-work ranking. Diagnostic rows never enter timing ratios. Report checks
raw chronology and observation/run/pairing identities before recomputing pairs.
These are descriptive matched-block spreads, not significance or a speedup promise.

Diagnostic builds expose the production `diff-dirs.phases-v2` classes and actual
work counters: acquired content bytes/read attempts, FIEMAP pages/SYNC attempts,
source sample/full/map reuse, prefix rereads, exact source passes, sample rejects,
full-stage reaches and charged **idle** scratch/descriptor peaks. Source work is
one run total, not multiplied per lane. The stable source diagnostics additionally
count actual listings/metadata/link acquisitions/cache hits by work class.

Unavailable source/target byte splits, hash-fed bytes, raw/normalized extent counts,
close counts and total live FD/scratch high-water are explicit `null`, **not zero**.
No quantity is inferred from file sizes or demand requests. Idle peaks are not
RSS/total FD peaks. Core bounds and instrument outcome/declaration payload capacity
are separate from child whole-process `maxrss_kib`. Primitive durations are summed
elapsed service spans, not CPU/exclusive wall partitions or all hash-update CPU;
no diagnostic overhead is subtracted. Process startup/setup/verification wall/CPU/
RSS remains separate from child API and Criterion measurements.

## Criterion

```sh
cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- kernels
DIFF_DIRS_BENCH_FIXTURE=/chosen/reflink/fixture-EXISTING cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- warm-file
DIFF_DIRS_BENCH_FIXTURE=/chosen/reflink/fixture-EXISTING cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- inspector
# Bounded executable smoke, not calibrated estimates:
DIFF_DIRS_BENCH_FIXTURE=/chosen/reflink/fixture-EXISTING cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- --test
```

`harness=false`, Criterion 0.8.2. Kernel groups call production acquired-stat
evaluation and production public `LayoutCursor`/`LayoutEncoder` plus XXH3 ingestion
over immutable synthetic pages: equal, split/coalesced/SHARED, early/late difference
and holes, with 16/32 KiB and full logical coverage. Prefix-only encoder kernels
are labeled coverage costs, **not sampled complete-layout equality**. Production
direct map comparison has no pure public kernel seam and is exercised by native
layout/direct controls rather than duplicated here.

Retain stdout/stderr with Criterion's ordinary estimates: `CRITERION_BUILD` binds
the actual executable hash, compile-time core/tool source hashes, lock, compiler,
features/profile and relevant flags, plus canonical recipe descriptors/identities;
`CRITERION_FIXTURE` binds the actual Ready/plan/root. These are setup records, not
timed operations or a claim that a later checkout still matches the executable.

No public pure content reader exists. Real-file groups therefore explicitly say
`warm-file-exact-name-inspector`: empty/short/threshold/equal-long/early/middle/late,
full/sample16/sample32/exact through actual inspection. Tiny fresh immediate
inspectors cover N=1 and multiple destinations. Fixture/declarations/pool/oracle
setup is outside iterations; fresh sessions/hash/map state are inside. Inputs and
consumed outputs use `black_box`. Criterion's outer iteration includes result
teardown and small API-clock/recorder construction overhead; the nested API timer
has the native scope above. Calibration warms caches and does not measure physical
I/O throughput. Missing explicit real fixture prints a capability skip; it never
substitutes a duplicate in-memory content implementation. Diagnostic-feature
Criterion artifacts are refused, keeping timing and counter evidence separate.

Case selection uses the realized exact per-destination oracle, regular-file sizes
and paired routes. Equal/threshold completion cases require actual equal bytes;
early/middle/late cases require the intended preserved-length XOR class/offset and
actual unequal bytes. `CRITERION_CASES` records selected paths, destinations, sizes
and expected verdicts outside timing. Missing semantic cases produce explicit
capability skips, never a mislabeled structural/size rejection. Production results
must satisfy both the independent oracle and the promised case verdict.

### Keep a named timing reference

Pick one exact ID and a nearby control before editing. For the layout kernel,
the control is `equal-coalesced` at the same logical coverage. For prefix rejection,
use `warm-file-exact-name-inspector/content-sampled-16k/early` with an immutable
[Ready fixture](#seeded-substantial-fixtures-and-matrices), and check `equal-long`
(which must complete the full check) or run `content-full` on the same selected
files. Compare each case to itself across revisions.

From the workspace root, using the **ordinary** bench profile:

```sh
series="$PWD/.test-agent/comparison-iteration-01"
mkdir -p "$PWD/.test-agent" && mkdir "$series" || exit 1
export CRITERION_HOME="$series/criterion"
unset DIFF_DIRS_BENCH_FIXTURE      # kernel only; set an absolute Ready root for real-file cases
case_id=kernels/production-layout-cursor-encoder-xxh3/split-shared-128/1048576
base=before-layout-change
bench() { cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- "$case_id" --exact --noplot "$@"; }
bench --save-baseline "$base" >"$series/before.log" 2>&1
# A/A: repeat on the same build before editing.
bench --baseline "$base" >"$series/repeat.log" 2>&1
# After editing and rebuilding, use a new log for each candidate.
bench --baseline "$base" >"$series/candidate-01.log" 2>&1
```

Check the status and exact case's estimates in each log before continuing. An
unmatched ID or unavailable fixture/case can exit zero without estimates. A kernel
with no fixture prints a skip for the unrelated real-file groups, not for the
kernel. Use `cargo bench`, not `cargo criterion`, for these flags. `--baseline`
leaves the named reference intact; reusing `--save-baseline` replaces it. Copy
the desired case's `new/` and `change/` evidence before the next comparison
overwrites it. Across checkouts keep the same absolute `CRITERION_HOME` and
fixture root. Retain the build/fixture/case log records, revision, estimates
and A/A spread. Match host, mount, cache regime and threads; within-run
confidence intervals do not rule out between-run drift.

### Attribute CPU cost with Linux perf

Use the workspace's `profiling` profile (release optimization, line tables,
no stripping) for stacks, **not** for before/after timing estimates. Run from a
quiet workspace with no overlapping builds, tests or campaigns. The following
Bash recipe needs `perf` with DWARF unwinding, `jq`, `readelf` (binutils) and
`lscpu` (util-linux).
It defaults to the split-layout kernel; for that case, unset
`DIFF_DIRS_BENCH_FIXTURE`. For the real-file case, export an absolute Ready root
and `CASE_ID=warm-file-exact-name-inspector/content-sampled-16k/early` first;
start with `PROFILE_SECS=15` there to give the loop time relative to setup.

```bash
(
  set -euo pipefail
  umask 077
  export LC_ALL=C
  case_id=${CASE_ID:-kernels/production-layout-cursor-encoder-xxh3/split-shared-128/1048576}
  seconds=${PROFILE_SECS:-5}
  event=${PERF_EVENT:-cycles:u}
  case "$event" in
    cycles:u) events=cycles:u,instructions:u ;;
    cpu-clock:u) events=cpu-clock:u ;;
    *) echo 'PERF_EVENT must be cycles:u or cpu-clock:u' >&2; exit 1 ;;
  esac
  mkdir -p .test-agent
  out=$(mktemp -d "$PWD/.test-agent/comparison-perf.XXXXXXXX")
  printf 'Evidence: %s\n' "$out"
  trap 'printf "exit=%s stage=%s\n" "$?" "$stage" > "$out/status.txt"' EXIT
  exec 3>"$out/commands.log"
  BASH_XTRACEFD=3
  set -x

  stage=probe
  {
    printf 'cwd=%s\ncase=%s\nfixture=%s\nprofile_seconds=%s\nstat_events=%s\nrecord_event=%s\n' \
      "$PWD" "$case_id" "${DIFF_DIRS_BENCH_FIXTURE:-<unset>}" "$seconds" "$events" "$event"
    uname -srmo
    lscpu
    perf version --build-options
    cargo --version
    rustc --version --verbose
  } >"$out/manifest.txt" 2>&1
  counters_ok() { ! grep -Eq '<not (counted|supported)>' "$1"; }
  if ! perf stat -e "$events" -- true >"$out/probe.log" 2>&1 || ! counters_ok "$out/probe.log"; then
    echo "perf event unavailable; see $out/probe.log" >&2
    exit 1
  fi

  stage=build
  cargo bench --locked --profile profiling -p diff-dirs-perf-comparison --bench comparison \
    --no-run --message-format=json >"$out/cargo.jsonl" 2>"$out/build.log"
  jq -es 'map(select(.reason == "compiler-artifact" and .target.name == "comparison"
       and .target.kind == ["bench"] and (.executable | type == "string")))
       | if length == 1 then .[0] else error("expected one comparison bench executable") end' \
    "$out/cargo.jsonl" >"$out/artifact.json"
  exe=$(jq -er .executable "$out/artifact.json")
  bench="$out/comparison"
  cp -- "$exe" "$bench"
  sha256sum "$bench" >"$out/binary.sha256"
  readelf -nW "$bench" >"$out/elf-notes.txt"
  readelf -SW "$bench" >"$out/elf-sections.txt"
  grep -q '\.debug_line ' "$out/elf-sections.txt"
  grep -q '\.symtab ' "$out/elf-sections.txt"
  args=(--bench "$case_id" --exact --profile-time "$seconds" --color never)
  complete() {
    grep -Fxq "Benchmarking $case_id: Complete (Analysis Disabled)" "$1" || {
      echo "Requested case did not complete; check skips and errors in $1" >&2
      return 1
    }
  }

  stage=stat
  perf stat -o "$out/stat.txt" -e "$events" -- "$bench" "${args[@]}" >"$out/stat.log" 2>&1
  complete "$out/stat.log"
  counters_ok "$out/stat.txt"
  stage=record
  perf record -o "$out/perf.data" -e "$event" -F 99 --call-graph dwarf -- \
    "$bench" "${args[@]}" >"$out/record.log" 2>&1
  complete "$out/record.log"
  test -s "$out/perf.data"

  stage=report
  perf buildid-list -i "$out/perf.data" >"$out/buildids.txt"
  perf report -i "$out/perf.data" --stdio --no-children >"$out/self.txt" 2>"$out/self.log"
  perf report -i "$out/perf.data" --stdio --children >"$out/callers.txt" 2>"$out/callers.log"
  stage=review
)
```

The recipe runs the copied executable, not Cargo or Criterion's statistical
analysis. Keep that exact binary beside `perf.data` and compare its ELF build ID
to `buildids.txt`. If you move the directory and symbols disappear, register
the preserved ELF with `perf buildid-cache --add /new/path/to/comparison` on the
analysis host and re-run the reports. Cargo's `CRITERION_BUILD` record can say
`release` for this custom profile; the explicit build command, `artifact.json`
and ELF sections distinguish the artifact. Keep the logs (including fixture
and case identities), build command and source revision/diff with the reports.

`stage=review` means the commands finished, not that attribution succeeded.
Check the requested case completed in both logs, `stat.txt` contains counts, and
the reports have nonzero samples and useful production stacks. Note lost samples,
truncated stacks and unresolved addresses; even `cycles:u` can land samples just
inside a syscall boundary (PMU skid). `self.txt` shows sampled leaves;
`callers.txt` shows accumulated stack context. The filter does **not** bypass
fixture verification, case preparation or teardown. If setup is prominent,
increase `PROFILE_SECS` or inspect a middle slice of the captured interval:

```sh
perf report -i "$out/perf.data" --stdio --children --time 25%-75% >"$out/middle-callers.txt"
```

Here `out` is the printed evidence directory. A slice is not an exact phase
boundary: compare its symbols with the whole-process report and use a long
enough loop to separate it from setup. Counts cover the process and its threads,
including setup and teardown. These events do not explain time asleep in
filesystem calls or measure I/O bytes.

On a PMU/permission failure, retain the probe or capture log as a skipped or
incomplete attempt. You may retry with `PERF_EVENT=cpu-clock:u` in a fresh output
directory if supported; label it as software clock samples, not user cycles.
No privilege changes or system-wide sampling are needed. Missing fixture/case
and typoed IDs are not successful captures even if `perf` exits zero. Ordinary
Criterion kernels remain runnable without a fixture or perf access.

The [implementation receipt](../../design/performance/profiling-perf0.sol62xh.md)
shows the kernel and inspector captures and an example of separating setup.

## Replay one verified workload

Use `profile` to repeat a read-only comparison for an external profiler. Build
the executable before capture. `--run FILE` accepts the same strict JSON
[descriptor as `sample`](#build-and-quick-sample); use **either** that flag or
`--case ID`. The exact-name `early` ID selects the same realized file and
declared names as Criterion, not a hard-coded path or a full walk.

```sh
cargo build --locked --profile profiling -p diff-dirs-perf-comparison
mkdir -p .test-agent
bin="$PWD/target/profiling/diff-dirs-perf-comparison"
early=warm-file-exact-name-inspector/content-sampled-16k/early
# Use this existing Ready root when available, otherwise materialize the scaling spec above.
fixture="$PWD/.test-agent/profile-baseline-40bb5dc6/fixture"
"$bin" profile "$fixture" .test-agent/replay-early-NEW --case "$early" --repeats 100 --regime warm-repeat
# Same workload for a CPU profile. Keep the binary, perf output and receipt together.
perf record -o .test-agent/replay-early-NEW.perf.data -e cycles:u -F 99 --call-graph dwarf -- \
  "$bin" profile "$fixture" .test-agent/replay-early-perf-NEW --case "$early" --repeats 2000 --regime warm-repeat
```

For worker overlap, the scaling fixture is too narrow. Generate the separate
[wide fixture](specs/profile-wide-1701.json) on a reflink filesystem. It has
128 paired files in one directory per destination, above the current 64-item
parallel threshold. The named enumerated cases require a qualifying paired
directory in **both** lanes. A four-thread pool alone would not prove that the
inspector split any work, nor does admission imply a particular utilization.

```sh
cargo build --locked --release -p diff-dirs-perf-fixture
out="$PWD/.test-agent/replay-wide-NEW"
mkdir "$out" || exit 1
target/release/diff-dirs-perf-fixture plan --spec perf/comparison/specs/profile-wide-1701.json --output "$out/plan.json"
target/release/diff-dirs-perf-fixture materialize --plan "$out/plan.json" --root "$out/fixture"
group=inspector/fresh-enumerated-session/content-sampled-16k
for label in serial width-4; do
  "$bin" profile "$out/fixture" "$out/$label" --case "$group/$label" --repeats 100 --regime warm-repeat || exit 1
  DIFF_DIRS_BENCH_FIXTURE="$out/fixture" cargo bench --locked -p diff-dirs-perf-comparison --bench comparison -- "$group/$label" --test || exit 1
done
```

Both wide cases traverse the same root through exhaustion with `d0,d1` joined;
only the execution width changes. `CRITERION_ENUMERATED_CASE` logs the exact
`run_id` for comparison with the receipt. `--test` checks the case, not its
timing; use [ordinary Criterion named baselines](#criterion) to time each width
against itself. Existing `DIFF_DIRS_BENCH_FIXTURE` users keep their existing
cases; the new group prints a capability skip if the fixture is too narrow.

The output directory must be new and outside the fixture, with an existing
parent. `request.json` marks an incomplete attempt until `receipt.json` is
published. A completed receipt records the executable and compiled inputs,
Ready/plan and resolved workload identities, verified repeat count and SHA-256
of the outcomes in destination/path order. A normal failure exits nonzero and
records its stage and repeat (if any); interruption can leave only the start
record. Clap syntax/output-directory errors can occur before a record exists.

`--repeats` is required (1–10,000). Replay holds the cooperative host lock,
verifies the full immutable fixture before and after the batch (including after
operation errors), and checks every repeat against the same independent
predicate oracle. The default `preverified` runs no warmup; `warm-repeat` adds
one identical verified operation, not counted as a repeat. There are no cache
drops or residency guarantees. Immutable inputs and the pool are reused, but
each operation binds fresh core sessions, consumes its results and drops them
before the next repeat. Layout recipes also check independent raw map stability
after warmup/each repeat and at the final postcheck. They retain pre/post maps
and any detected change; incomplete layout support is not called certified.

External profiles are **process-wide**, including setup, oracle, layout
checks, checksumming and teardown. Replay produces no `api_ns`, Criterion
estimates or native campaign observations and cannot be paired for timing.

### Capture a Tracy timeline on Linux

Build with a C++ compiler and `--features tracy`. Use **Tracy 0.15.0** tools
(protocol 83): the lock selects `tracing-tracy 0.12.0`, `tracy-client 0.19.1`
and `tracy-client-sys 0.31.0`. This is an event timeline: native sampling,
system tracing and broadcasts are disabled. Use a trusted local collector on
an owned fixture. The socket is IPv4 loopback only, not authenticated.

```sh
cargo build --locked --profile profiling -p diff-dirs-perf-comparison --features tracy --target-dir target/comparison-tracy
bin="$PWD/target/comparison-tracy/profiling/diff-dirs-perf-comparison"
fixture="$PWD/.test-agent/replay-wide-NEW/fixture"  # from the recipe above
capture="$PWD/.test-agent/tracy-width4-NEW"        # must not exist
group=inspector/fresh-enumerated-session/content-sampled-16k
unset TRACY_NO_EXIT
TRACY_PORT=18086 "$bin" profile "$fixture" "$capture" --case "$group/width-4" \
  --repeats 8 --regime warm-repeat --tracy-capture /usr/local/bin/tracy-capture
/usr/local/bin/tracy-csvexport -u "$capture/comparison.tracy" > "$capture/zones.csv"
# From a desktop session, open the completed trace offline:
tracy-profiler "$capture/comparison.tracy"
```

Pick a free `TRACY_PORT` (1024–65535); do **not** start a second collector. The
driver verifies Ready before opening the client, gives the collector three
seconds to attach, and brackets replay with the native client and subscriber.
There is a 60-second capture budget, checked between operations, a 10-second
shutdown/save deadline, and a 64 MiB per-file collector limit. If the collector
times out or disconnects, or the workload or verification fails, the command
exits nonzero and retains incomplete evidence. Keep `request.json`,
`capture-start.json` when present, any `receipt.json`, collector logs and
partial outputs together. A hard shutdown timeout may leave no terminal
receipt; look for `capture-timeout.txt`. These are not timing rows.

Check the receipt's verified repeat count, fixture postcheck and outcome SHA-256
against feature-off replay. Check the CSV (or the matching viewer) for one
`comparison.run` per repeat. It brackets recorder construction and the prepared
operation, including the handoff to the pool at nonzero width; it is not exactly
`api_ns`. `comparison.warmup` brackets the extra operation. `comparison.prepare`
is workload/oracle/input/pool setup, and `comparison.verify` is per-operation
validation and digest (and any layout checks). Full Ready pre/postchecks are
outside those zones and the capture. `coordinated.group` is a joined directory;
`inspect.list` covers a directory listing, `inspect.acquire` a serial batch,
and `inspect.worker.batch` work on actual Rayon workers. Use the CSV's thread
and time columns to check overlap, not just names or summed durations. Try the
same command with `--case "$group/serial"` and a new output to contrast the
paths. An exit code or nonempty trace alone does not establish useful zones.

A `tracy` build used without `--tracy-capture` is a dormant replay control: no
collector, subscriber or native client is started. Both that build and any
build with a linked `profile-zones` owner (even if Cargo unified it from another
package) are refused for Criterion and native campaign measurements. Keep a
separate feature-off build for timings; never subtract observer overhead from
trace durations.

For a local setup that installs both builds, keep the feature-off release CLI at
`diff-dirs-perf-comparison` and install the capture CLI under a different name,
e.g. `diff-dirs-perf-comparison-tracy`. Use ordinary `cargo bench` for named
references regardless of which CLI is installed. The
[final verification receipt](../../design/performance/profiling-tracy0.sol62xh.md)
lists the verified local command paths, retained traces and matched overhead controls.

## Verification and retained evidence

```sh
cargo nextest run --locked -p diff-dirs-perf-comparison -p diff-dirs-perf-fixture --all-features --test-threads 1 --success-output immediate
cargo clippy --locked -p diff-dirs-perf-comparison -p diff-dirs-perf-fixture --all-features --all-targets -- -D warnings
cargo fmt -p diff-dirs-perf-comparison -p diff-dirs-perf-fixture -- --check
```

Tests retain generated roots and invalid children under
`.test-agent/comparison-tests/`. Shared runner regression tests remain necessary
after its small single-control/pairing hook refactor. The pre-existing runner
retirement test rejects tracked `perf/extent-same-bench/summarize.py`; this tool
does not delete or reclassify that unrelated file.

Actual acceptance commands, counts, work saved, overhead/negative cases and
excluded layout coverage are recorded in the
[implementation receipt](/design/performance/comparison-bench0.sol61xh.md).
The later [review correction receipt](/design/performance/comparison-bench-fixes0.sol61h.md)
records semantic case selection, global layout binding failures and strict saved
report validation, including unchanged read-only regeneration of the final reports.
