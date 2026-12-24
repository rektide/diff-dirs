//! Built-in Performance & Observability Guard Harness for `SyncStream`.
//!
//! Tracks wall-clock latency (plain release build), Rust global allocation census
//! (separate `--features alloc-measure` build), library observation/walker/scope
//! counters, and a compact `trace` mode designed for `strace` syscall audits.
//!
//! # Build Discipline
//! - Plain release timing:
//!   `cargo run --release --offline -p diff-dirs-perf-operation --bin stream-guard -- run --root .test-agent/stream-guard --rounds 8 --format md`
//! - Separate allocator census (NEVER compare its wall times against timing builds):
//!   `cargo run --release --offline -p diff-dirs-perf-operation --features alloc-measure --bin stream-guard -- run --root .test-agent/stream-guard --rounds 2 --format md`
//! - Syscall trace fixture (for `strace -qq -e trace=%file,ioctl -s 400`):
//!   `cargo run --release --offline -p diff-dirs-perf-operation --bin stream-guard -- trace --root .test-agent/stream-guard`

use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};

use diff_dirs_transfer_sync::{
    CopyPolicy, CreateMode, MirrorEffectPolicy, Progress, PublicationPolicy, ReplaceMode,
    ScopeOptions, StreamLaneSpec, StreamSyncReport, SyncStream, SyncStreamConfig,
};
use diff_dirs_tree_api::observation::{
    Available, DirectoryInput, EarlyHints, NameAdmission, ObservationPolicy, ObserveAll,
    PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides,
    SourceObservation,
};
use diff_dirs_tree_api::{
    Comparison, ComparisonRecipe, CorrespondenceScratch, Demand, Kind, LaneOutcome, LaneSpec,
    ParallelLimits, SideDemands, Step, Walker, WalkerConfig,
};
use serde::Serialize;

const FIXED_MTIME_BASE: u64 = 1_750_000_000;
const FIXED_MTIME_UPDATED: u64 = 1_750_001_000;

/// Counting `#[global_allocator]` enabled ONLY under `--features alloc-measure`.
///
/// Counts Rust global allocation requests, treating `realloc` as one request for
/// the new size while replacing the old live size (matching the frozen cb851f62
/// baseline probes). Never enabled in plain release timing builds.
#[cfg(feature = "alloc-measure")]
mod alloc_measure {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    struct CountingAlloc;

    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static PEAK: AtomicUsize = AtomicUsize::new(0);
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    static BYTES: AtomicUsize = AtomicUsize::new(0);

    #[inline]
    fn record_add(size: usize) {
        REQUESTS.fetch_add(1, Relaxed);
        BYTES.fetch_add(size, Relaxed);
        let prev = LIVE.fetch_add(size, Relaxed);
        PEAK.fetch_max(prev.saturating_add(size), Relaxed);
    }

    unsafe impl GlobalAlloc for CountingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let ptr = unsafe { System.alloc(layout) };
            if !ptr.is_null() {
                record_add(layout.size());
            }
            ptr
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let ptr = unsafe { System.alloc_zeroed(layout) };
            if !ptr.is_null() {
                record_add(layout.size());
            }
            ptr
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            LIVE.fetch_sub(layout.size(), Relaxed);
            unsafe { System.dealloc(ptr, layout) };
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
            if !new_ptr.is_null() {
                LIVE.fetch_sub(layout.size(), Relaxed);
                record_add(new_size);
            }
            new_ptr
        }
    }

    #[global_allocator]
    static GLOBAL: CountingAlloc = CountingAlloc;

    pub fn start() -> usize {
        let live = LIVE.load(Relaxed);
        PEAK.store(live, Relaxed);
        REQUESTS.store(0, Relaxed);
        BYTES.store(0, Relaxed);
        live
    }

    pub fn finish(entry_live: usize) -> super::AllocSample {
        super::AllocSample {
            alloc_requests: REQUESTS.load(Relaxed) as u64,
            requested_bytes: BYTES.load(Relaxed) as u64,
            peak_live_delta: PEAK.load(Relaxed).saturating_sub(entry_live) as u64,
        }
    }
}

/// Convenience `mirror()` facade check on clean benchmarks.
///
/// `diff_dirs_transfer_sync::mirror()` now runs directly on `SyncStream`; this
/// arm verifies zero-overhead parity against the direct `stream_a` arm.
/// (Historical Entry 0–7 pre-retirement baselines remain archived in `cutover-log0.gem4nh.md`.)
mod mirror_facade_check {
    use std::path::Path;

    use diff_dirs_transfer_sync::{CopyPolicy, Progress, mirror};

    pub const LABEL: &str = "mirror_a";

    pub fn run_clean(source: &Path, target: &Path, copy_policy: CopyPolicy) -> Result<(), String> {
        let report = mirror(source, target, copy_policy)
            .map_err(|e| format!("mirror facade failed: {e}"))?;
        if report.completed != Progress::default() {
            return Err(format!(
                "mirror facade reported unexpected work: {:?}",
                report.completed
            ));
        }
        if !report.policy.satisfied {
            return Err("mirror facade did not complete cleanly".to_owned());
        }
        std::hint::black_box(report);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SuiteFilter {
    All,
    Clean,
    CleanWide,
    CleanSharded,
    TinyDir,
    Write,
    Pruned,
    PrunedSlope,
    Dirty,
    DirtyReplaceOnly,
    DirtyCollapseOnly,
    Peers,
}

impl SuiteFilter {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "all" => Ok(Self::All),
            "clean" => Ok(Self::Clean),
            "clean-wide" => Ok(Self::CleanWide),
            "clean-sharded" => Ok(Self::CleanSharded),
            "tiny" | "tiny-dir" => Ok(Self::TinyDir),
            "write" | "fresh-absent" => Ok(Self::Write),
            "pruned" | "pruned-search" => Ok(Self::Pruned),
            "pruned-slope" => Ok(Self::PrunedSlope),
            "dirty" => Ok(Self::Dirty),
            "dirty-replace" => Ok(Self::DirtyReplaceOnly),
            "dirty-collapse" | "collapse" => Ok(Self::DirtyCollapseOnly),
            "peers" | "peer-controls" => Ok(Self::Peers),
            other => Err(format!(
                "unknown --suite value '{other}' (expected: all|clean|clean-wide|clean-sharded|tiny-dir|write|pruned|pruned-slope|dirty|dirty-replace|dirty-collapse|peers)"
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Clean => "clean",
            Self::CleanWide => "clean-wide",
            Self::CleanSharded => "clean-sharded",
            Self::TinyDir => "tiny-dir",
            Self::Write => "write",
            Self::Pruned => "pruned",
            Self::PrunedSlope => "pruned-slope",
            Self::Dirty => "dirty",
            Self::DirtyReplaceOnly => "dirty-replace",
            Self::DirtyCollapseOnly => "dirty-collapse",
            Self::Peers => "peers",
        }
    }

    fn includes_clean_wide(self) -> bool {
        matches!(self, Self::All | Self::Clean | Self::CleanWide)
    }

    fn includes_clean_sharded(self) -> bool {
        matches!(self, Self::All | Self::Clean | Self::CleanSharded)
    }

    fn includes_tiny_dir(self) -> bool {
        matches!(self, Self::All | Self::Clean | Self::TinyDir)
    }

    fn includes_fresh_absent(self) -> bool {
        matches!(self, Self::All | Self::Write)
    }

    fn includes_pruned_search(self) -> bool {
        matches!(self, Self::All | Self::Pruned)
    }

    fn includes_pruned_slope(self) -> bool {
        matches!(self, Self::All | Self::Pruned | Self::PrunedSlope)
    }

    fn includes_dirty_replace(self) -> bool {
        matches!(self, Self::All | Self::Dirty | Self::DirtyReplaceOnly)
    }

    fn includes_dirty_expanded(self) -> bool {
        matches!(self, Self::All | Self::Dirty)
    }

    fn includes_dirty_collapse(self) -> bool {
        matches!(self, Self::All | Self::Dirty | Self::DirtyCollapseOnly)
    }

    fn includes_peers(self) -> bool {
        matches!(self, Self::All | Self::Peers)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputFormat {
    Table,
    Markdown,
    Json,
}

impl OutputFormat {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "table" => Ok(Self::Table),
            "md" | "markdown" => Ok(Self::Markdown),
            "json" => Ok(Self::Json),
            other => Err(format!(
                "unknown --format value '{other}' (expected: table|md|json)"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyPolicyChoice {
    Auto,
    ReflinkRequired,
    CopyOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TraceWorkload {
    Fresh,
    DirtyDirect,
    DirtyStaged,
}

#[derive(Debug)]
enum Command {
    Help,
    Run {
        rounds: usize,
        suite: SuiteFilter,
        format: OutputFormat,
        root: Option<PathBuf>,
        copy_choice: CopyPolicyChoice,
    },
    Trace {
        root: Option<PathBuf>,
        format: OutputFormat,
        copy_choice: CopyPolicyChoice,
        workload: TraceWorkload,
        existing_pair: Option<(PathBuf, PathBuf)>,
    },
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
struct AllocSample {
    alloc_requests: u64,
    requested_bytes: u64,
    peak_live_delta: u64,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
struct AllocSummary {
    alloc_requests: u64,
    requested_bytes: u64,
    peak_live_delta: u64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
struct StreamMetricsSnapshot {
    donor_readdir: u64,
    donor_lstat: u64,
    target_readdir: u64,
    target_lstat: u64,
    route_checks: u64,
    peak_route_nodes: usize,
    peak_live_batches: usize,
    peak_queued_prepared: usize,
    visible_completed: usize,
    files_written: u64,
    files_reflinked: u64,
    files_copied: u64,
    dirs_created: u64,
    dir_chmod_set: u64,
    finished_dirs: usize,
    staging_slots_created: usize,
    slot_probes: u64,
    emitted_members: u64,
}

impl StreamMetricsSnapshot {
    fn from_report(report: &StreamSyncReport) -> Self {
        let mut visible_completed = 0usize;
        let mut files_reflinked = 0u64;
        let mut files_copied = 0u64;
        let mut dirs_created = 0u64;
        let mut dir_chmod_set = 0u64;
        let mut finished_dirs = 0usize;
        let mut staging_slots_created = 0usize;

        for lane in &report.lanes {
            visible_completed += lane.accounting.visible_completed;
            files_reflinked += lane.accounting.progress.files_reflinked;
            files_copied += lane.accounting.progress.files_copied;
            dirs_created += lane.accounting.progress.directories_created;
            dir_chmod_set += lane.accounting.progress.directory_permissions_set;
            finished_dirs += lane.finished_dirs;
            staging_slots_created += lane.accounting.staging_slots_created;
        }

        Self {
            donor_readdir: report.metrics.observation.donor_listings,
            donor_lstat: report.metrics.observation.donor_metadata_acquisitions,
            target_readdir: report.metrics.observation.target_listings,
            target_lstat: report.metrics.observation.target_metadata_acquisitions,
            route_checks: report.metrics.route_checks,
            peak_route_nodes: report.metrics.peak_route_nodes,
            peak_live_batches: report.metrics.peak_live_batches,
            peak_queued_prepared: report
                .peak_queued_prepared
                .max(report.metrics.peak_queued_prepared_batches),
            visible_completed,
            files_written: files_reflinked + files_copied,
            files_reflinked,
            files_copied,
            dirs_created,
            dir_chmod_set,
            finished_dirs,
            staging_slots_created,
            slot_probes: 0,
            emitted_members: 0,
        }
    }

    fn combine_serial(self, next: Self) -> Self {
        Self {
            donor_readdir: self.donor_readdir + next.donor_readdir,
            donor_lstat: self.donor_lstat + next.donor_lstat,
            target_readdir: self.target_readdir + next.target_readdir,
            target_lstat: self.target_lstat + next.target_lstat,
            route_checks: self.route_checks + next.route_checks,
            peak_route_nodes: self.peak_route_nodes.max(next.peak_route_nodes),
            peak_live_batches: self.peak_live_batches.max(next.peak_live_batches),
            peak_queued_prepared: self.peak_queued_prepared.max(next.peak_queued_prepared),
            visible_completed: self.visible_completed + next.visible_completed,
            files_written: self.files_written + next.files_written,
            files_reflinked: self.files_reflinked + next.files_reflinked,
            files_copied: self.files_copied + next.files_copied,
            dirs_created: self.dirs_created + next.dirs_created,
            dir_chmod_set: self.dir_chmod_set + next.dir_chmod_set,
            finished_dirs: self.finished_dirs + next.finished_dirs,
            staging_slots_created: self.staging_slots_created + next.staging_slots_created,
            slot_probes: self.slot_probes + next.slot_probes,
            emitted_members: self.emitted_members + next.emitted_members,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct ArmSummary {
    suite: String,
    arm: String,
    rounds: usize,
    /// `None` in `--features alloc-measure` builds so timing is never mixed with allocator instrumentation.
    median_ms: Option<f64>,
    min_ms: Option<f64>,
    max_ms: Option<f64>,
    wall_us_samples: Vec<u64>,
    observability: Option<StreamMetricsSnapshot>,
    alloc: Option<AllocSummary>,
}

#[derive(Debug, Serialize)]
struct RunMeta {
    build_mode: &'static str,
    alloc_measure: bool,
    suite: &'static str,
    rounds: usize,
    root: String,
    copy_policy: &'static str,
    reflink_supported: bool,
    target_os: &'static str,
    target_arch: &'static str,
}

#[derive(Debug, Serialize)]
struct RunOutput {
    meta: RunMeta,
    results: Vec<ArmSummary>,
}

#[derive(Debug, Serialize)]
struct TraceOutput {
    build_mode: &'static str,
    copy_policy: &'static str,
    reflink_supported: bool,
    target_payload_dir: String,
    observability: StreamMetricsSnapshot,
    alloc: Option<AllocSample>,
}

struct ArmAccumulator {
    suite: String,
    arm: String,
    wall_us: Vec<u64>,
    observability: Option<StreamMetricsSnapshot>,
    allocs: Vec<AllocSample>,
}

impl ArmAccumulator {
    fn new(suite: &str, arm: &str, rounds: usize) -> Self {
        Self {
            suite: suite.to_owned(),
            arm: arm.to_owned(),
            wall_us: Vec::with_capacity(rounds),
            observability: None,
            allocs: Vec::with_capacity(rounds),
        }
    }

    fn record(
        &mut self,
        wall_us: u64,
        obs: Option<StreamMetricsSnapshot>,
        alloc: Option<AllocSample>,
    ) {
        if !cfg!(feature = "alloc-measure") {
            self.wall_us.push(wall_us);
        }
        if let Some(m) = obs {
            self.observability = Some(m);
        }
        if let Some(a) = alloc {
            self.allocs.push(a);
        }
    }

    fn finish(self) -> ArmSummary {
        let (median_ms, min_ms, max_ms) = if self.wall_us.is_empty() {
            (None, None, None)
        } else {
            let mut sorted = self.wall_us.clone();
            sorted.sort_unstable();
            let min = sorted[0] as f64 / 1_000.0;
            let max = sorted[sorted.len() - 1] as f64 / 1_000.0;
            let med = median_u64(&sorted) / 1_000.0;
            (Some(med), Some(min), Some(max))
        };

        let alloc = if self.allocs.is_empty() {
            None
        } else {
            let mut reqs: Vec<u64> = self.allocs.iter().map(|a| a.alloc_requests).collect();
            let mut bytes: Vec<u64> = self.allocs.iter().map(|a| a.requested_bytes).collect();
            reqs.sort_unstable();
            bytes.sort_unstable();
            let peak = self
                .allocs
                .iter()
                .map(|a| a.peak_live_delta)
                .max()
                .unwrap_or(0);
            Some(AllocSummary {
                alloc_requests: median_u64(&reqs).round() as u64,
                requested_bytes: median_u64(&bytes).round() as u64,
                peak_live_delta: peak,
            })
        };

        let rounds = if !self.wall_us.is_empty() {
            self.wall_us.len()
        } else {
            self.allocs.len()
        };

        ArmSummary {
            suite: self.suite,
            arm: self.arm,
            rounds,
            median_ms,
            min_ms,
            max_ms,
            wall_us_samples: self.wall_us,
            observability: self.observability,
            alloc,
        }
    }
}

fn median_u64(sorted: &[u64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        sorted[n / 2] as f64
    } else {
        (sorted[n / 2 - 1] as f64 + sorted[n / 2] as f64) / 2.0
    }
}

fn measure_invocation<T, F>(f: F) -> Result<(T, u64, Option<AllocSample>), String>
where
    F: FnOnce() -> Result<T, String>,
{
    #[cfg(feature = "alloc-measure")]
    let entry_live = alloc_measure::start();
    let start = Instant::now();
    let value = f()?;
    let wall_us = start.elapsed().as_micros() as u64;
    #[cfg(feature = "alloc-measure")]
    let alloc = Some(alloc_measure::finish(entry_live));
    #[cfg(not(feature = "alloc-measure"))]
    let alloc = None;
    Ok((value, wall_us, alloc))
}

fn create_temp_root(root: Option<&Path>) -> Result<(PathBuf, tempfile::TempDir), String> {
    let base = match root {
        Some(dir) => {
            fs::create_dir_all(dir)
                .map_err(|e| format!("failed to create --root '{}': {e}", dir.display()))?;
            dir.to_path_buf()
        }
        None => env::temp_dir(),
    };
    let temp = tempfile::Builder::new()
        .prefix("stream-guard-")
        .tempdir_in(&base)
        .map_err(|e| format!("failed to create temp dir in '{}': {e}", base.display()))?;
    Ok((base, temp))
}

fn probe_reflink_support(base: &Path) -> Result<bool, String> {
    let probe_dir = tempfile::Builder::new()
        .prefix("reflink-probe-")
        .tempdir_in(base)
        .map_err(|e| format!("failed to create reflink probe dir: {e}"))?;
    let src = probe_dir.path().join("s");
    let dst = probe_dir.path().join("a");
    fs::create_dir_all(&src).map_err(|e| format!("probe mkdir s: {e}"))?;
    fs::create_dir_all(&dst).map_err(|e| format!("probe mkdir a: {e}"))?;
    fs::write(src.join("one"), b"1").map_err(|e| format!("probe write: {e}"))?;

    let opts = ScopeOptions {
        copy_policy: CopyPolicy::ReflinkRequired,
        ..Default::default()
    };
    let stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &src,
        vec![StreamLaneSpec::writer(&dst, opts)],
        SyncStreamConfig::default(),
    )
    .map_err(|e| format!("probe bind failed: {e}"))?;
    let report = stream
        .run_to_completion()
        .map_err(|e| format!("probe run failed: {e}"))?;
    let supported = report.lanes.len() == 1
        && report.lanes[0].outcome == LaneOutcome::Completed
        && report.lanes[0].accounting.progress.files_reflinked == 1;
    Ok(supported)
}

fn resolve_copy_policy(
    choice: CopyPolicyChoice,
    reflink_supported: bool,
) -> Result<(CopyPolicy, &'static str), String> {
    match choice {
        CopyPolicyChoice::Auto => Ok((CopyPolicy::ReflinkOrCopy, "ReflinkOrCopy")),
        CopyPolicyChoice::CopyOnly => Ok((CopyPolicy::Copy, "Copy")),
        CopyPolicyChoice::ReflinkRequired => {
            if !reflink_supported {
                return Err(
                    "--reflink-required specified, but reflink probe failed on the selected --root filesystem (use a Btrfs/XFS CoW directory like --root .test-agent/stream-guard)"
                        .to_owned(),
                );
            }
            Ok((CopyPolicy::ReflinkRequired, "ReflinkRequired"))
        }
    }
}

fn run_stream_once<P>(
    obs_policy: P,
    effect_policy: MirrorEffectPolicy,
    source: &Path,
    targets: &[&Path],
    copy_policy: CopyPolicy,
) -> Result<(StreamSyncReport, StreamMetricsSnapshot), String>
where
    P: ObservationPolicy,
{
    run_stream_with_config(
        obs_policy,
        effect_policy,
        source,
        targets,
        copy_policy,
        SyncStreamConfig::default(),
    )
}

fn run_stream_with_config<P>(
    obs_policy: P,
    effect_policy: MirrorEffectPolicy,
    source: &Path,
    targets: &[&Path],
    copy_policy: CopyPolicy,
    config: SyncStreamConfig,
) -> Result<(StreamSyncReport, StreamMetricsSnapshot), String>
where
    P: ObservationPolicy,
{
    let lanes = targets
        .iter()
        .map(|target| {
            StreamLaneSpec::writer(
                *target,
                ScopeOptions {
                    copy_policy,
                    ..Default::default()
                },
            )
        })
        .collect();
    let report = SyncStream::bind(obs_policy, effect_policy, source, lanes, config)
        .map_err(|e| format!("SyncStream::bind failed: {e}"))?
        .run_to_completion()
        .map_err(|e| format!("SyncStream::run_to_completion failed: {e}"))?;
    let metrics = StreamMetricsSnapshot::from_report(&report);
    Ok((report, metrics))
}

// ============================================================================
// Suite 1 & 2: clean-wide (1 x 8,192) and clean-sharded (1,024 x 8)
// ============================================================================

fn verify_clean_report(
    report: &StreamSyncReport,
    dirs: usize,
    total_files: usize,
) -> Result<(), String> {
    let expected_listings = (dirs + 1) as u64;
    let expected_stats = (dirs + total_files) as u64;
    if report.metrics.observation.donor_listings != expected_listings {
        return Err(format!(
            "expected {expected_listings} donor listings, got {}",
            report.metrics.observation.donor_listings
        ));
    }
    if report.metrics.observation.donor_metadata_acquisitions != expected_stats {
        return Err(format!(
            "expected {expected_stats} donor metadata acquisitions, got {}",
            report.metrics.observation.donor_metadata_acquisitions
        ));
    }
    for lane in &report.lanes {
        if lane.outcome != LaneOutcome::Completed {
            return Err(format!(
                "lane {} did not complete: {:?}",
                lane.lane, lane.outcome
            ));
        }
        if lane.accounting.progress != Progress::default() {
            return Err(format!(
                "lane {} reported unexpected writes on clean tree: {:?}",
                lane.lane, lane.accounting.progress
            ));
        }
        if lane.finished_dirs != dirs + 1 {
            return Err(format!(
                "lane {} expected {} finishes, got {}",
                lane.lane,
                dirs + 1,
                lane.finished_dirs
            ));
        }
    }
    Ok(())
}

fn run_clean_suite(
    base: &Path,
    suite_name: &str,
    dirs: usize,
    total_files: usize,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    let fixture = tempfile::Builder::new()
        .prefix(&format!("{suite_name}-"))
        .tempdir_in(base)
        .map_err(|e| format!("{suite_name} tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let a = fixture.path().join("a");
    let b = fixture.path().join("b");
    let files_per_dir = total_files / dirs;
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);

    for root in [&s, &a, &b] {
        for i in 0..dirs {
            let dir = root.join(format!("pkg-{i:04}"));
            fs::create_dir_all(&dir).map_err(|e| format!("{suite_name} mkdir: {e}"))?;
            for j in 0..files_per_dir {
                let file = fs::File::create(dir.join(format!("file-{j:04}")))
                    .map_err(|e| format!("{suite_name} create: {e}"))?;
                file.set_modified(mtime)
                    .map_err(|e| format!("{suite_name} set_modified: {e}"))?;
            }
        }
    }

    let prefetch_pool = std::sync::Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .map_err(|e| format!("{suite_name} rayon pool: {e}"))?,
    );
    let include_walker_parallel = dirs > 1;

    let mut accs = vec![
        ArmAccumulator::new(suite_name, mirror_facade_check::LABEL, rounds),
        ArmAccumulator::new(suite_name, "stream_a", rounds),
        ArmAccumulator::new(suite_name, "stream_ab", rounds),
        ArmAccumulator::new(suite_name, "stream_serial_ab", rounds),
    ];
    if include_walker_parallel {
        accs.push(ArmAccumulator::new(
            suite_name,
            "clean-sharded-parallel",
            rounds,
        ));
    }
    let arm_count = accs.len();

    let invoke_arm = |arm_idx: usize| -> Result<Option<StreamMetricsSnapshot>, String> {
        match arm_idx {
            0 => {
                mirror_facade_check::run_clean(&s, &a, copy_policy)?;
                Ok(None)
            }
            1 => {
                let (report, snap) = run_stream_once(
                    ObserveAll::including_one_sided(),
                    MirrorEffectPolicy::default(),
                    &s,
                    &[&a],
                    copy_policy,
                )?;
                verify_clean_report(&report, dirs, total_files)?;
                black_box(report);
                Ok(Some(snap))
            }
            2 => {
                let (report, snap) = run_stream_once(
                    ObserveAll::including_one_sided(),
                    MirrorEffectPolicy::default(),
                    &s,
                    &[&a, &b],
                    copy_policy,
                )?;
                verify_clean_report(&report, dirs, total_files)?;
                black_box(report);
                Ok(Some(snap))
            }
            3 => {
                let (r1, s1) = run_stream_once(
                    ObserveAll::including_one_sided(),
                    MirrorEffectPolicy::default(),
                    &s,
                    &[&a],
                    copy_policy,
                )?;
                verify_clean_report(&r1, dirs, total_files)?;
                black_box(r1);
                let (r2, s2) = run_stream_once(
                    ObserveAll::including_one_sided(),
                    MirrorEffectPolicy::default(),
                    &s,
                    &[&b],
                    copy_policy,
                )?;
                verify_clean_report(&r2, dirs, total_files)?;
                black_box(r2);
                Ok(Some(s1.combine_serial(s2)))
            }
            _ => {
                let limits = ParallelLimits::for_pool(&prefetch_pool);
                let mut walker: Walker<ObserveAll, (), ()> = Walker::bind_roots_with_config(
                    ObserveAll::including_one_sided(),
                    &s,
                    vec![LaneSpec::new(&a)],
                    WalkerConfig::default()
                        .with_prefetch_in_pool(limits, std::sync::Arc::clone(&prefetch_pool)),
                )
                .map_err(|e| format!("clean-sharded-parallel bind failed: {e}"))?;
                let mut finished_dirs = 0usize;
                while let Some(step) = walker
                    .next_step()
                    .map_err(|e| format!("clean-sharded-parallel step failed: {e}"))?
                {
                    match step {
                        Step::Group(visit) => {
                            if let Some(obs) = visit.lane(0) {
                                for idx in 0..obs.len() {
                                    let summary = obs.entry_summary(idx);
                                    if !summary.omitted && summary.comparison != Comparison::Equal {
                                        return Err(format!(
                                            "clean-sharded-parallel observed unexpected non-equal entry: {:?}",
                                            summary.comparison
                                        ));
                                    }
                                }
                            }
                            visit.commit_default();
                        }
                        Step::Finish(_) => {
                            finished_dirs += 1;
                        }
                        Step::Cleanup(c) => {
                            return Err(format!(
                                "clean-sharded-parallel unexpected cleanup: {}",
                                c.primary_error
                            ));
                        }
                    }
                }
                if walker.lane_outcome(0) != Some(&LaneOutcome::Completed) {
                    return Err(format!(
                        "clean-sharded-parallel did not complete: {:?}",
                        walker.lane_outcome(0)
                    ));
                }
                let m = walker.metrics();
                let expected_listings = (dirs + 1) as u64;
                let expected_stats = (dirs + total_files) as u64;
                if m.observation.donor_listings != expected_listings
                    || m.observation.target_listings != expected_listings
                    || m.observation.donor_metadata_acquisitions != expected_stats
                    || m.observation.target_metadata_acquisitions != expected_stats
                {
                    return Err(format!(
                        "clean-sharded-parallel counter mismatch: donor={}/{} target={}/{}",
                        m.observation.donor_listings,
                        m.observation.donor_metadata_acquisitions,
                        m.observation.target_listings,
                        m.observation.target_metadata_acquisitions
                    ));
                }
                if finished_dirs != dirs + 1 {
                    return Err(format!(
                        "clean-sharded-parallel expected {} finishes, got {finished_dirs}",
                        dirs + 1
                    ));
                }
                if m.prefetch.peak_outstanding > limits.max_directory_jobs.get()
                    || m.prefetch.peak_speculative > limits.max_speculative_directories
                    || m.prefetch.peak_buffered > limits.max_speculative_directories + 1
                    || m.prefetch.cache_hits == 0
                {
                    return Err(format!(
                        "clean-sharded-parallel prefetch bounds violation: {:?}",
                        m.prefetch
                    ));
                }
                let snap = StreamMetricsSnapshot {
                    donor_readdir: m.observation.donor_listings,
                    donor_lstat: m.observation.donor_metadata_acquisitions,
                    target_readdir: m.observation.target_listings,
                    target_lstat: m.observation.target_metadata_acquisitions,
                    route_checks: m.route_checks,
                    peak_route_nodes: m.peak_route_nodes,
                    peak_live_batches: m.peak_live_batches,
                    peak_queued_prepared: m.peak_queued_prepared_batches,
                    visible_completed: 0,
                    files_written: 0,
                    files_reflinked: 0,
                    files_copied: 0,
                    dirs_created: 0,
                    dir_chmod_set: 0,
                    finished_dirs,
                    staging_slots_created: 0,
                    slot_probes: 0,
                    emitted_members: 0,
                };
                black_box(walker);
                Ok(Some(snap))
            }
        }
    };

    // 1 untimed warmup per arm.
    for arm_idx in 0..arm_count {
        let _ = invoke_arm(arm_idx)?;
    }

    // Cyclically rotated timed rounds.
    for r in 0..rounds {
        for pos in 0..arm_count {
            let arm_idx = (r + pos) % arm_count;
            let (obs, wall_us, alloc) = measure_invocation(|| invoke_arm(arm_idx))?;
            accs[arm_idx].record(wall_us, obs, alloc);
        }
    }

    Ok(accs.into_iter().map(ArmAccumulator::finish).collect())
}

// ============================================================================
// Suite 3: fresh-absent (256 dirs x 8 one-byte files = 2,048 files)
// ============================================================================

fn run_fresh_absent_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const DIRS: usize = 256;
    const FILES_PER_DIR: usize = 8;
    const TOTAL_FILES: u64 = (DIRS * FILES_PER_DIR) as u64;
    const EXPECTED_DIRS_CREATED: u64 = (DIRS + 1) as u64; // payload + 256 subdirs

    let fixture = tempfile::Builder::new()
        .prefix("fresh-absent-")
        .tempdir_in(base)
        .map_err(|e| format!("fresh-absent tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let payload = s.join("payload");
    fs::create_dir_all(&payload).map_err(|e| format!("fresh-absent mkdir payload: {e}"))?;
    for d in 0..DIRS {
        let sub = payload.join(format!("d-{d:03}"));
        fs::create_dir(&sub).map_err(|e| format!("fresh-absent mkdir sub: {e}"))?;
        for f in 0..FILES_PER_DIR {
            fs::write(sub.join(format!("f-{f:02}")), b"x")
                .map_err(|e| format!("fresh-absent write: {e}"))?;
        }
    }

    let pool = std::sync::Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .map_err(|e| format!("fresh-absent rayon pool: {e}"))?,
    );

    let mut accs = [
        ArmAccumulator::new("fresh-absent", "stream_visible_direct", rounds),
        ArmAccumulator::new("fresh-absent", "stream_private_tier2", rounds),
        ArmAccumulator::new("fresh-absent", "stream_private_tier1", rounds),
        ArmAccumulator::new("fresh-absent", "fresh-absent-parallel", rounds),
        ArmAccumulator::new("fresh-absent", "fresh-private-parallel", rounds),
    ];

    let arm_specs = [
        (PublicationPolicy::VisibleDirect, 0o755u32, 0usize, false),
        (PublicationPolicy::PreferPrivate, 0o755u32, 1usize, false),
        (PublicationPolicy::PreferPrivate, 0o700u32, 1usize, false),
        (PublicationPolicy::VisibleDirect, 0o755u32, 0usize, true),
        (PublicationPolicy::PreferPrivate, 0o755u32, 1usize, true),
    ];

    let mut run_seq = 0usize;
    let mut run_one = |arm_idx: usize, record_sample: bool| -> Result<(), String> {
        let (pub_policy, parent_mode, expected_slots, use_parallel) = arm_specs[arm_idx];
        let target = fixture.path().join(format!("target-{run_seq}"));
        run_seq += 1;
        fs::create_dir(&target).map_err(|e| format!("fresh-absent mkdir target: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(parent_mode))
                .map_err(|e| format!("fresh-absent chmod target: {e}"))?;
        }

        let cfg = if use_parallel {
            SyncStreamConfig::default().with_parallel_leaf_pool(std::sync::Arc::clone(&pool))
        } else {
            SyncStreamConfig::default()
        };

        let ((report, snap), wall_us, alloc) = measure_invocation(|| {
            run_stream_with_config(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default().with_publication_policy(pub_policy),
                &s,
                &[&target],
                copy_policy,
                cfg,
            )
        })?;

        // Assertions outside timing.
        if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
            return Err(format!(
                "fresh-absent ({:?}) failed: {:?}",
                pub_policy,
                report.lanes.first().map(|l| &l.outcome)
            ));
        }
        if snap.files_written != TOTAL_FILES {
            return Err(format!(
                "fresh-absent expected {TOTAL_FILES} files_written, got {}",
                snap.files_written
            ));
        }
        if snap.dirs_created != EXPECTED_DIRS_CREATED {
            return Err(format!(
                "fresh-absent expected {EXPECTED_DIRS_CREATED} dirs_created, got {}",
                snap.dirs_created
            ));
        }
        if snap.target_readdir != 1 || snap.target_lstat != 0 {
            return Err(format!(
                "fresh-absent expected target_readdir=1 target_lstat=0, got {}/{}",
                snap.target_readdir, snap.target_lstat
            ));
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if snap.staging_slots_created != expected_slots {
            return Err(format!(
                "fresh-absent ({:?}/0{:o}) expected {expected_slots} staging_slots_created, got {}",
                pub_policy, parent_mode, snap.staging_slots_created
            ));
        }
        let leftover = fs::read_dir(&target)
            .map_err(|e| format!("fresh-absent readdir target: {e}"))?
            .filter_map(Result::ok)
            .filter(|e| e.file_name().as_encoded_bytes().starts_with(b".diff-dirs-"))
            .count();
        if leftover != 0 {
            return Err(format!(
                "fresh-absent left {leftover} stage artifacts behind"
            ));
        }
        drop(report);
        fs::remove_dir_all(&target).map_err(|e| format!("fresh-absent cleanup target: {e}"))?;

        if record_sample {
            accs[arm_idx].record(wall_us, Some(snap), alloc);
        }
        Ok(())
    };

    // 1 untimed warmup per arm.
    for arm_idx in 0..arm_specs.len() {
        run_one(arm_idx, false)?;
    }

    // Cyclically rotated timed rounds.
    for r in 0..rounds {
        for pos in 0..arm_specs.len() {
            let arm_idx = (r + pos) % arm_specs.len();
            run_one(arm_idx, true)?;
        }
    }

    Ok(accs.into_iter().map(ArmAccumulator::finish).collect())
}

// ============================================================================
// Suite 4: pruned-search (512 pruned siblings + 32 selected payload files)
// ============================================================================

struct PrunedSearchPolicy;

impl ObservationPolicy for PrunedSearchPolicy {
    type Context = bool; // true once inside `payload`

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<bool>, PolicyError> {
        let sides = Sides {
            source: root.source_kind == Some(Kind::Directory),
            target: root.target_kind == Some(Kind::Directory),
        };
        if sides.any() {
            Ok(RootAdmission::Enter {
                context: false,
                sides,
            })
        } else {
            Ok(RootAdmission::Prune)
        }
    }

    fn names(
        &self,
        in_payload: &bool,
        _parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        if *in_payload || name == OsStr::new("payload") {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(
        &self,
        in_payload: &bool,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<bool>, PolicyError> {
        let src_dir = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        );
        let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
        let src_present = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(_))
        );
        let tgt_present = matches!(input.target_kind, Available::Present(_));

        let demands = SideDemands {
            source: Demand {
                attributes: src_present,
                literal_link: false,
                xattrs: None,
            },
            target: Demand {
                attributes: tgt_present,
                literal_link: false,
                xattrs: None,
            },
        };
        let mut decision = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
        if src_dir || tgt_dir {
            let child_in_payload = *in_payload || input.name == OsStr::new("payload");
            decision = decision.with_descent(
                Sides {
                    source: src_dir,
                    target: tgt_dir,
                },
                child_in_payload,
            );
        }
        Ok(decision)
    }
}

fn run_pruned_search_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const PRUNED_SRC_DIRS: usize = 255;
    const PRUNED_FILES: usize = 255;
    const PAYLOAD_FILES: usize = 32;
    // Total top-level pruned siblings: .git + .jj + 255 src-* dirs + 255 unmatched-* files = 512.

    let fixture = tempfile::Builder::new()
        .prefix("pruned-search-")
        .tempdir_in(base)
        .map_err(|e| format!("pruned-search tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let a = fixture.path().join("a");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);

    for root in [&s, &a] {
        fs::create_dir_all(root).map_err(|e| format!("pruned-search mkdir root: {e}"))?;
        // Administrative dirs (.git, .jj) with nested contents that MUST NOT be visited.
        for admin in [".git", ".jj"] {
            let adir = root.join(admin);
            fs::create_dir(&adir).map_err(|e| format!("pruned-search mkdir {admin}: {e}"))?;
            for leaf in ["HEAD", "config", "index", "state"] {
                fs::write(adir.join(leaf), b"admin")
                    .map_err(|e| format!("pruned-search write admin: {e}"))?;
            }
        }
        // 255 pruned sibling directories.
        for i in 0..PRUNED_SRC_DIRS {
            let sdir = root.join(format!("src-{i:03}"));
            fs::create_dir(&sdir).map_err(|e| format!("pruned-search mkdir src: {e}"))?;
            fs::write(sdir.join("lib.rs"), b"pub fn x() {}")
                .map_err(|e| format!("pruned-search write lib.rs: {e}"))?;
            fs::write(sdir.join("mod.rs"), b"mod x;")
                .map_err(|e| format!("pruned-search write mod.rs: {e}"))?;
        }
        // 255 pruned sibling regular files.
        for i in 0..PRUNED_FILES {
            fs::write(root.join(format!("unmatched-{i:03}")), b"skip")
                .map_err(|e| format!("pruned-search write unmatched: {e}"))?;
        }
        // 1 selected payload directory with 32 clean files.
        let pdir = root.join("payload");
        fs::create_dir(&pdir).map_err(|e| format!("pruned-search mkdir payload: {e}"))?;
        for i in 0..PAYLOAD_FILES {
            let path = pdir.join(format!("f-{i:02}"));
            fs::write(&path, b"p").map_err(|e| format!("pruned-search write payload: {e}"))?;
            let f =
                fs::File::open(&path).map_err(|e| format!("pruned-search open payload: {e}"))?;
            f.set_modified(mtime)
                .map_err(|e| format!("pruned-search mtime: {e}"))?;
        }
    }

    let mut acc = ArmAccumulator::new("pruned-search", "stream_pruned_a", rounds);

    for iter in 0..=rounds {
        let ((report, snap), wall_us, alloc) = measure_invocation(|| {
            run_stream_once(
                PrunedSearchPolicy,
                MirrorEffectPolicy::default(),
                &s,
                &[&a],
                copy_policy,
            )
        })?;

        if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
            return Err(format!(
                "pruned-search failed: {:?}",
                report.lanes.first().map(|l| &l.outcome)
            ));
        }
        if report.lanes[0].accounting.progress != Progress::default() {
            return Err(format!(
                "pruned-search expected zero writes, got {:?}",
                report.lanes[0].accounting.progress
            ));
        }
        let expected_stats = (PAYLOAD_FILES + 1) as u64; // `payload` dir + 32 files; 0 stats on the 512 pruned siblings!
        if snap.donor_readdir != 2 || snap.target_readdir != 2 {
            return Err(format!(
                "pruned-search expected 2/2 readdirs, got {}/{}",
                snap.donor_readdir, snap.target_readdir
            ));
        }
        if snap.donor_lstat != expected_stats || snap.target_lstat != expected_stats {
            return Err(format!(
                "pruned-search expected {expected_stats}/{expected_stats} lstats (0 on 512 pruned siblings), got {}/{}",
                snap.donor_lstat, snap.target_lstat
            ));
        }
        black_box(report);

        if iter > 0 {
            acc.record(wall_us, Some(snap), alloc);
        }
    }

    Ok(vec![acc.finish()])
}

// ============================================================================
// Suite 4b: pruned-slope (rejected sibling width 64 / 512 / 4096 at fixed 32 admitted entries)
// ============================================================================

fn build_pruned_slope_fixture(
    base: &Path,
    rejected_width: usize,
    admitted_files: usize,
) -> Result<(tempfile::TempDir, PathBuf, PathBuf), String> {
    let fixture = tempfile::Builder::new()
        .prefix(&format!("pruned-slope-{rejected_width}-"))
        .tempdir_in(base)
        .map_err(|e| format!("pruned-slope-{rejected_width} tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let a = fixture.path().join("a");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);

    let half = rejected_width / 2;
    let src_dirs = half.saturating_sub(1); // + .git + .jj = half dirs
    let unmatched_files = rejected_width - 2 - src_dirs;

    for root in [&s, &a] {
        fs::create_dir_all(root).map_err(|e| format!("pruned-slope mkdir root: {e}"))?;
        for admin in [".git", ".jj"] {
            let adir = root.join(admin);
            fs::create_dir(&adir).map_err(|e| format!("pruned-slope mkdir {admin}: {e}"))?;
            fs::write(adir.join("HEAD"), b"admin")
                .map_err(|e| format!("pruned-slope write admin: {e}"))?;
        }
        for i in 0..src_dirs {
            let sdir = root.join(format!("src-{i:04}"));
            fs::create_dir(&sdir).map_err(|e| format!("pruned-slope mkdir src: {e}"))?;
        }
        for i in 0..unmatched_files {
            fs::write(root.join(format!("unmatched-{i:04}")), b"skip")
                .map_err(|e| format!("pruned-slope write unmatched: {e}"))?;
        }
        let pdir = root.join("payload");
        fs::create_dir(&pdir).map_err(|e| format!("pruned-slope mkdir payload: {e}"))?;
        for i in 0..admitted_files {
            let path = pdir.join(format!("f-{i:02}"));
            fs::write(&path, b"p").map_err(|e| format!("pruned-slope write payload: {e}"))?;
            let f = fs::File::open(&path).map_err(|e| format!("pruned-slope open payload: {e}"))?;
            f.set_modified(mtime)
                .map_err(|e| format!("pruned-slope mtime: {e}"))?;
        }
    }

    Ok((fixture, s, a))
}

fn run_pruned_slope_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const ADMITTED_FILES: usize = 32;
    const WIDTHS: [usize; 3] = [64, 512, 4096];

    let mut fixtures = Vec::with_capacity(WIDTHS.len());
    let mut accs = Vec::with_capacity(WIDTHS.len());
    for &w in &WIDTHS {
        fixtures.push(build_pruned_slope_fixture(base, w, ADMITTED_FILES)?);
        accs.push(ArmAccumulator::new(
            "pruned-slope",
            &format!("reject_{w}"),
            rounds,
        ));
    }

    let invoke_arm = |arm_idx: usize| -> Result<Option<StreamMetricsSnapshot>, String> {
        let (_, ref s, ref a) = fixtures[arm_idx];
        let (report, snap) = run_stream_once(
            PrunedSearchPolicy,
            MirrorEffectPolicy::default(),
            s,
            &[a.as_path()],
            copy_policy,
        )?;
        if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
            return Err(format!(
                "pruned-slope ({}) failed: {:?}",
                WIDTHS[arm_idx],
                report.lanes.first().map(|l| &l.outcome)
            ));
        }
        let expected_stats = (ADMITTED_FILES + 1) as u64;
        if snap.donor_readdir != 2
            || snap.target_readdir != 2
            || snap.donor_lstat != expected_stats
            || snap.target_lstat != expected_stats
        {
            return Err(format!(
                "pruned-slope ({}) unexpected counters: donor={}/{} target={}/{}",
                WIDTHS[arm_idx],
                snap.donor_readdir,
                snap.donor_lstat,
                snap.target_readdir,
                snap.target_lstat
            ));
        }
        black_box(report);
        Ok(Some(snap))
    };

    for arm_idx in 0..WIDTHS.len() {
        let _ = invoke_arm(arm_idx)?;
    }
    for r in 0..rounds {
        for pos in 0..WIDTHS.len() {
            let arm_idx = (r + pos) % WIDTHS.len();
            let (obs, wall_us, alloc) = measure_invocation(|| invoke_arm(arm_idx))?;
            accs[arm_idx].record(wall_us, obs, alloc);
        }
    }

    Ok(accs.into_iter().map(ArmAccumulator::finish).collect())
}

// ============================================================================
// Suite 4c: tiny-dir control (1 dir x 4 clean files)
// ============================================================================

fn run_tiny_dir_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const FILES: usize = 4;
    let fixture = tempfile::Builder::new()
        .prefix("tiny-dir-")
        .tempdir_in(base)
        .map_err(|e| format!("tiny-dir tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let a = fixture.path().join("a");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
    for root in [&s, &a] {
        fs::create_dir_all(root).map_err(|e| format!("tiny-dir mkdir: {e}"))?;
        for i in 0..FILES {
            let path = root.join(format!("f-{i}"));
            fs::write(&path, b"tiny").map_err(|e| format!("tiny-dir write: {e}"))?;
            let f = fs::File::open(&path).map_err(|e| format!("tiny-dir open: {e}"))?;
            f.set_modified(mtime)
                .map_err(|e| format!("tiny-dir mtime: {e}"))?;
        }
    }

    let mut acc = ArmAccumulator::new("tiny-dir", "stream_a", rounds);
    for iter in 0..=rounds {
        let ((report, snap), wall_us, alloc) = measure_invocation(|| {
            run_stream_once(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default(),
                &s,
                &[&a],
                copy_policy,
            )
        })?;
        if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
            return Err(format!(
                "tiny-dir failed: {:?}",
                report.lanes.first().map(|l| &l.outcome)
            ));
        }
        if snap.donor_readdir != 1
            || snap.target_readdir != 1
            || snap.donor_lstat != FILES as u64
            || snap.target_lstat != FILES as u64
        {
            return Err(format!(
                "tiny-dir unexpected counters: donor={}/{} target={}/{}",
                snap.donor_readdir, snap.donor_lstat, snap.target_readdir, snap.target_lstat
            ));
        }
        black_box(report);
        if iter > 0 {
            acc.record(wall_us, Some(snap), alloc);
        }
    }
    Ok(vec![acc.finish()])
}

// ============================================================================
// Suite 6: peer-sparse-20 (20 nearly disjoint trees) & peer-dense-20 (20 identical trees)
// ============================================================================

struct PeerCensusPolicy;

impl ObservationPolicy for PeerCensusPolicy {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        if root.target_kind == Some(Kind::Directory) {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        } else {
            Ok(RootAdmission::Prune)
        }
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let tgt_present = matches!(input.target_kind, Available::Present(_));
        let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
        let mut decision = ShapeDecision::compare(
            ComparisonRecipe::stat_key(),
            SideDemands {
                source: Demand::NONE,
                target: Demand {
                    attributes: tgt_present,
                    literal_link: false,
                    xattrs: None,
                },
            },
        );
        if tgt_dir {
            decision = decision.with_descent(Sides::TARGET_ONLY, ());
        }
        Ok(decision)
    }
}

fn run_peer_control_once(
    peers: &[PathBuf],
    expected_files_per_peer: usize,
) -> Result<StreamMetricsSnapshot, String> {
    let specs: Vec<LaneSpec<(), ()>> = peers.iter().map(LaneSpec::new).collect();
    let mut walker: Walker<PeerCensusPolicy, (), ()> = Walker::bind_peers_with_config(
        PeerCensusPolicy,
        specs,
        WalkerConfig {
            input: DirectoryInput::TargetCensus,
            ..WalkerConfig::default()
        },
    )
    .map_err(|e| format!("peer control bind failed: {e}"))?;

    let mut scratch = CorrespondenceScratch::new();
    let mut finished_dirs = 0usize;
    let mut entries_seen = 0usize;
    while let Some(step) = walker
        .next_step()
        .map_err(|e| format!("peer control step failed: {e}"))?
    {
        match step {
            Step::Group(visit) => {
                let participating = visit.participating_lanes();
                {
                    let mut rows = visit.correspondences_with(&participating, &mut scratch);
                    while let Some(row) = rows.next_row() {
                        for (_lane, entry) in row.members() {
                            black_box(entry.name);
                            entries_seen += 1;
                        }
                    }
                }
                visit
                    .try_commit_default()
                    .map_err(|e| format!("peer control commit failed: {e}"))?;
            }
            Step::Finish(_) => {
                finished_dirs += 1;
            }
            Step::Cleanup(c) => {
                return Err(format!(
                    "peer control unexpected cleanup: {}",
                    c.primary_error
                ));
            }
        }
    }

    let n = peers.len();
    for lane_id in 0..n {
        if walker.lane_outcome(lane_id) != Some(&LaneOutcome::Completed) {
            return Err(format!(
                "peer lane {lane_id} did not complete: {:?}",
                walker.lane_outcome(lane_id)
            ));
        }
    }
    let m = walker.metrics();
    let expected_listings = (n * 2) as u64;
    let expected_stats = (n * (1 + expected_files_per_peer)) as u64;
    if m.observation.donor_listings != 0
        || m.observation.donor_metadata_acquisitions != 0
        || m.observation.target_listings != expected_listings
        || m.observation.target_metadata_acquisitions != expected_stats
    {
        return Err(format!(
            "peer control counter mismatch: donor={}/{} target={}/{} (expected 0/0 and {expected_listings}/{expected_stats})",
            m.observation.donor_listings,
            m.observation.donor_metadata_acquisitions,
            m.observation.target_listings,
            m.observation.target_metadata_acquisitions
        ));
    }
    if finished_dirs != n * 2
        || entries_seen != n * (1 + expected_files_per_peer)
        || scratch.emitted_members() as usize != entries_seen
    {
        return Err(format!(
            "peer control finish/entry mismatch: finished={finished_dirs} entries={entries_seen} emitted={}",
            scratch.emitted_members()
        ));
    }
    let snap = StreamMetricsSnapshot {
        donor_readdir: m.observation.donor_listings,
        donor_lstat: m.observation.donor_metadata_acquisitions,
        target_readdir: m.observation.target_listings,
        target_lstat: m.observation.target_metadata_acquisitions,
        route_checks: m.route_checks,
        peak_route_nodes: m.peak_route_nodes,
        peak_live_batches: m.peak_live_batches,
        peak_queued_prepared: m.peak_queued_prepared_batches,
        visible_completed: 0,
        files_written: 0,
        files_reflinked: 0,
        files_copied: 0,
        dirs_created: 0,
        dir_chmod_set: 0,
        finished_dirs,
        staging_slots_created: 0,
        slot_probes: scratch.slot_probes(),
        emitted_members: scratch.emitted_members(),
    };
    black_box((walker, scratch));
    Ok(snap)
}

fn run_peer_controls_suite(base: &Path, rounds: usize) -> Result<Vec<ArmSummary>, String> {
    const PEERS: usize = 20;
    const FILES_PER_PEER: usize = 18;

    let fixture = tempfile::Builder::new()
        .prefix("peer-controls-")
        .tempdir_in(base)
        .map_err(|e| format!("peer-controls tempdir: {e}"))?;

    let mut sparse_peers = Vec::with_capacity(PEERS);
    let mut dense_peers = Vec::with_capacity(PEERS);
    for p in 0..PEERS {
        let sp = fixture.path().join(format!("sparse-{p:02}"));
        let sp_pkg = sp.join("pkg");
        fs::create_dir_all(&sp_pkg).map_err(|e| format!("peer-sparse mkdir: {e}"))?;
        // 16 unique files + 2 shared files = 18 files per peer (nearly disjoint across 20 peers).
        for f in 0..16 {
            fs::write(sp_pkg.join(format!("p{p:02}-f-{f:02}")), b"u")
                .map_err(|e| format!("peer-sparse write: {e}"))?;
        }
        for f in 0..2 {
            fs::write(sp_pkg.join(format!("common-{f:02}")), b"c")
                .map_err(|e| format!("peer-sparse write common: {e}"))?;
        }
        sparse_peers.push(sp);

        let dp = fixture.path().join(format!("dense-{p:02}"));
        let dp_pkg = dp.join("pkg");
        fs::create_dir_all(&dp_pkg).map_err(|e| format!("peer-dense mkdir: {e}"))?;
        // 18 identical file names across all 20 peers.
        for f in 0..FILES_PER_PEER {
            fs::write(dp_pkg.join(format!("f-{f:02}")), b"d")
                .map_err(|e| format!("peer-dense write: {e}"))?;
        }
        dense_peers.push(dp);
    }

    let mut accs = [
        ArmAccumulator::new("peer-controls", "peer-sparse-20", rounds),
        ArmAccumulator::new("peer-controls", "peer-dense-20", rounds),
    ];

    let invoke_arm = |arm_idx: usize| -> Result<Option<StreamMetricsSnapshot>, String> {
        let snap = if arm_idx == 0 {
            run_peer_control_once(&sparse_peers, FILES_PER_PEER)?
        } else {
            run_peer_control_once(&dense_peers, FILES_PER_PEER)?
        };
        Ok(Some(snap))
    };

    let _ = invoke_arm(0)?;
    let _ = invoke_arm(1)?;
    for r in 0..rounds {
        for pos in 0..2 {
            let arm_idx = (r + pos) % 2;
            let (obs, wall_us, alloc) = measure_invocation(|| invoke_arm(arm_idx))?;
            accs[arm_idx].record(wall_us, obs, alloc);
        }
    }

    Ok(accs.into_iter().map(ArmAccumulator::finish).collect())
}

// ============================================================================
// Suite 5: dirty replacement & collapse workloads (exact tree verification)
// ============================================================================

/// Recursively compare exact directory entries, entry types, file bytes, and
/// symlink targets between `expected` (donor) and `actual` (target), outside
/// timing. Catches ANY unexpected leftover `.diff-dirs-leaf-*` or
/// `.diff-dirs-stage-*` residue while preserving legitimate lookalike names
/// that are present in `expected`.
fn verify_tree_exact(expected: &Path, actual: &Path) -> Result<(), String> {
    verify_tree_exact_rel(expected, actual, Path::new(""))
}

fn verify_tree_exact_rel(expected: &Path, actual: &Path, rel: &Path) -> Result<(), String> {
    let mut exp_entries: BTreeMap<OsString, fs::FileType> = BTreeMap::new();
    for entry in fs::read_dir(expected).map_err(|e| {
        format!(
            "verify_tree_exact readdir expected '{}': {e}",
            expected.display()
        )
    })? {
        let entry = entry.map_err(|e| {
            format!(
                "verify_tree_exact entry expected '{}': {e}",
                expected.display()
            )
        })?;
        let ft = entry.file_type().map_err(|e| {
            format!(
                "verify_tree_exact filetype expected '{}': {e}",
                entry.path().display()
            )
        })?;
        exp_entries.insert(entry.file_name(), ft);
    }

    let mut act_entries: BTreeMap<OsString, fs::FileType> = BTreeMap::new();
    for entry in fs::read_dir(actual).map_err(|e| {
        format!(
            "verify_tree_exact readdir actual '{}': {e}",
            actual.display()
        )
    })? {
        let entry = entry
            .map_err(|e| format!("verify_tree_exact entry actual '{}': {e}", actual.display()))?;
        let ft = entry.file_type().map_err(|e| {
            format!(
                "verify_tree_exact filetype actual '{}': {e}",
                entry.path().display()
            )
        })?;
        act_entries.insert(entry.file_name(), ft);
    }

    for name in act_entries.keys() {
        if !exp_entries.contains_key(name) {
            let child_rel = rel.join(name);
            return Err(format!(
                "verify_tree_exact unexpected entry in target: '{}'",
                child_rel.display()
            ));
        }
    }
    for name in exp_entries.keys() {
        if !act_entries.contains_key(name) {
            let child_rel = rel.join(name);
            return Err(format!(
                "verify_tree_exact missing expected entry in target: '{}'",
                child_rel.display()
            ));
        }
    }

    for (name, exp_ft) in &exp_entries {
        let act_ft = &act_entries[name];
        let child_rel = rel.join(name);
        let exp_child = expected.join(name);
        let act_child = actual.join(name);

        if exp_ft.is_dir() != act_ft.is_dir()
            || exp_ft.is_file() != act_ft.is_file()
            || exp_ft.is_symlink() != act_ft.is_symlink()
        {
            return Err(format!(
                "verify_tree_exact kind mismatch at '{}': expected {:?}, actual {:?}",
                child_rel.display(),
                exp_ft,
                act_ft
            ));
        }

        if exp_ft.is_dir() {
            verify_tree_exact_rel(&exp_child, &act_child, &child_rel)?;
        } else if exp_ft.is_file() {
            let exp_bytes = fs::read(&exp_child).map_err(|e| {
                format!(
                    "verify_tree_exact read expected '{}': {e}",
                    child_rel.display()
                )
            })?;
            let act_bytes = fs::read(&act_child).map_err(|e| {
                format!(
                    "verify_tree_exact read actual '{}': {e}",
                    child_rel.display()
                )
            })?;
            if exp_bytes != act_bytes {
                return Err(format!(
                    "verify_tree_exact content mismatch at '{}': expected {} bytes, actual {} bytes",
                    child_rel.display(),
                    exp_bytes.len(),
                    act_bytes.len()
                ));
            }
        } else if exp_ft.is_symlink() {
            let exp_link = fs::read_link(&exp_child).map_err(|e| {
                format!(
                    "verify_tree_exact readlink expected '{}': {e}",
                    child_rel.display()
                )
            })?;
            let act_link = fs::read_link(&act_child).map_err(|e| {
                format!(
                    "verify_tree_exact readlink actual '{}': {e}",
                    child_rel.display()
                )
            })?;
            if exp_link != act_link {
                return Err(format!(
                    "verify_tree_exact symlink target mismatch at '{}': expected '{}', actual '{}'",
                    child_rel.display(),
                    exp_link.display(),
                    act_link.display()
                ));
            }
        }
    }

    Ok(())
}

/// Deterministic incompressible byte generator (SplitMix64) for large-file fixtures.
fn incompressible_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut buf = Vec::with_capacity(len);
    while buf.len() < len {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let bytes = z.to_le_bytes();
        let take = (len - buf.len()).min(bytes.len());
        buf.extend_from_slice(&bytes[..take]);
    }
    buf
}

fn write_file_with_mtime(
    path: &Path,
    bytes: &[u8],
    mtime: SystemTime,
    label: &str,
) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| format!("{label} write '{}': {e}", path.display()))?;
    let f = fs::File::open(path).map_err(|e| format!("{label} open '{}': {e}", path.display()))?;
    f.set_modified(mtime)
        .map_err(|e| format!("{label} mtime '{}': {e}", path.display()))?;
    Ok(())
}

struct DirtyPairSpec<'a> {
    suite_name: &'a str,
    rounds: usize,
    copy_policy: CopyPolicy,
    expected_writes: usize,
    require_all_reflinked: bool,
    require_all_copied: bool,
}

fn run_dirty_replace_pair_suite<F>(
    base: &Path,
    spec: DirtyPairSpec<'_>,
    donor: &Path,
    mut populate_target: F,
) -> Result<Vec<ArmSummary>, String>
where
    F: FnMut(&Path) -> Result<(), String>,
{
    let DirtyPairSpec {
        suite_name,
        rounds,
        copy_policy,
        expected_writes,
        require_all_reflinked,
        require_all_copied,
    } = spec;
    let work = tempfile::Builder::new()
        .prefix(&format!("{suite_name}-runs-"))
        .tempdir_in(base)
        .map_err(|e| format!("{suite_name} tempdir: {e}"))?;

    let modes = [
        ("direct_replace", ReplaceMode::DirectReplace),
        ("atomic_staged_replace", ReplaceMode::AtomicStagedReplace),
    ];
    let mut accs = [
        ArmAccumulator::new(suite_name, modes[0].0, rounds),
        ArmAccumulator::new(suite_name, modes[1].0, rounds),
    ];

    let mut run_seq = 0usize;
    let mut run_one = |arm_idx: usize, record_sample: bool| -> Result<(), String> {
        let (_, replace_mode) = modes[arm_idx];
        let target = work.path().join(format!("target-{run_seq}"));
        run_seq += 1;
        populate_target(&target)?;

        let ((report, snap), wall_us, alloc) = measure_invocation(|| {
            run_stream_once(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default().with_replace_mode(replace_mode),
                donor,
                &[&target],
                copy_policy,
            )
        })?;

        if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
            return Err(format!(
                "{suite_name} ({replace_mode:?}) failed: {:?}",
                report.lanes.first().map(|l| &l.outcome)
            ));
        }
        if snap.files_written != expected_writes as u64 {
            return Err(format!(
                "{suite_name} expected {expected_writes} files_written, got {}",
                snap.files_written
            ));
        }
        if snap.visible_completed != expected_writes {
            return Err(format!(
                "{suite_name} expected {expected_writes} visible_completed, got {}",
                snap.visible_completed
            ));
        }
        if require_all_reflinked
            && (snap.files_reflinked != expected_writes as u64 || snap.files_copied != 0)
        {
            return Err(format!(
                "{suite_name} expected {expected_writes} reflinked / 0 copied, got {}/{}",
                snap.files_reflinked, snap.files_copied
            ));
        }
        if require_all_copied
            && (snap.files_copied != expected_writes as u64 || snap.files_reflinked != 0)
        {
            return Err(format!(
                "{suite_name} expected {expected_writes} copied / 0 reflinked, got {}/{}",
                snap.files_copied, snap.files_reflinked
            ));
        }
        verify_tree_exact(donor, &target)
            .map_err(|e| format!("{suite_name} ({replace_mode:?}) verification failed: {e}"))?;
        drop(report);
        fs::remove_dir_all(&target).map_err(|e| format!("{suite_name} cleanup target: {e}"))?;

        if record_sample {
            accs[arm_idx].record(wall_us, Some(snap), alloc);
        }
        Ok(())
    };

    // 1 warmup per arm.
    run_one(0, false)?;
    run_one(1, false)?;

    // Rotated rounds.
    for r in 0..rounds {
        for pos in 0..2 {
            let arm_idx = (r + pos) % 2;
            run_one(arm_idx, true)?;
        }
    }

    Ok(accs.into_iter().map(ArmAccumulator::finish).collect())
}

fn populate_dirty_target(
    target_root: &Path,
    count: usize,
    mtime: SystemTime,
) -> Result<(), String> {
    let payload = target_root.join("payload");
    fs::create_dir_all(&payload).map_err(|e| format!("dirty-replace mkdir target payload: {e}"))?;
    let old_bytes = [b'O'; 32];
    for i in 0..count {
        let path = payload.join(format!("f-{i:03}"));
        write_file_with_mtime(&path, &old_bytes, mtime, "dirty-replace target")?;
    }
    Ok(())
}

fn run_dirty_replace_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const FILES: usize = 256;
    let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
    let new_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);

    let fixture = tempfile::Builder::new()
        .prefix("dirty-replace-")
        .tempdir_in(base)
        .map_err(|e| format!("dirty-replace tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let s_payload = s.join("payload");
    fs::create_dir_all(&s_payload).map_err(|e| format!("dirty-replace mkdir s/payload: {e}"))?;
    let new_bytes = [b'N'; 64];
    for i in 0..FILES {
        let path = s_payload.join(format!("f-{i:03}"));
        write_file_with_mtime(&path, &new_bytes, new_mtime, "dirty-replace donor")?;
    }

    run_dirty_replace_pair_suite(
        base,
        DirtyPairSpec {
            suite_name: "dirty-replace",
            rounds,
            copy_policy,
            expected_writes: FILES,
            require_all_reflinked: false,
            require_all_copied: false,
        },
        &s,
        |target| populate_dirty_target(target, FILES, old_mtime),
    )
}

fn run_dirty_scattered_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const DIRS: usize = 64;
    const FILES_PER_DIR: usize = 4;
    const TOTAL_FILES: usize = DIRS * FILES_PER_DIR;
    let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
    let new_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);

    let fixture = tempfile::Builder::new()
        .prefix("dirty-scattered-")
        .tempdir_in(base)
        .map_err(|e| format!("dirty-scattered tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let new_bytes = [b'N'; 64];
    for d in 0..DIRS {
        let dir = s.join(format!("dir-{d:02}"));
        fs::create_dir_all(&dir).map_err(|e| format!("dirty-scattered mkdir donor: {e}"))?;
        for f in 0..FILES_PER_DIR {
            write_file_with_mtime(
                &dir.join(format!("f-{f:02}")),
                &new_bytes,
                new_mtime,
                "dirty-scattered donor",
            )?;
        }
    }

    let old_bytes = [b'O'; 32];
    run_dirty_replace_pair_suite(
        base,
        DirtyPairSpec {
            suite_name: "dirty-scattered",
            rounds,
            copy_policy,
            expected_writes: TOTAL_FILES,
            require_all_reflinked: false,
            require_all_copied: false,
        },
        &s,
        |target| {
            for d in 0..DIRS {
                let dir = target.join(format!("dir-{d:02}"));
                fs::create_dir_all(&dir)
                    .map_err(|e| format!("dirty-scattered mkdir target: {e}"))?;
                for f in 0..FILES_PER_DIR {
                    write_file_with_mtime(
                        &dir.join(format!("f-{f:02}")),
                        &old_bytes,
                        old_mtime,
                        "dirty-scattered target",
                    )?;
                }
            }
            Ok(())
        },
    )
}

fn run_dirty_mostly_clean_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const DIRS: usize = 64;
    const FILES_PER_DIR: usize = 32; // 2,048 total files; 1 changed per dir = 64 changed
    let clean_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
    let new_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);

    let fixture = tempfile::Builder::new()
        .prefix("dirty-mostly-clean-")
        .tempdir_in(base)
        .map_err(|e| format!("dirty-mostly-clean tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let clean_bytes = [b'C'; 48];
    let old_bytes = [b'O'; 32];
    let new_bytes = [b'N'; 64];

    for d in 0..DIRS {
        let dir = s.join(format!("pkg-{d:02}"));
        fs::create_dir_all(&dir).map_err(|e| format!("dirty-mostly-clean mkdir donor: {e}"))?;
        for f in 0..FILES_PER_DIR {
            let path = dir.join(format!("f-{f:02}"));
            if f == 0 {
                write_file_with_mtime(
                    &path,
                    &new_bytes,
                    new_mtime,
                    "dirty-mostly-clean donor dirty",
                )?;
            } else {
                write_file_with_mtime(
                    &path,
                    &clean_bytes,
                    clean_mtime,
                    "dirty-mostly-clean donor clean",
                )?;
            }
        }
    }

    run_dirty_replace_pair_suite(
        base,
        DirtyPairSpec {
            suite_name: "dirty-mostly-clean",
            rounds,
            copy_policy,
            expected_writes: DIRS,
            require_all_reflinked: false,
            require_all_copied: false,
        },
        &s,
        |target| {
            for d in 0..DIRS {
                let dir = target.join(format!("pkg-{d:02}"));
                fs::create_dir_all(&dir)
                    .map_err(|e| format!("dirty-mostly-clean mkdir target: {e}"))?;
                for f in 0..FILES_PER_DIR {
                    let path = dir.join(format!("f-{f:02}"));
                    if f == 0 {
                        write_file_with_mtime(
                            &path,
                            &old_bytes,
                            clean_mtime,
                            "dirty-mostly-clean target dirty",
                        )?;
                    } else {
                        write_file_with_mtime(
                            &path,
                            &clean_bytes,
                            clean_mtime,
                            "dirty-mostly-clean target clean",
                        )?;
                    }
                }
            }
            Ok(())
        },
    )
}

fn run_dirty_large_suite(
    base: &Path,
    suite_name: &str,
    rounds: usize,
    copy_policy: CopyPolicy,
    require_all_reflinked: bool,
    require_all_copied: bool,
) -> Result<Vec<ArmSummary>, String> {
    const FILES: usize = 64;
    const FILE_SIZE: usize = 64 * 1024;
    let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
    let new_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);

    let fixture = tempfile::Builder::new()
        .prefix(&format!("{suite_name}-"))
        .tempdir_in(base)
        .map_err(|e| format!("{suite_name} tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let s_payload = s.join("payload");
    fs::create_dir_all(&s_payload).map_err(|e| format!("{suite_name} mkdir s/payload: {e}"))?;

    let mut old_blobs = Vec::with_capacity(FILES);
    for i in 0..FILES {
        let new_blob = incompressible_bytes(0x1000 + i as u64, FILE_SIZE);
        write_file_with_mtime(
            &s_payload.join(format!("blob-{i:02}.bin")),
            &new_blob,
            new_mtime,
            &format!("{suite_name} donor"),
        )?;
        old_blobs.push(incompressible_bytes(0x2000 + i as u64, FILE_SIZE));
    }

    run_dirty_replace_pair_suite(
        base,
        DirtyPairSpec {
            suite_name,
            rounds,
            copy_policy,
            expected_writes: FILES,
            require_all_reflinked,
            require_all_copied,
        },
        &s,
        |target| {
            let payload = target.join("payload");
            fs::create_dir_all(&payload)
                .map_err(|e| format!("{suite_name} mkdir target payload: {e}"))?;
            for (i, blob) in old_blobs.iter().enumerate() {
                write_file_with_mtime(
                    &payload.join(format!("blob-{i:02}.bin")),
                    blob,
                    old_mtime,
                    &format!("{suite_name} target"),
                )?;
            }
            Ok(())
        },
    )
}

fn run_dirty_collapse_suite(
    base: &Path,
    rounds: usize,
    copy_policy: CopyPolicy,
) -> Result<Vec<ArmSummary>, String> {
    const ENTRIES: usize = 64;
    const CHILDREN_PER_DIR: usize = 4;
    let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
    let new_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);

    let fixture = tempfile::Builder::new()
        .prefix("dirty-collapse-")
        .tempdir_in(base)
        .map_err(|e| format!("dirty-collapse tempdir: {e}"))?;
    let s = fixture.path().join("s");
    let s_payload = s.join("payload");
    fs::create_dir_all(&s_payload).map_err(|e| format!("dirty-collapse mkdir s/payload: {e}"))?;
    let new_bytes = [b'F'; 64];
    for i in 0..ENTRIES {
        write_file_with_mtime(
            &s_payload.join(format!("entry-{i:02}")),
            &new_bytes,
            new_mtime,
            "dirty-collapse donor",
        )?;
    }

    let mut acc = ArmAccumulator::new("dirty-collapse", "collapse_dir_to_file", rounds);
    let old_bytes = [b'D'; 32];
    let expected_visible = ENTRIES * (CHILDREN_PER_DIR + 2); // 4 inner files + 1 dir + 1 installed file

    let mut run_seq = 0usize;
    let mut run_one = |record_sample: bool| -> Result<(), String> {
        let target = fixture.path().join(format!("target-{run_seq}"));
        run_seq += 1;
        let t_payload = target.join("payload");
        for i in 0..ENTRIES {
            let dir = t_payload.join(format!("entry-{i:02}"));
            fs::create_dir_all(&dir)
                .map_err(|e| format!("dirty-collapse mkdir target entry: {e}"))?;
            for c in 0..CHILDREN_PER_DIR {
                write_file_with_mtime(
                    &dir.join(format!("child-{c}.dat")),
                    &old_bytes,
                    old_mtime,
                    "dirty-collapse target child",
                )?;
            }
        }

        let ((report, snap), wall_us, alloc) = measure_invocation(|| {
            run_stream_once(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default(),
                &s,
                &[&target],
                copy_policy,
            )
        })?;

        if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
            return Err(format!(
                "dirty-collapse failed: {:?}",
                report.lanes.first().map(|l| &l.outcome)
            ));
        }
        if snap.files_written != ENTRIES as u64 {
            return Err(format!(
                "dirty-collapse expected {ENTRIES} files_written, got {}",
                snap.files_written
            ));
        }
        if snap.visible_completed != expected_visible {
            return Err(format!(
                "dirty-collapse expected {expected_visible} visible_completed, got {}",
                snap.visible_completed
            ));
        }
        if snap.staging_slots_created != ENTRIES {
            return Err(format!(
                "dirty-collapse expected {ENTRIES} staging_slots_created, got {}",
                snap.staging_slots_created
            ));
        }
        verify_tree_exact(&s, &target)
            .map_err(|e| format!("dirty-collapse verification failed: {e}"))?;
        drop(report);
        fs::remove_dir_all(&target).map_err(|e| format!("dirty-collapse cleanup target: {e}"))?;

        if record_sample {
            acc.record(wall_us, Some(snap), alloc);
        }
        Ok(())
    };

    run_one(false)?;
    for _ in 0..rounds {
        run_one(true)?;
    }

    Ok(vec![acc.finish()])
}

// ============================================================================
// Subcommand: trace (fresh-absent or dirty-replace fixture for strace audits)
// ============================================================================

fn run_trace(
    root: Option<&Path>,
    format: OutputFormat,
    copy_choice: CopyPolicyChoice,
    workload: TraceWorkload,
    existing_pair: Option<(&Path, &Path)>,
) -> Result<(), String> {
    let (copy_policy, copy_policy_name) = match copy_choice {
        CopyPolicyChoice::Auto => (CopyPolicy::ReflinkOrCopy, "ReflinkOrCopy"),
        CopyPolicyChoice::ReflinkRequired => (CopyPolicy::ReflinkRequired, "ReflinkRequired"),
        CopyPolicyChoice::CopyOnly => (CopyPolicy::Copy, "Copy"),
    };

    let (_temp_guard, s, a, effect_policy, expected_files, expected_dirs, banner) =
        if let Some((src, dst)) = existing_pair {
            let policy = match workload {
                TraceWorkload::Fresh => {
                    MirrorEffectPolicy::default().with_create_mode(CreateMode::VisibleDirect)
                }
                TraceWorkload::DirtyDirect => {
                    MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace)
                }
                TraceWorkload::DirtyStaged => MirrorEffectPolicy::default()
                    .with_replace_mode(ReplaceMode::AtomicStagedReplace),
            };
            (
                None,
                src.to_path_buf(),
                dst.to_path_buf(),
                policy,
                None,
                None,
                format!("stream-guard trace ({workload:?}, pre-populated pair)"),
            )
        } else {
            let (_base, temp) = create_temp_root(root)?;
            let trace_dir = temp.path().join("trace");
            let s = trace_dir.join("s");
            let a = trace_dir.join("a");
            let s_payload = s.join("payload");
            fs::create_dir_all(&s_payload).map_err(|e| format!("trace mkdir s/payload: {e}"))?;
            fs::create_dir_all(&a).map_err(|e| format!("trace mkdir a: {e}"))?;
            match workload {
                TraceWorkload::Fresh => {
                    for i in 0..64 {
                        fs::write(s_payload.join(format!("f{i:02}")), b"1")
                            .map_err(|e| format!("trace write f{i:02}: {e}"))?;
                    }
                    (
                        Some(temp),
                        s,
                        a,
                        MirrorEffectPolicy::default().with_create_mode(CreateMode::VisibleDirect),
                        Some(64u64),
                        Some(1u64),
                        "stream-guard trace (64 x 1-byte fresh-absent payload/f00..f63)".to_owned(),
                    )
                }
                TraceWorkload::DirtyDirect | TraceWorkload::DirtyStaged => {
                    const FILES: usize = 256;
                    let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
                    let new_mtime =
                        SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);
                    let new_bytes = [b'N'; 64];
                    for i in 0..FILES {
                        write_file_with_mtime(
                            &s_payload.join(format!("f-{i:03}")),
                            &new_bytes,
                            new_mtime,
                            "trace dirty donor",
                        )?;
                    }
                    populate_dirty_target(&a, FILES, old_mtime)?;
                    let mode = if workload == TraceWorkload::DirtyDirect {
                        ReplaceMode::DirectReplace
                    } else {
                        ReplaceMode::AtomicStagedReplace
                    };
                    (
                        Some(temp),
                        s,
                        a,
                        MirrorEffectPolicy::default().with_replace_mode(mode),
                        Some(FILES as u64),
                        Some(0u64),
                        format!("stream-guard trace (256-file dirty-replace {mode:?})"),
                    )
                }
            }
        };

    let ((report, snap), _wall_us, alloc) = measure_invocation(|| {
        run_stream_once(
            ObserveAll::including_one_sided(),
            effect_policy,
            &s,
            &[&a],
            copy_policy,
        )
    })?;

    if report.lanes.len() != 1 || report.lanes[0].outcome != LaneOutcome::Completed {
        return Err(format!(
            "trace stream failed: {:?}",
            report.lanes.first().map(|l| &l.outcome)
        ));
    }
    if let (Some(exp_files), Some(exp_dirs)) = (expected_files, expected_dirs)
        && (snap.files_written != exp_files || snap.dirs_created != exp_dirs)
    {
        return Err(format!(
            "trace expected {exp_files} files_written & {exp_dirs} dirs_created, got {}/{}",
            snap.files_written, snap.dirs_created
        ));
    }

    let reflink_supported = snap.files_reflinked > 0;

    let target_payload = a.join("payload");
    let out = TraceOutput {
        build_mode: if cfg!(feature = "alloc-measure") {
            "alloc-measure"
        } else {
            "release-timing"
        },
        copy_policy: copy_policy_name,
        reflink_supported,
        target_payload_dir: target_payload.display().to_string(),
        observability: snap,
        alloc,
    };

    match format {
        OutputFormat::Json => {
            let json =
                serde_json::to_string_pretty(&out).map_err(|e| format!("json serialize: {e}"))?;
            println!("{json}");
        }
        OutputFormat::Table | OutputFormat::Markdown => {
            println!("{banner}");
            println!("  build_mode:          {}", out.build_mode);
            println!(
                "  copy_policy:         {} (reflink_supported={})",
                out.copy_policy, out.reflink_supported
            );
            println!("  target_payload_dir:  {}", out.target_payload_dir);
            println!("  donor_readdir:       {}", snap.donor_readdir);
            println!("  donor_lstat:         {}", snap.donor_lstat);
            println!("  target_readdir:      {}", snap.target_readdir);
            println!("  target_lstat:        {}", snap.target_lstat);
            println!("  route_checks:        {}", snap.route_checks);
            println!("  peak_route_nodes:    {}", snap.peak_route_nodes);
            println!("  peak_live_batches:   {}", snap.peak_live_batches);
            println!("  peak_queued_prepared:{}", snap.peak_queued_prepared);
            println!(
                "  writes:              {} (reflinked={}, copied={})",
                snap.files_written, snap.files_reflinked, snap.files_copied
            );
            println!(
                "  dirs_created:        {} (dir_chmod_set={})",
                snap.dirs_created, snap.dir_chmod_set
            );
            println!("  visible_completed:   {}", snap.visible_completed);
            println!("  finished_dirs:       {}", snap.finished_dirs);
            if let Some(a) = alloc {
                println!(
                    "  alloc:               requests={} requested_bytes={} peak_live_delta={}",
                    a.alloc_requests, a.requested_bytes, a.peak_live_delta
                );
            }
        }
    }

    drop(report);
    Ok(())
}

// ============================================================================
// Formatting & CLI parsing
// ============================================================================

fn fmt_u64_commas(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn fmt_timing(row: &ArmSummary) -> String {
    match (row.median_ms, row.min_ms, row.max_ms) {
        (Some(med), Some(min), Some(max)) => format!("{med:.2} [{min:.2}–{max:.2}]"),
        _ => "— (alloc build)".to_owned(),
    }
}

fn fmt_pair_u64(
    obs: Option<StreamMetricsSnapshot>,
    f: impl Fn(StreamMetricsSnapshot) -> (u64, u64),
) -> String {
    match obs {
        Some(m) => {
            let (a, b) = f(m);
            format!("{a} / {b}")
        }
        None => "—".to_owned(),
    }
}

fn fmt_pair_usize(
    obs: Option<StreamMetricsSnapshot>,
    f: impl Fn(StreamMetricsSnapshot) -> (usize, usize),
) -> String {
    match obs {
        Some(m) => {
            let (a, b) = f(m);
            format!("{a} / {b}")
        }
        None => "—".to_owned(),
    }
}

fn render_run_output(output: &RunOutput, format: OutputFormat) -> Result<(), String> {
    match format {
        OutputFormat::Json => {
            let json =
                serde_json::to_string_pretty(output).map_err(|e| format!("json serialize: {e}"))?;
            println!("{json}");
        }
        OutputFormat::Markdown => {
            if output.meta.alloc_measure {
                println!(
                    "<!-- stream-guard alloc-measure | suite={} rounds={} copy_policy={} reflink_supported={} root={} -->",
                    output.meta.suite,
                    output.meta.rounds,
                    output.meta.copy_policy,
                    output.meta.reflink_supported,
                    output.meta.root
                );
                println!(
                    "| Suite | Arm | Alloc requests | Requested bytes | Peak live delta (B) | Donor rd/stat | Target rd/stat |"
                );
                println!("| --- | --- | ---: | ---: | ---: | ---: | ---: |");
                for row in &output.results {
                    let (reqs, bytes, peak) = match row.alloc {
                        Some(a) => (
                            fmt_u64_commas(a.alloc_requests),
                            fmt_u64_commas(a.requested_bytes),
                            fmt_u64_commas(a.peak_live_delta),
                        ),
                        None => ("—".to_owned(), "—".to_owned(), "—".to_owned()),
                    };
                    let donor =
                        fmt_pair_u64(row.observability, |m| (m.donor_readdir, m.donor_lstat));
                    let target =
                        fmt_pair_u64(row.observability, |m| (m.target_readdir, m.target_lstat));
                    println!(
                        "| `{}` | `{}` | {} | {} | {} | {} | {} |",
                        row.suite, row.arm, reqs, bytes, peak, donor, target
                    );
                }
            } else {
                println!(
                    "<!-- stream-guard timing | suite={} rounds={} copy_policy={} reflink_supported={} root={} -->",
                    output.meta.suite,
                    output.meta.rounds,
                    output.meta.copy_policy,
                    output.meta.reflink_supported,
                    output.meta.root
                );
                println!(
                    "| Suite | Arm | Median ms [min–max] | Donor rd/stat | Target rd/stat | Route chk/pk | Pk batch/q | Writes (refl/copy) | Dirs / chmod | Vis / Fin |"
                );
                println!("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
                for row in &output.results {
                    let timing = fmt_timing(row);
                    let donor =
                        fmt_pair_u64(row.observability, |m| (m.donor_readdir, m.donor_lstat));
                    let target =
                        fmt_pair_u64(row.observability, |m| (m.target_readdir, m.target_lstat));
                    let route = match row.observability {
                        Some(m) => format!("{} / {}", m.route_checks, m.peak_route_nodes),
                        None => "—".to_owned(),
                    };
                    let batch = fmt_pair_usize(row.observability, |m| {
                        (m.peak_live_batches, m.peak_queued_prepared)
                    });
                    let writes = match row.observability {
                        Some(m) => format!(
                            "{} ({}/{})",
                            m.files_written, m.files_reflinked, m.files_copied
                        ),
                        None => "—".to_owned(),
                    };
                    let dirs =
                        fmt_pair_u64(row.observability, |m| (m.dirs_created, m.dir_chmod_set));
                    let vis_fin = fmt_pair_usize(row.observability, |m| {
                        (m.visible_completed, m.finished_dirs)
                    });
                    println!(
                        "| `{}` | `{}` | {} | {} | {} | {} | {} | {} | {} | {} |",
                        row.suite,
                        row.arm,
                        timing,
                        donor,
                        target,
                        route,
                        batch,
                        writes,
                        dirs,
                        vis_fin
                    );
                }
            }
            let peer_rows: Vec<&ArmSummary> = output
                .results
                .iter()
                .filter(|r| r.observability.is_some_and(|m| m.emitted_members > 0))
                .collect();
            if !peer_rows.is_empty() {
                println!();
                println!(
                    "| Suite | Arm | Slot probes | Emitted members | Probes / emitted member |"
                );
                println!("| --- | --- | ---: | ---: | ---: |");
                for row in peer_rows {
                    let m = row.observability.expect("peer observability");
                    let ratio = m.slot_probes as f64 / m.emitted_members as f64;
                    println!(
                        "| `{}` | `{}` | {} | {} | {:.2} |",
                        row.suite,
                        row.arm,
                        fmt_u64_commas(m.slot_probes),
                        fmt_u64_commas(m.emitted_members),
                        ratio,
                    );
                }
            }
        }
        OutputFormat::Table => {
            println!(
                "stream-guard ({}) | suite={} rounds={} copy_policy={} reflink_supported={} root={}",
                output.meta.build_mode,
                output.meta.suite,
                output.meta.rounds,
                output.meta.copy_policy,
                output.meta.reflink_supported,
                output.meta.root
            );
            if output.meta.alloc_measure {
                println!(
                    "{:<15} {:<22} {:>14} {:>16} {:>16} {:>14} {:>14}",
                    "SUITE",
                    "ARM",
                    "ALLOC_REQS",
                    "REQ_BYTES",
                    "PEAK_LIVE_B",
                    "DONOR rd/st",
                    "TARGET rd/st"
                );
                println!("{}", "-".repeat(118));
                for row in &output.results {
                    let (reqs, bytes, peak) = match row.alloc {
                        Some(a) => (
                            fmt_u64_commas(a.alloc_requests),
                            fmt_u64_commas(a.requested_bytes),
                            fmt_u64_commas(a.peak_live_delta),
                        ),
                        None => ("—".to_owned(), "—".to_owned(), "—".to_owned()),
                    };
                    let donor =
                        fmt_pair_u64(row.observability, |m| (m.donor_readdir, m.donor_lstat));
                    let target =
                        fmt_pair_u64(row.observability, |m| (m.target_readdir, m.target_lstat));
                    println!(
                        "{:<15} {:<22} {:>14} {:>16} {:>16} {:>14} {:>14}",
                        row.suite, row.arm, reqs, bytes, peak, donor, target
                    );
                }
            } else {
                println!(
                    "{:<15} {:<22} {:>21} {:>14} {:>14} {:>11} {:>9} {:>16} {:>11} {:>11}",
                    "SUITE",
                    "ARM",
                    "MEDIAN [MIN-MAX] ms",
                    "DONOR rd/st",
                    "TARGET rd/st",
                    "ROUTE c/pk",
                    "B/Q pk",
                    "WRITES (r/c)",
                    "DIRS/CHM",
                    "VIS/FIN"
                );
                println!("{}", "-".repeat(154));
                for row in &output.results {
                    let timing = fmt_timing(row);
                    let donor =
                        fmt_pair_u64(row.observability, |m| (m.donor_readdir, m.donor_lstat));
                    let target =
                        fmt_pair_u64(row.observability, |m| (m.target_readdir, m.target_lstat));
                    let route = match row.observability {
                        Some(m) => format!("{}/{}", m.route_checks, m.peak_route_nodes),
                        None => "—".to_owned(),
                    };
                    let batch = fmt_pair_usize(row.observability, |m| {
                        (m.peak_live_batches, m.peak_queued_prepared)
                    });
                    let writes = match row.observability {
                        Some(m) => format!(
                            "{} ({}/{})",
                            m.files_written, m.files_reflinked, m.files_copied
                        ),
                        None => "—".to_owned(),
                    };
                    let dirs =
                        fmt_pair_u64(row.observability, |m| (m.dirs_created, m.dir_chmod_set));
                    let vis_fin = fmt_pair_usize(row.observability, |m| {
                        (m.visible_completed, m.finished_dirs)
                    });
                    println!(
                        "{:<15} {:<22} {:>21} {:>14} {:>14} {:>11} {:>9} {:>16} {:>11} {:>11}",
                        row.suite,
                        row.arm,
                        timing,
                        donor,
                        target,
                        route,
                        batch,
                        writes,
                        dirs,
                        vis_fin
                    );
                }
            }
            let peer_rows: Vec<&ArmSummary> = output
                .results
                .iter()
                .filter(|r| r.observability.is_some_and(|m| m.emitted_members > 0))
                .collect();
            if !peer_rows.is_empty() {
                println!();
                println!(
                    "{:<15} {:<22} {:>14} {:>16} {:>14}",
                    "SUITE", "ARM", "SLOT_PROBES", "EMITTED_MEMBERS", "PROBES/MEMBER"
                );
                println!("{}", "-".repeat(86));
                for row in peer_rows {
                    let m = row.observability.expect("peer observability");
                    let ratio = m.slot_probes as f64 / m.emitted_members as f64;
                    println!(
                        "{:<15} {:<22} {:>14} {:>16} {:>14.2}",
                        row.suite,
                        row.arm,
                        fmt_u64_commas(m.slot_probes),
                        fmt_u64_commas(m.emitted_members),
                        ratio,
                    );
                }
            }
        }
    }
    Ok(())
}

fn print_help() {
    println!(
        "\
stream-guard — Performance & Observability Guard Harness for diff-dirs SyncStream

USAGE:
  stream-guard run [OPTIONS]
  stream-guard trace [OPTIONS]

SUBCOMMANDS:
  run     Execute benchmark suites and print timing/observability (or allocator census under --features alloc-measure)
  trace   Execute compact 64-file fresh-absent payload/f00..f63 fixture designed for strace syscall audits

OPTIONS (run):
  --rounds N              Measured rounds per suite (default: 8 timing, 2 alloc-measure)
  --suite NAME            all|clean|clean-wide|clean-sharded|tiny-dir|write|pruned|pruned-slope|dirty|dirty-replace|dirty-collapse|peers (default: all)
  --format FMT            table|md|json (default: table)
  --root DIR              Base directory for temporary fixtures (default: TMPDIR / system temp; use .test-agent/stream-guard for local Btrfs)
  --reflink-required      Require CoW reflinks (fails loudly if --root does not support FICLONE)
  --copy-only             Force plain file copy instead of ReflinkOrCopy

OPTIONS (trace):
  --root DIR              Base directory for temporary trace fixture
  --format FMT            table|md|json (default: table)
  --reflink-required      Require CoW reflinks
  --copy-only             Force plain file copy
  --dirty-direct          Run 256-file dirty-replace DirectReplace fixture
  --dirty-staged          Run 256-file dirty-replace AtomicStagedReplace fixture
  --existing-src DIR      Use pre-populated donor directory (requires --existing-dst)
  --existing-dst DIR      Use pre-populated target directory (requires --existing-src)"
    );
}

fn parse_args() -> Result<Command, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        return Ok(Command::Help);
    }

    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "run" => {
            let mut rounds: usize = if cfg!(feature = "alloc-measure") {
                2
            } else {
                8
            };
            let mut suite = SuiteFilter::All;
            let mut format = OutputFormat::Table;
            let mut root: Option<PathBuf> = None;
            let mut copy_choice = CopyPolicyChoice::Auto;

            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-h" | "--help" => return Ok(Command::Help),
                    "--rounds" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--rounds requires a value")?;
                        rounds = val
                            .parse::<usize>()
                            .map_err(|_| format!("invalid --rounds '{val}'"))?;
                        if rounds == 0 {
                            return Err("--rounds must be >= 1".to_owned());
                        }
                    }
                    "--suite" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--suite requires a value")?;
                        suite = SuiteFilter::parse(val)?;
                    }
                    "--format" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--format requires a value")?;
                        format = OutputFormat::parse(val)?;
                    }
                    "--root" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--root requires a value")?;
                        root = Some(PathBuf::from(val));
                    }
                    "--reflink-required" => {
                        copy_choice = CopyPolicyChoice::ReflinkRequired;
                    }
                    "--copy-only" => {
                        copy_choice = CopyPolicyChoice::CopyOnly;
                    }
                    other => return Err(format!("unknown flag '{other}' for 'run'")),
                }
                i += 1;
            }
            Ok(Command::Run {
                rounds,
                suite,
                format,
                root,
                copy_choice,
            })
        }
        "trace" => {
            let mut root: Option<PathBuf> = None;
            let mut format = OutputFormat::Table;
            let mut copy_choice = CopyPolicyChoice::Auto;
            let mut workload = TraceWorkload::Fresh;
            let mut existing_src: Option<PathBuf> = None;
            let mut existing_dst: Option<PathBuf> = None;

            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "-h" | "--help" => return Ok(Command::Help),
                    "--root" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--root requires a value")?;
                        root = Some(PathBuf::from(val));
                    }
                    "--format" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--format requires a value")?;
                        format = OutputFormat::parse(val)?;
                    }
                    "--reflink-required" => {
                        copy_choice = CopyPolicyChoice::ReflinkRequired;
                    }
                    "--copy-only" => {
                        copy_choice = CopyPolicyChoice::CopyOnly;
                    }
                    "--dirty-direct" => {
                        workload = TraceWorkload::DirtyDirect;
                    }
                    "--dirty-staged" => {
                        workload = TraceWorkload::DirtyStaged;
                    }
                    "--existing-src" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--existing-src requires a value")?;
                        existing_src = Some(PathBuf::from(val));
                    }
                    "--existing-dst" => {
                        i += 1;
                        let val = rest.get(i).ok_or("--existing-dst requires a value")?;
                        existing_dst = Some(PathBuf::from(val));
                    }
                    other => return Err(format!("unknown flag '{other}' for 'trace'")),
                }
                i += 1;
            }
            let existing_pair = match (existing_src, existing_dst) {
                (Some(s), Some(d)) => Some((s, d)),
                (None, None) => None,
                _ => {
                    return Err(
                        "--existing-src and --existing-dst must be passed together".to_owned()
                    );
                }
            };
            Ok(Command::Trace {
                root,
                format,
                copy_choice,
                workload,
                existing_pair,
            })
        }
        other => Err(format!(
            "unknown subcommand '{other}' (expected: run | trace | --help)"
        )),
    }
}

fn run_suites(
    rounds: usize,
    suite: SuiteFilter,
    format: OutputFormat,
    root: Option<&Path>,
    copy_choice: CopyPolicyChoice,
) -> Result<(), String> {
    let (base, temp) = create_temp_root(root)?;
    let reflink_supported = probe_reflink_support(&base)?;
    let (copy_policy, copy_policy_name) = resolve_copy_policy(copy_choice, reflink_supported)?;

    let mut results = Vec::new();
    if suite.includes_clean_wide() {
        results.extend(run_clean_suite(
            temp.path(),
            "clean-wide",
            1,
            8_192,
            rounds,
            copy_policy,
        )?);
    }
    if suite.includes_clean_sharded() {
        results.extend(run_clean_suite(
            temp.path(),
            "clean-sharded",
            1_024,
            8_192,
            rounds,
            copy_policy,
        )?);
    }
    if suite.includes_tiny_dir() {
        results.extend(run_tiny_dir_suite(temp.path(), rounds, copy_policy)?);
    }
    if suite.includes_fresh_absent() {
        results.extend(run_fresh_absent_suite(temp.path(), rounds, copy_policy)?);
    }
    if suite.includes_pruned_search() {
        results.extend(run_pruned_search_suite(temp.path(), rounds, copy_policy)?);
    }
    if suite.includes_pruned_slope() {
        results.extend(run_pruned_slope_suite(temp.path(), rounds, copy_policy)?);
    }
    if suite.includes_dirty_replace() {
        results.extend(run_dirty_replace_suite(temp.path(), rounds, copy_policy)?);
    }
    if suite.includes_dirty_expanded() {
        results.extend(run_dirty_scattered_suite(temp.path(), rounds, copy_policy)?);
        results.extend(run_dirty_mostly_clean_suite(
            temp.path(),
            rounds,
            copy_policy,
        )?);
        results.extend(run_dirty_large_suite(
            temp.path(),
            "dirty-large-64k",
            rounds,
            copy_policy,
            false,
            false,
        )?);
        if reflink_supported {
            results.extend(run_dirty_large_suite(
                temp.path(),
                "dirty-reflink-req",
                rounds,
                CopyPolicy::ReflinkRequired,
                true,
                false,
            )?);
        }
        results.extend(run_dirty_large_suite(
            temp.path(),
            "dirty-copy-only",
            rounds,
            CopyPolicy::Copy,
            false,
            true,
        )?);
    }
    if suite.includes_dirty_collapse() {
        results.extend(run_dirty_collapse_suite(temp.path(), rounds, copy_policy)?);
    }
    if suite.includes_peers() {
        results.extend(run_peer_controls_suite(temp.path(), rounds)?);
    }

    let output = RunOutput {
        meta: RunMeta {
            build_mode: if cfg!(feature = "alloc-measure") {
                "alloc-measure"
            } else {
                "release-timing"
            },
            alloc_measure: cfg!(feature = "alloc-measure"),
            suite: suite.as_str(),
            rounds,
            root: base.display().to_string(),
            copy_policy: copy_policy_name,
            reflink_supported,
            target_os: env::consts::OS,
            target_arch: env::consts::ARCH,
        },
        results,
    };
    render_run_output(&output, format)?;
    Ok(())
}

fn main() -> ExitCode {
    let cmd = match parse_args() {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("stream-guard: {msg}");
            eprintln!("Run `stream-guard --help` for usage.");
            return ExitCode::FAILURE;
        }
    };

    let res = match cmd {
        Command::Help => {
            print_help();
            Ok(())
        }
        Command::Run {
            rounds,
            suite,
            format,
            root,
            copy_choice,
        } => run_suites(rounds, suite, format, root.as_deref(), copy_choice),
        Command::Trace {
            root,
            format,
            copy_choice,
            workload,
            existing_pair,
        } => run_trace(
            root.as_deref(),
            format,
            copy_choice,
            workload,
            existing_pair
                .as_ref()
                .map(|(s, d)| (s.as_path(), d.as_path())),
        ),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("stream-guard error: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_tree_exact_rejects_leftover_staged_leaf_and_stage_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let expected = dir.path().join("expected");
        let target = dir.path().join("target");
        fs::create_dir_all(expected.join("payload")).unwrap();
        fs::create_dir_all(target.join("payload")).unwrap();
        fs::write(expected.join("payload/f-000"), b"new-bytes").unwrap();
        fs::write(target.join("payload/f-000"), b"new-bytes").unwrap();

        verify_tree_exact(&expected, &target).expect("matching trees should pass");

        let leftover_leaf = target.join("payload/.diff-dirs-leaf-1234-0");
        fs::write(&leftover_leaf, b"stray-leaf").unwrap();
        let err = verify_tree_exact(&expected, &target)
            .expect_err("leftover .diff-dirs-leaf-* must fail verification");
        assert!(
            err.contains(".diff-dirs-leaf-1234-0"),
            "unexpected error message: {err}"
        );
        fs::remove_file(&leftover_leaf).unwrap();

        let leftover_stage = target.join("payload/.diff-dirs-stage-1234-0");
        fs::create_dir(&leftover_stage).unwrap();
        let err = verify_tree_exact(&expected, &target)
            .expect_err("leftover .diff-dirs-stage-* must fail verification");
        assert!(
            err.contains(".diff-dirs-stage-1234-0"),
            "unexpected error message: {err}"
        );
        fs::remove_dir(&leftover_stage).unwrap();

        // Also catch byte mismatches and missing expected files.
        fs::write(target.join("payload/f-000"), b"wrong-bytes").unwrap();
        let err = verify_tree_exact(&expected, &target)
            .expect_err("content mismatch must fail verification");
        assert!(err.contains("content mismatch"), "unexpected error: {err}");

        fs::remove_file(target.join("payload/f-000")).unwrap();
        let err = verify_tree_exact(&expected, &target)
            .expect_err("missing expected entry must fail verification");
        assert!(
            err.contains("missing expected entry"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn verify_tree_exact_preserves_legitimate_lookalike_names() {
        let dir = tempfile::tempdir().expect("tempdir");
        let donor = dir.path().join("donor");
        let target = dir.path().join("target");
        fs::create_dir_all(donor.join("payload/.diff-dirs-stage-7-0")).unwrap();
        fs::create_dir_all(target.join("payload")).unwrap();

        let old_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_BASE);
        let new_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(FIXED_MTIME_UPDATED);

        write_file_with_mtime(
            &donor.join("payload/.diff-dirs-leaf-7-0"),
            b"legitimate-lookalike-new",
            new_mtime,
            "lookalike donor",
        )
        .unwrap();
        write_file_with_mtime(
            &donor.join("payload/.diff-dirs-stage-7-0/keep.txt"),
            b"inside-lookalike-stage-dir",
            new_mtime,
            "lookalike stage donor",
        )
        .unwrap();
        write_file_with_mtime(
            &target.join("payload/.diff-dirs-leaf-7-0"),
            b"old",
            old_mtime,
            "lookalike target",
        )
        .unwrap();

        let (report, _snap) = run_stream_once(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::AtomicStagedReplace),
            &donor,
            &[&target],
            CopyPolicy::Copy,
        )
        .expect("sync with legitimate lookalike names should succeed");
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);

        verify_tree_exact(&donor, &target)
            .expect("legitimate lookalike .diff-dirs-leaf-* and .diff-dirs-stage-* must pass exact verification");
    }
}
