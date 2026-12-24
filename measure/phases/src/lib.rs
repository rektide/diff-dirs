//! Per-run phase-class counters: counts, declared-outcome tallies and summed
//! monotonic elapsed-nanosecond durations for named library boundaries.
//!
//! This package owns the recorder contract only. It depends on no domain
//! crate, requires no serializer, filesystem access or tracing runtime, and
//! never installs an ambient active recorder: a [`PhaseContext`] is passed
//! explicitly and a run owns its [`RunRecorder`]. Durations are *summed
//! userspace service spans*: elapsed time at a named boundary including
//! waiting inside it. They are not CPU time, kernel-only time, or exclusive
//! wall-time partitions, and parallel sums may exceed total API time. An
//! accumulated duration is already a sum; never multiply it by its count.
//!
//! Recording never changes program semantics. A failed primitive attempt is a
//! diagnostic outcome, not a filesystem decision; a counter failure or
//! overflow marks diagnostics invalid rather than altering behavior.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Class table
// ---------------------------------------------------------------------------

/// Stable wire identity of this class table, versioned independently of
/// operation observation schemas.
pub const CLASS_TABLE: &str = "diff-dirs.phases-v2";

/// Histogram bucket layout identity emitted when histograms are enabled.
pub const HISTOGRAM_LAYOUT: &str = "zero-log2-ns-v1";
/// Bucket 0 is exactly 0 ns; bucket `k + 1` (k = 0..=63) covers `[2^k, 2^(k+1))`
/// ns, so the last upper edge is the mathematical `2^64`. 65 buckets total.
pub const HISTOGRAM_BUCKETS: usize = 65;

/// Count-only selected-comparison work, in stable [`WORK_COUNTERS`] order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum WorkCounter {
    ContentBytes,
    ContentReads,
    FiemapPages,
    FiemapSyncs,
    ContentSampleHits,
    ContentFullHits,
    LayoutSampleHits,
    LayoutFullHits,
    ContentPrefixRereads,
    LayoutPrefixRereads,
    ContentSampleRejects,
    LayoutSampleRejects,
    ContentFullReached,
    LayoutFullReached,
    ExactSourcePasses,
    LayoutMapHits,
    LayoutMapRereads,
    IdleScratchBytesPeak,
    IdleDescriptorsPeak,
}
impl WorkCounter {
    pub const fn is_peak(self) -> bool {
        self as usize >= Self::IdleScratchBytesPeak as usize
    }
}
pub const WORK_COUNTERS: &[&str] = &[
    "content.bytes",
    "content.reads",
    "layout.pages",
    "layout.syncs",
    "source.content_sample_hits",
    "source.content_full_hits",
    "source.layout_sample_hits",
    "source.layout_full_hits",
    "source.content_prefix_rereads",
    "source.layout_prefix_rereads",
    "content.sample_rejects",
    "layout.sample_rejects",
    "content.full_reached",
    "layout.full_reached",
    "source.exact_passes",
    "source.layout_map_hits",
    "source.layout_map_rereads",
    "scratch.idle_bytes_peak",
    "scratch.idle_descriptors_peak",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// `true`, `false`, `error`, `aborted`.
    Predicate,
    /// `ok`, `error`, `aborted`.
    Operation,
    /// `equal`, `different`, `unsupported`, `unresolved`, `not_assessed`,
    /// `error`, `aborted`.
    Comparison,
}
impl Domain {
    pub const fn outcomes(self) -> &'static [Outcome] {
        match self {
            Self::Predicate => &[
                Outcome::True,
                Outcome::False,
                Outcome::Error,
                Outcome::Aborted,
            ],
            Self::Operation => &[Outcome::Ok, Outcome::Error, Outcome::Aborted],
            Self::Comparison => &[
                Outcome::Equal,
                Outcome::Different,
                Outcome::Unsupported,
                Outcome::Unresolved,
                Outcome::NotAssessed,
                Outcome::Error,
                Outcome::Aborted,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Recorded by the declared coverage profile.
    Active,
    /// Named for schema stability; no implementation exists. Never emitted as
    /// supported zero-work.
    Reserved,
    /// A real boundary whose internal split is platform-opaque; inactive on
    /// platforms that use the separated classes.
    PlatformOpaque,
}

pub struct ClassDef {
    pub name: &'static str,
    pub domain: Domain,
    pub status: Status,
}

macro_rules! classes {
    ($( ($name:literal, $domain:ident, $status:ident) ),* $(,)?) => {
        pub const CLASSES: &[ClassDef] = &[$(ClassDef { name: $name, domain: Domain::$domain, status: Status::$status }),*];
    };
}

classes! {
    ("compare.size", Predicate, Active),
    ("compare.mtime", Predicate, Active),
    ("compare.mode", Predicate, Active),
    ("compare.literal_link", Predicate, Active),
    ("compare.custom", Comparison, Active),
    ("observe.list", Operation, Active),
    ("observe.metadata", Operation, Active),
    ("observe.readlink", Operation, Active),
    ("observe.open_source", Operation, Active),
    ("effect.open_output", Operation, Active),
    ("effect.clone", Operation, Active),
    ("effect.copy", Operation, Active),
    ("effect.truncate", Operation, Active),
    ("effect.publish", Operation, Active),
    ("effect.symlink", Operation, Active),
    ("effect.remove_leaf", Operation, Active),
    ("effect.create_directory", Operation, Active),
    ("effect.remove_directory", Operation, Active),
    ("effect.stage_arena", Operation, Active),
    ("effect.set_mtime", Operation, Active),
    ("effect.set_permissions", Operation, Active),
    ("effect.clone_or_copy_backend", Operation, PlatformOpaque),
    ("observe.fiemap", Operation, Active),
    ("compare.extent_map", Comparison, Active),
    ("compare.inode_privacy", Predicate, Reserved),
    ("effect.dedupe", Operation, Reserved),
    ("observe.comparison_open", Operation, Active),
    ("observe.comparison_verify", Operation, Active),
    ("observe.comparison_read", Operation, Active),
    ("observe.layout_binding", Operation, Active),
    ("compare.content_sample", Comparison, Active),
    ("compare.content_full", Comparison, Active),
    ("compare.content_exact", Comparison, Active),
    ("compare.layout_sample", Comparison, Active),
    ("compare.layout_full", Comparison, Active),
}

const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn class_index(name: &str) -> usize {
    let mut i = 0;
    while i < CLASSES.len() {
        if str_eq(CLASSES[i].name, name) {
            return i;
        }
        i += 1;
    }
    panic!("class name belongs to the table above")
}

/// Index into [`CLASSES`]; wire emission always uses the dotted name, never
/// this ordinal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Class(usize);
impl Class {
    // Associated constants spell the dotted wire name with underscores:
    // `Class::COMPARE_SIZE` is `compare.size`.
    pub const COMPARE_SIZE: Self = Self(class_index("compare.size"));
    pub const COMPARE_MTIME: Self = Self(class_index("compare.mtime"));
    pub const COMPARE_MODE: Self = Self(class_index("compare.mode"));
    pub const COMPARE_LITERAL_LINK: Self = Self(class_index("compare.literal_link"));
    pub const COMPARE_CUSTOM: Self = Self(class_index("compare.custom"));
    pub const OBSERVE_LIST: Self = Self(class_index("observe.list"));
    pub const OBSERVE_METADATA: Self = Self(class_index("observe.metadata"));
    pub const OBSERVE_READLINK: Self = Self(class_index("observe.readlink"));
    pub const OBSERVE_OPEN_SOURCE: Self = Self(class_index("observe.open_source"));
    pub const EFFECT_OPEN_OUTPUT: Self = Self(class_index("effect.open_output"));
    pub const EFFECT_CLONE: Self = Self(class_index("effect.clone"));
    pub const EFFECT_COPY: Self = Self(class_index("effect.copy"));
    pub const EFFECT_TRUNCATE: Self = Self(class_index("effect.truncate"));
    pub const EFFECT_PUBLISH: Self = Self(class_index("effect.publish"));
    pub const EFFECT_SYMLINK: Self = Self(class_index("effect.symlink"));
    pub const EFFECT_REMOVE_LEAF: Self = Self(class_index("effect.remove_leaf"));
    pub const EFFECT_CREATE_DIRECTORY: Self = Self(class_index("effect.create_directory"));
    pub const EFFECT_REMOVE_DIRECTORY: Self = Self(class_index("effect.remove_directory"));
    pub const EFFECT_STAGE_ARENA: Self = Self(class_index("effect.stage_arena"));
    pub const EFFECT_SET_MTIME: Self = Self(class_index("effect.set_mtime"));
    pub const EFFECT_SET_PERMISSIONS: Self = Self(class_index("effect.set_permissions"));
    pub const EFFECT_CLONE_OR_COPY_BACKEND: Self =
        Self(class_index("effect.clone_or_copy_backend"));
    pub const OBSERVE_FIEMAP: Self = Self(class_index("observe.fiemap"));
    pub const COMPARE_EXTENT_MAP: Self = Self(class_index("compare.extent_map"));
    pub const COMPARE_INODE_PRIVACY: Self = Self(class_index("compare.inode_privacy"));
    pub const EFFECT_DEDUPE: Self = Self(class_index("effect.dedupe"));
    pub const OBSERVE_COMPARISON_OPEN: Self = Self(class_index("observe.comparison_open"));
    pub const OBSERVE_COMPARISON_VERIFY: Self = Self(class_index("observe.comparison_verify"));
    pub const OBSERVE_COMPARISON_READ: Self = Self(class_index("observe.comparison_read"));
    pub const OBSERVE_LAYOUT_BINDING: Self = Self(class_index("observe.layout_binding"));
    pub const COMPARE_CONTENT_SAMPLE: Self = Self(class_index("compare.content_sample"));
    pub const COMPARE_CONTENT_FULL: Self = Self(class_index("compare.content_full"));
    pub const COMPARE_CONTENT_EXACT: Self = Self(class_index("compare.content_exact"));
    pub const COMPARE_LAYOUT_SAMPLE: Self = Self(class_index("compare.layout_sample"));
    pub const COMPARE_LAYOUT_FULL: Self = Self(class_index("compare.layout_full"));

    pub fn by_name(name: &str) -> Option<Self> {
        CLASSES
            .iter()
            .enumerate()
            .find(|(_, c)| c.name == name)
            .map(|(i, _)| Self(i))
    }
    pub const fn name(self) -> &'static str {
        CLASSES[self.0].name
    }
    pub const fn domain(self) -> Domain {
        CLASSES[self.0].domain
    }
    pub const fn status(self) -> Status {
        CLASSES[self.0].status
    }
    pub const fn index(self) -> usize {
        self.0
    }
    pub const fn all() -> &'static [ClassDef] {
        CLASSES
    }
}

const NUM_CLASSES: usize = CLASSES.len();
/// Outcome slots per class: one per distinct outcome name; unused names stay
/// zero. The widest domain (Comparison) uses seven of the ten names.
const OUTCOME_SLOTS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    True,
    False,
    Ok,
    Error,
    Aborted,
    Equal,
    Different,
    Unsupported,
    Unresolved,
    NotAssessed,
}
impl Outcome {
    pub const fn name(self) -> &'static str {
        match self {
            Self::True => "true",
            Self::False => "false",
            Self::Ok => "ok",
            Self::Error => "error",
            Self::Aborted => "aborted",
            Self::Equal => "equal",
            Self::Different => "different",
            Self::Unsupported => "unsupported",
            Self::Unresolved => "unresolved",
            Self::NotAssessed => "not_assessed",
        }
    }
    pub const fn index(self) -> usize {
        match self {
            Self::True => 0,
            Self::False => 1,
            Self::Ok => 2,
            Self::Error => 3,
            Self::Aborted => 4,
            Self::Equal => 5,
            Self::Different => 6,
            Self::Unsupported => 7,
            Self::Unresolved => 8,
            Self::NotAssessed => 9,
        }
    }
    pub fn by_index(index: usize) -> Option<Self> {
        Some(match index {
            0 => Self::True,
            1 => Self::False,
            2 => Self::Ok,
            3 => Self::Error,
            4 => Self::Aborted,
            5 => Self::Equal,
            6 => Self::Different,
            7 => Self::Unsupported,
            8 => Self::Unresolved,
            9 => Self::NotAssessed,
            _ => return None,
        })
    }
}

// ---------------------------------------------------------------------------
// Configuration, clocks and recorder construction
// ---------------------------------------------------------------------------

/// Upper bound on shard count; a configuration above this is refused rather
/// than silently allocating unbounded memory.
pub const MAX_SHARDS: usize = 4096;

#[derive(Clone, Debug)]
pub struct RecorderConfig {
    /// Known caller-pool worker count `P`; the collector allocates `P + 1`
    /// shards and worker hints select `1 + hint % P`. Zero means a single
    /// shard with no worker separation.
    pub worker_shards: usize,
    /// Allocate and update per-class histograms (requires this crate's
    /// `phase-histograms` feature; otherwise ignored).
    pub histograms: bool,
    /// Coverage profile this recorder's contexts are allowed to claim.
    pub coverage: &'static str,
    /// Checked bound on total recorder allocation in bytes.
    pub memory_bound: usize,
}
impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            worker_shards: 0,
            histograms: false,
            coverage: "mirror-primitives-v1",
            memory_bound: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug)]
pub enum RecorderError {
    TooManyShards { requested: usize, maximum: usize },
    MemoryBound { requested: usize, bound: usize },
}
impl std::fmt::Display for RecorderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyShards { requested, maximum } => {
                write!(
                    f,
                    "requested {requested} shards exceeds the {maximum}-shard maximum"
                )
            }
            Self::MemoryBound { requested, bound } => {
                write!(
                    f,
                    "recorder needs {requested} bytes against a {bound}-byte bound"
                )
            }
        }
    }
}
impl std::error::Error for RecorderError {}

/// Nanosecond tick source. Production uses a monotonic `Instant` baseline;
/// tests inject deterministic sequences. Reads must be non-decreasing within a
/// recorder; a backwards read is recorded as a clock anomaly and invalidates
/// the snapshot instead of producing a fabricated duration.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn monotonic_clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || {
        let nanos = start.elapsed().as_nanos();
        if nanos >= u64::MAX as u128 {
            u64::MAX
        } else {
            nanos as u64
        }
    })
}

/// Deterministic test clock: returns each queued value once, then repeats the
/// last value forever. Panics if the first read happens before any value is
/// pushed.
#[derive(Debug, Default)]
pub struct FakeClock {
    state: std::sync::Mutex<FakeState>,
}
#[derive(Debug, Default)]
struct FakeState {
    queued: std::collections::VecDeque<u64>,
    last: Option<u64>,
}
impl FakeClock {
    pub fn new(values: impl IntoIterator<Item = u64>) -> Arc<Self> {
        let clock = Arc::new(Self::default());
        clock.push(values);
        clock
    }
    pub fn push(&self, values: impl IntoIterator<Item = u64>) {
        self.state
            .lock()
            .expect("fake clock poisoned")
            .queued
            .extend(values);
    }
    fn read(&self) -> u64 {
        let mut state = self.state.lock().expect("fake clock poisoned");
        let value = state
            .queued
            .pop_front()
            .or(state.last)
            .expect("fake clock read before any value was pushed");
        state.last = Some(value);
        value
    }
    pub fn clock(self: &Arc<Self>) -> Clock {
        Arc::clone(self).into_fn()
    }
    fn into_fn(self: Arc<Self>) -> Clock {
        Arc::new(move || self.read())
    }
}

// ---------------------------------------------------------------------------
// Collector
// ---------------------------------------------------------------------------

#[repr(align(64))]
struct Padded<T>(T);

struct Shard {
    counts: Vec<AtomicU64>,
    durations: Vec<AtomicU64>,
    /// `[class * OUTCOME_SLOTS + outcome]`
    outcomes: Vec<AtomicU64>,
    #[cfg(feature = "phase-histograms")]
    histograms: Option<Vec<AtomicU64>>,
}

struct Collector {
    work: [AtomicU64; WORK_COUNTERS.len()],
    config: RecorderConfig,
    shards: Box<[Padded<Shard>]>,
    events: AtomicU64,
    clock_reads: AtomicU64,
    used_shards: AtomicUsize,
    active_guards: AtomicUsize,
    aborted: AtomicU64,
    overflow: AtomicBool,
    clock_anomaly: AtomicBool,
    domain_mismatch: AtomicBool,
    denominators: DenominatorCells,
    clock: Clock,
    allocated_bytes: usize,
}

#[derive(Default)]
struct DenominatorCells {
    regular_dispatches: AtomicU64,
    symlink_dispatches: AtomicU64,
    other_dispatches: AtomicU64,
    structural_conclusions: AtomicU64,
    omitted_comparisons: AtomicU64,
}

impl Collector {
    fn checked_add(cell: &AtomicU64, delta: u64, overflow: &AtomicBool) {
        let old = cell.fetch_add(delta, Ordering::Relaxed);
        if old.checked_add(delta).is_none() {
            overflow.store(true, Ordering::Relaxed);
        }
    }
    fn shard(&self, hint: Option<usize>) -> usize {
        match (self.config.worker_shards, hint) {
            // Non-worker work (the base context) always selects shard 0.
            (0, _) | (_, None) => 0,
            (workers, Some(hint)) => 1 + hint % workers,
        }
    }
    fn mark_used(&self, shard: usize) {
        self.used_shards.fetch_max(shard, Ordering::Relaxed);
    }
    fn read_clock(&self) -> u64 {
        self.clock_reads.fetch_add(1, Ordering::Relaxed);
        (self.clock)()
    }
    fn commit(&self, shard: usize, class: Class, outcome: Outcome, start: u64) {
        let stop = self.read_clock();
        let cell = &self.shards[shard].0;
        let delta = match stop.checked_sub(start) {
            Some(delta) => delta,
            None => {
                self.clock_anomaly.store(true, Ordering::Relaxed);
                0
            }
        };
        Self::checked_add(&self.events, 1, &self.overflow);
        Self::checked_add(&cell.counts[class.index()], 1, &self.overflow);
        if !class.domain().outcomes().contains(&outcome) {
            self.domain_mismatch.store(true, Ordering::Relaxed);
        } else {
            Self::checked_add(
                &cell.outcomes[class.index() * OUTCOME_SLOTS + outcome.index()],
                1,
                &self.overflow,
            );
        }
        Self::checked_add(&cell.durations[class.index()], delta, &self.overflow);
        #[cfg(feature = "phase-histograms")]
        if let Some(histograms) = &cell.histograms {
            Self::checked_add(
                &histograms[class.index() * HISTOGRAM_BUCKETS + bucket_of(delta)],
                1,
                &self.overflow,
            );
        }
        self.mark_used(shard);
    }
    fn abort(&self, shard: usize, class: Class, start: u64) {
        self.aborted.fetch_add(1, Ordering::Relaxed);
        self.commit(shard, class, Outcome::Aborted, start);
    }
}

/// Bucket for a duration under the zero-log2-ns-v1 layout.
pub const fn bucket_of(duration_ns: u64) -> usize {
    if duration_ns == 0 {
        0
    } else {
        // floor(log2(d)) + 1 for d >= 1: bucket 1 is exactly 1 ns, bucket
        // 2 covers 2–3 ns, …, bucket 64 covers [2^63, 2^64).
        (duration_ns.leading_zeros() ^ 63) as usize + 1
    }
}

// ---------------------------------------------------------------------------
// Recorder and context
// ---------------------------------------------------------------------------

/// One run's recording ownership. Construct before timing begins; derive
/// [`PhaseContext`] handles from it; snapshot only after all work joined.
pub struct RunRecorder {
    collector: Arc<Collector>,
}
impl RunRecorder {
    pub fn new(config: RecorderConfig) -> Result<Self, RecorderError> {
        Self::with_clock(config, monotonic_clock())
    }
    pub fn with_clock(config: RecorderConfig, clock: Clock) -> Result<Self, RecorderError> {
        let shards = config
            .worker_shards
            .checked_add(1)
            .ok_or(RecorderError::TooManyShards {
                requested: usize::MAX,
                maximum: MAX_SHARDS,
            })?;
        if shards > MAX_SHARDS {
            return Err(RecorderError::TooManyShards {
                requested: shards,
                maximum: MAX_SHARDS,
            });
        }
        #[cfg(feature = "phase-histograms")]
        let histograms_enabled = config.histograms;
        #[cfg(not(feature = "phase-histograms"))]
        let histograms_enabled = false;
        let per_shard = NUM_CLASSES * (2 + OUTCOME_SLOTS) * std::mem::size_of::<u64>()
            + if histograms_enabled {
                NUM_CLASSES * HISTOGRAM_BUCKETS * std::mem::size_of::<u64>()
            } else {
                0
            };
        let allocated_bytes = shards
            .checked_mul(per_shard + std::mem::size_of::<Padded<()>>())
            .and_then(|bytes| {
                bytes.checked_add(WORK_COUNTERS.len() * std::mem::size_of::<AtomicU64>())
            })
            .ok_or(RecorderError::MemoryBound {
                requested: usize::MAX,
                bound: config.memory_bound,
            })?;
        if allocated_bytes > config.memory_bound {
            return Err(RecorderError::MemoryBound {
                requested: allocated_bytes,
                bound: config.memory_bound,
            });
        }
        let shards: Box<_> = (0..shards)
            .map(|_| {
                Padded(Shard {
                    counts: (0..NUM_CLASSES).map(|_| AtomicU64::new(0)).collect(),
                    durations: (0..NUM_CLASSES).map(|_| AtomicU64::new(0)).collect(),
                    outcomes: (0..NUM_CLASSES * OUTCOME_SLOTS)
                        .map(|_| AtomicU64::new(0))
                        .collect(),
                    #[cfg(feature = "phase-histograms")]
                    histograms: histograms_enabled.then(|| {
                        (0..NUM_CLASSES * HISTOGRAM_BUCKETS)
                            .map(|_| AtomicU64::new(0))
                            .collect()
                    }),
                })
            })
            .collect();
        Ok(Self {
            collector: Arc::new(Collector {
                config,
                shards,
                events: AtomicU64::new(0),
                clock_reads: AtomicU64::new(0),
                used_shards: AtomicUsize::new(0),
                active_guards: AtomicUsize::new(0),
                aborted: AtomicU64::new(0),
                overflow: AtomicBool::new(false),
                clock_anomaly: AtomicBool::new(false),
                domain_mismatch: AtomicBool::new(false),
                denominators: DenominatorCells::default(),
                work: std::array::from_fn(|_| AtomicU64::new(0)),
                clock,
                allocated_bytes,
            }),
        })
    }
    pub fn config(&self) -> &RecorderConfig {
        &self.collector.config
    }
    /// Base context; non-worker work selects shard 0.
    pub fn context(&self) -> PhaseContext {
        PhaseContext {
            collector: Arc::clone(&self.collector),
            hint: None,
        }
    }
    pub fn snapshot(&self) -> PhaseSnapshot {
        PhaseSnapshot::from_collector(&self.collector)
    }
}

/// Cheap explicit recording handle: a shared collector plus a shard-selection
/// hint. The hint is a contention optimization, never a worker identity
/// claim; nested pools and index collisions may safely share a shard.
#[derive(Clone)]
pub struct PhaseContext {
    collector: Arc<Collector>,
    hint: Option<usize>,
}
impl PhaseContext {
    /// Count actual reached work without a clock read. Peak counters combine by
    /// maximum; others by checked addition. Neither is a duration or an RSS claim.
    pub fn work(&self, counter: WorkCounter, amount: u64) {
        let cell = &self.collector.work[counter as usize];
        if counter.is_peak() {
            cell.fetch_max(amount, Ordering::Relaxed);
        } else {
            Collector::checked_add(cell, amount, &self.collector.overflow);
        }
    }
    /// Context for worker hint `i`, selecting shard `1 + i % P` when the
    /// recorder was configured with `P` worker shards.
    pub fn for_worker(&self, hint: usize) -> Self {
        Self {
            collector: Arc::clone(&self.collector),
            hint: Some(hint),
        }
    }
    /// Record one predicate event: outcome `true`/`false` on success, `error`
    /// when the closure returns `Err`, `aborted` when unwinding drops it.
    pub fn predicate<E>(
        &self,
        class: Class,
        f: impl FnOnce() -> Result<bool, E>,
    ) -> Result<bool, E> {
        let guard = EventGuard::new(self, class);
        match f() {
            Ok(value) => {
                guard.finish(match value {
                    true => Outcome::True,
                    false => Outcome::False,
                });
                Ok(value)
            }
            Err(e) => {
                guard.finish(Outcome::Error);
                Err(e)
            }
        }
    }
    /// Record one ordinary operation event: `ok`/`error`/`aborted`.
    pub fn operation<T, E>(&self, class: Class, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let guard = EventGuard::new(self, class);
        match f() {
            Ok(value) => {
                guard.finish(Outcome::Ok);
                Ok(value)
            }
            Err(e) => {
                guard.finish(Outcome::Error);
                Err(e)
            }
        }
    }
    /// Record one custom comparison event whose success outcome the caller
    /// maps; `error` and `aborted` are still derived automatically.
    pub fn comparison<T, E>(
        &self,
        class: Class,
        f: impl FnOnce() -> Result<T, E>,
        outcome: impl FnOnce(&T) -> Outcome,
    ) -> Result<T, E> {
        let guard = EventGuard::new(self, class);
        match f() {
            Ok(value) => {
                let named = outcome(&value);
                guard.finish(named);
                Ok(value)
            }
            Err(e) => {
                guard.finish(Outcome::Error);
                Err(e)
            }
        }
    }
    pub fn denominator_regular_dispatch(&self) {
        self.collector
            .denominators
            .regular_dispatches
            .fetch_add(1, Ordering::Relaxed);
    }
    pub fn denominator_symlink_dispatch(&self) {
        self.collector
            .denominators
            .symlink_dispatches
            .fetch_add(1, Ordering::Relaxed);
    }
    pub fn denominator_other_dispatch(&self) {
        self.collector
            .denominators
            .other_dispatches
            .fetch_add(1, Ordering::Relaxed);
    }
    pub fn denominator_structural_conclusion(&self) {
        self.collector
            .denominators
            .structural_conclusions
            .fetch_add(1, Ordering::Relaxed);
    }
    pub fn denominator_omitted_comparison(&self) {
        self.collector
            .denominators
            .omitted_comparisons
            .fetch_add(1, Ordering::Relaxed);
    }
}

/// Resolve the shard and take the start clock before the expression runs;
/// stop the clock immediately after it returns, then update counters. Error
/// wrapping outside the recorded expression stays outside its duration, and
/// `?` inside the closure records normally as an `error` outcome. A guard
/// dropped by unwinding records `aborted` and invalidates the run; its
/// destructor never panics.
struct EventGuard<'a> {
    collector: &'a Collector,
    shard: usize,
    class: Class,
    start: u64,
    live: bool,
}
impl<'a> EventGuard<'a> {
    fn new(ctx: &'a PhaseContext, class: Class) -> Self {
        let collector = &ctx.collector;
        let shard = collector.shard(ctx.hint);
        collector.active_guards.fetch_add(1, Ordering::Relaxed);
        let start = collector.read_clock();
        Self {
            collector,
            shard,
            class,
            start,
            live: true,
        }
    }
    fn finish(mut self, outcome: Outcome) {
        self.live = false;
        self.collector
            .commit(self.shard, self.class, outcome, self.start);
    }
}
impl Drop for EventGuard<'_> {
    fn drop(&mut self) {
        if self.live {
            self.live = false;
            self.collector.abort(self.shard, self.class, self.start);
        }
        self.collector.active_guards.fetch_sub(1, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Snapshots, denominators, validity, merge
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Denominators {
    pub regular_dispatches: u64,
    pub symlink_dispatches: u64,
    pub other_dispatches: u64,
    pub structural_conclusions: u64,
    pub omitted_comparisons: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Validity {
    pub valid: bool,
    pub aborted_events: u64,
    pub active_guards: usize,
    pub overflow: bool,
    pub clock_anomaly: bool,
    pub domain_mismatch: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassSnapshot {
    pub name: &'static str,
    pub status: Status,
    pub count: u64,
    pub duration_ns: u64,
    /// Outcome slots in [`Outcome::by_index`] order; zero slots are legal.
    pub outcomes: [u64; OUTCOME_SLOTS],
    pub histogram: Option<[u64; HISTOGRAM_BUCKETS]>,
}
impl ClassSnapshot {
    /// Sum of the outcome tallies for the class's declared domain.
    pub fn outcome_total(&self, domain: Domain) -> u64 {
        let mut total = 0u64;
        for outcome in domain.outcomes() {
            total = total.saturating_add(self.outcomes[outcome.index()]);
        }
        total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseSnapshot {
    pub work: [u64; WORK_COUNTERS.len()],
    pub class_table: &'static str,
    pub coverage: &'static str,
    pub histogram_enabled: bool,
    pub histogram_layout: Option<&'static str>,
    pub duration_scope: &'static str,
    pub configured_shards: usize,
    pub used_shards: usize,
    pub allocated_bytes: usize,
    pub events_recorded: u64,
    pub clock_reads: u64,
    pub denominators: Denominators,
    pub classes: Vec<ClassSnapshot>,
    pub validity: Validity,
}
/// All durations are summed elapsed-library-primitive nanoseconds.
pub const DURATION_SCOPE: &str = "summed-elapsed-library-primitive-ns";

impl PhaseSnapshot {
    pub fn work_count(&self, counter: WorkCounter) -> u64 {
        self.work[counter as usize]
    }
    fn from_collector(c: &Collector) -> Self {
        let mut validity = Validity {
            aborted_events: c.aborted.load(Ordering::Relaxed),
            active_guards: c.active_guards.load(Ordering::Relaxed),
            overflow: c.overflow.load(Ordering::Relaxed),
            clock_anomaly: c.clock_anomaly.load(Ordering::Relaxed),
            domain_mismatch: c.domain_mismatch.load(Ordering::Relaxed),
            valid: true,
        };
        let mut classes = Vec::with_capacity(NUM_CLASSES);
        let load = |cell: &AtomicU64| cell.load(Ordering::Relaxed);
        for (index, def) in CLASSES.iter().enumerate() {
            let mut count = 0u64;
            let mut duration = 0u64;
            let mut outcomes = [0u64; OUTCOME_SLOTS];
            for shard in &c.shards {
                let s = &shard.0;
                count = count.saturating_add(load(&s.counts[index]));
                duration = duration.saturating_add(load(&s.durations[index]));
                for (slot, outcome) in outcomes.iter_mut().enumerate() {
                    *outcome =
                        outcome.saturating_add(load(&s.outcomes[index * OUTCOME_SLOTS + slot]));
                }
            }
            #[cfg(feature = "phase-histograms")]
            let histogram = c.config.histograms.then(|| {
                let mut buckets = [0u64; HISTOGRAM_BUCKETS];
                for shard in &c.shards {
                    if let Some(histograms) = &shard.0.histograms {
                        for (bucket, value) in buckets.iter_mut().enumerate() {
                            *value = value.saturating_add(load(
                                &histograms[index * HISTOGRAM_BUCKETS + bucket],
                            ));
                        }
                    }
                }
                buckets
            });
            #[cfg(not(feature = "phase-histograms"))]
            let histogram = None;
            classes.push(ClassSnapshot {
                name: def.name,
                status: def.status,
                count,
                duration_ns: duration,
                outcomes,
                histogram,
            });
        }
        validity.valid = !(validity.aborted_events > 0
            || validity.active_guards > 0
            || validity.overflow
            || validity.clock_anomaly
            || validity.domain_mismatch);
        Self {
            work: std::array::from_fn(|i| c.work[i].load(Ordering::Relaxed)),
            class_table: CLASS_TABLE,
            coverage: c.config.coverage,
            histogram_enabled: c.config.histograms && cfg!(feature = "phase-histograms"),
            histogram_layout: (c.config.histograms && cfg!(feature = "phase-histograms"))
                .then_some(HISTOGRAM_LAYOUT),
            duration_scope: DURATION_SCOPE,
            configured_shards: c.shards.len(),
            used_shards: if load(&c.events) == 0 {
                0
            } else {
                c.used_shards.load(Ordering::Relaxed) + 1
            },
            allocated_bytes: c.allocated_bytes,
            events_recorded: load(&c.events),
            clock_reads: load(&c.clock_reads),
            denominators: Denominators {
                regular_dispatches: load(&c.denominators.regular_dispatches),
                symlink_dispatches: load(&c.denominators.symlink_dispatches),
                other_dispatches: load(&c.denominators.other_dispatches),
                structural_conclusions: load(&c.denominators.structural_conclusions),
                omitted_comparisons: load(&c.denominators.omitted_comparisons),
            },
            classes,
            validity,
        }
    }

    pub fn class(&self, name: &str) -> Option<&ClassSnapshot> {
        self.classes.iter().find(|c| c.name == name)
    }

    /// Cheap arithmetic invariants any consumer can re-check without trusting
    /// the producer's validity bit: count equals the declared outcome sum,
    /// zero count implies zero duration, and an enabled histogram's buckets
    /// sum to the count. Returns the failed invariant names.
    pub fn arithmetic_failures(&self) -> Vec<&'static str> {
        let mut failures = Vec::new();
        for class in &self.classes {
            let domain = Class::by_name(class.name).map_or(Domain::Operation, Class::domain);
            if class.count != class.outcome_total(domain) {
                failures.push("count_equals_outcomes");
            }
            if class.count == 0 && class.duration_ns != 0 {
                failures.push("zero_count_zero_duration");
            }
            if let Some(histogram) = &class.histogram
                && histogram
                    .iter()
                    .try_fold(0u64, |sum, v| sum.checked_add(*v))
                    != Some(class.count)
            {
                failures.push("histogram_sum");
            }
        }
        failures
    }

    /// Checked merge of two finalized snapshots. Saturating shard sums above
    /// already flagged their snapshot invalid; this merge refuses any wire
    /// value that does not fit `u64` instead of wrapping, and requires
    /// matching table, layout, scope and coverage before merging histograms.
    pub fn merge(&self, other: &Self) -> Result<Self, MergeError> {
        if self.class_table != other.class_table
            || self.coverage != other.coverage
            || self.duration_scope != other.duration_scope
        {
            return Err(MergeError::Incompatible);
        }
        if self.histogram_enabled != other.histogram_enabled
            || self.histogram_layout != other.histogram_layout
        {
            return Err(MergeError::HistogramLayout);
        }
        let checked = |a: u64, b: u64| a.checked_add(b).ok_or(MergeError::Overflow);
        let mut classes = Vec::with_capacity(self.classes.len());
        for (a, b) in self.classes.iter().zip(&other.classes) {
            if a.name != b.name {
                return Err(MergeError::Incompatible);
            }
            let histogram = match (&a.histogram, &b.histogram) {
                (None, None) => None,
                (Some(a), Some(b)) => {
                    let mut merged = [0u64; HISTOGRAM_BUCKETS];
                    for ((m, a), b) in merged.iter_mut().zip(a).zip(b) {
                        *m = checked(*a, *b)?;
                    }
                    Some(merged)
                }
                _ => return Err(MergeError::HistogramLayout),
            };
            let mut outcomes = [0u64; OUTCOME_SLOTS];
            for ((m, a), b) in outcomes.iter_mut().zip(&a.outcomes).zip(&b.outcomes) {
                *m = checked(*a, *b)?;
            }
            classes.push(ClassSnapshot {
                name: a.name,
                status: a.status,
                count: checked(a.count, b.count)?,
                duration_ns: checked(a.duration_ns, b.duration_ns)?,
                outcomes,
                histogram,
            });
        }
        let validity = Validity {
            valid: self.validity.valid && other.validity.valid,
            aborted_events: checked(self.validity.aborted_events, other.validity.aborted_events)?,
            active_guards: self.validity.active_guards + other.validity.active_guards,
            overflow: self.validity.overflow || other.validity.overflow,
            clock_anomaly: self.validity.clock_anomaly || other.validity.clock_anomaly,
            domain_mismatch: self.validity.domain_mismatch || other.validity.domain_mismatch,
        };
        Ok(Self {
            work: {
                let mut values = [0; WORK_COUNTERS.len()];
                for (i, value) in values.iter_mut().enumerate() {
                    *value = if i >= WorkCounter::IdleScratchBytesPeak as usize {
                        self.work[i].max(other.work[i])
                    } else {
                        checked(self.work[i], other.work[i])?
                    };
                }
                values
            },
            class_table: self.class_table,
            coverage: self.coverage,
            histogram_enabled: self.histogram_enabled,
            histogram_layout: self.histogram_layout,
            duration_scope: self.duration_scope,
            configured_shards: self.configured_shards.max(other.configured_shards),
            used_shards: self.used_shards.max(other.used_shards),
            allocated_bytes: self.allocated_bytes.saturating_add(other.allocated_bytes),
            events_recorded: checked(self.events_recorded, other.events_recorded)?,
            clock_reads: checked(self.clock_reads, other.clock_reads)?,
            denominators: Denominators {
                regular_dispatches: checked(
                    self.denominators.regular_dispatches,
                    other.denominators.regular_dispatches,
                )?,
                symlink_dispatches: checked(
                    self.denominators.symlink_dispatches,
                    other.denominators.symlink_dispatches,
                )?,
                other_dispatches: checked(
                    self.denominators.other_dispatches,
                    other.denominators.other_dispatches,
                )?,
                structural_conclusions: checked(
                    self.denominators.structural_conclusions,
                    other.denominators.structural_conclusions,
                )?,
                omitted_comparisons: checked(
                    self.denominators.omitted_comparisons,
                    other.denominators.omitted_comparisons,
                )?,
            },
            classes,
            validity,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum MergeError {
    /// Different class tables, coverage profiles or duration scopes.
    Incompatible,
    /// Different histogram configuration or layout.
    HistogramLayout,
    /// A merged wire value does not fit `u64`.
    Overflow,
}
impl std::fmt::Display for MergeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Incompatible => {
                f.write_str("snapshots have incompatible tables, coverage or scope")
            }
            Self::HistogramLayout => f.write_str("snapshots disagree on histogram layout"),
            Self::Overflow => f.write_str("merged value does not fit u64"),
        }
    }
}
impl std::error::Error for MergeError {}

#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;
