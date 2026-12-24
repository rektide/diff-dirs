//! Same source builds against separate baseline/candidate snapshots; checks gates new APIs only.
use diff_dirs_perf_runner::{
    Result,
    scenario::{Case, Scenario},
};
use diff_dirs_sync::{CopyPolicy, Report};
use diff_dirs_transfer_sync as diff_dirs_sync;
use diff_dirs_tree_api as diff_dirs;
use std::{path::Path, time::Instant};

#[cfg(feature = "phase-diagnostics")]
use diff_dirs::{
    PhaseClass, PhaseOutcome, PhaseRecorderConfig, PhaseRunRecorder, PhaseSnapshot, PhaseStatus,
};

// The undiagnosed entrypoint compiles only into timing artifacts; diagnostic
// builds always attach a recorder.
#[cfg(not(feature = "phase-diagnostics"))]
fn apply(
    source: &Path,
    target: &Path,
    mode: &str,
    threads: usize,
    pool: &rayon::ThreadPool,
) -> Result<Report> {
    let limits =
        diff_dirs::ParallelLimits::new(std::num::NonZeroUsize::new(threads.max(1)).unwrap(), 256);
    #[cfg(feature = "checks")]
    if mode != "none" {
        use diff_dirs::{Check, CheckError, Entry};
        fn checked<C: Check>(
            source: &Path,
            target: &Path,
            threads: usize,
            pool: &rayon::ThreadPool,
            limits: diff_dirs::ParallelLimits,
            check: C,
        ) -> Result<Report> {
            Ok(if threads == 0 {
                diff_dirs_sync::mirror_checked(source, target, CopyPolicy::ReflinkRequired, check)?
            } else {
                diff_dirs_sync::mirror_checked_in_pool(
                    source,
                    target,
                    CopyPolicy::ReflinkRequired,
                    check,
                    pool,
                    limits,
                )?
            })
        }
        fn admin(entry: Entry<'_>) -> std::result::Result<(), CheckError> {
            if entry.name == ".git" || entry.name == ".jj" {
                return Err("administrative name".into());
            }
            Ok(())
        }
        return match mode {
            "noop" => checked(
                source,
                target,
                threads,
                pool,
                limits,
                |_: Entry<'_>| -> std::result::Result<(), CheckError> { Ok(()) },
            ),
            "admin" => checked(source, target, threads, pool, limits, admin),
            _ => Err("invalid check mode".into()),
        };
    }
    if mode != "none" {
        return Err("this artifact has no checked APIs".into());
    }
    Ok(if threads == 0 {
        diff_dirs_sync::mirror(source, target, CopyPolicy::ReflinkRequired)?
    } else {
        diff_dirs_sync::mirror_in_pool(source, target, CopyPolicy::ReflinkRequired, pool, limits)?
    })
}

/// Diagnosed entrypoint running the unified `SyncStream`-backed mirror facade
/// with the run's explicit phase-diagnostics recorder attached.
#[cfg(feature = "phase-diagnostics")]
fn apply_diagnosed(
    source: &Path,
    target: &Path,
    mode: &str,
    threads: usize,
    pool: &rayon::ThreadPool,
    recorder: &PhaseRunRecorder,
) -> Result<Report> {
    let limits =
        diff_dirs::ParallelLimits::new(std::num::NonZeroUsize::new(threads.max(1)).unwrap(), 256);
    #[cfg(feature = "checks")]
    if mode != "none" {
        use diff_dirs::{CheckError, Entry};
        fn admin(entry: Entry<'_>) -> std::result::Result<(), CheckError> {
            if entry.name == ".git" || entry.name == ".jj" {
                return Err("administrative name".into());
            }
            Ok(())
        }
        return match mode {
            "noop" => {
                let noop = |_: Entry<'_>| -> std::result::Result<(), CheckError> { Ok(()) };
                Ok(if threads == 0 {
                    diff_dirs_sync::mirror_checked_diagnosed(
                        source,
                        target,
                        CopyPolicy::ReflinkRequired,
                        noop,
                        recorder,
                    )?
                } else {
                    diff_dirs_sync::mirror_checked_in_pool_diagnosed(
                        source,
                        target,
                        CopyPolicy::ReflinkRequired,
                        noop,
                        pool,
                        limits,
                        recorder,
                    )?
                })
            }
            "admin" => Ok(if threads == 0 {
                diff_dirs_sync::mirror_checked_diagnosed(
                    source,
                    target,
                    CopyPolicy::ReflinkRequired,
                    admin,
                    recorder,
                )?
            } else {
                diff_dirs_sync::mirror_checked_in_pool_diagnosed(
                    source,
                    target,
                    CopyPolicy::ReflinkRequired,
                    admin,
                    pool,
                    limits,
                    recorder,
                )?
            }),
            _ => Err("invalid check mode".into()),
        };
    }
    if mode != "none" {
        return Err("this artifact has no checked APIs".into());
    }
    Ok(if threads == 0 {
        diff_dirs_sync::mirror_diagnosed(source, target, CopyPolicy::ReflinkRequired, recorder)?
    } else {
        diff_dirs_sync::mirror_in_pool_diagnosed(
            source,
            target,
            CopyPolicy::ReflinkRequired,
            pool,
            limits,
            recorder,
        )?
    })
}

/// Overhead self-report. There is no reliable per-event subtraction turning
/// instrumented nanoseconds into uninstrumented ones; these numbers describe
/// the instrument on this host, outside operation timing, and are never
/// subtracted from class durations or `api_ns`.
#[cfg(feature = "phase-diagnostics")]
#[derive(Clone, serde::Serialize)]
struct Calibration {
    loop_size: usize,
    serial_bare_ns: u128,
    serial_counter_only_ns: u128,
    serial_fully_timed_ns: u128,
    pool_fully_timed_ns: u128,
    /// Signed per-event estimates; noisy values may be negative.
    serial_per_event_ns: i64,
    pool_per_event_ns: i64,
    clock_pair_loop: usize,
    clock_pair_min_ns: u64,
    clock_pair_median_ns: u64,
    clock_pair_p95_ns: u64,
    clock_pair_zero_fraction: f64,
    histogram_mode: bool,
    pool_workers: usize,
}

#[cfg(feature = "phase-diagnostics")]
fn calibrate(workers: usize, histograms: bool) -> Calibration {
    use std::sync::atomic::{AtomicU64, Ordering};
    const LOOP: usize = 20_000;
    const CLOCKS: usize = 20_000;
    let bare = Instant::now();
    for _ in 0..LOOP {
        let empty = || ();
        empty();
    }
    let serial_bare_ns = bare.elapsed().as_nanos();
    let counter = AtomicU64::new(0);
    let counted = Instant::now();
    for _ in 0..LOOP {
        counter.fetch_add(1, Ordering::Relaxed);
    }
    let serial_counter_only_ns = counted.elapsed().as_nanos();
    let config = PhaseRecorderConfig {
        worker_shards: workers,
        histograms,
        coverage: "calibration",
        ..PhaseRecorderConfig::default()
    };
    let timed = PhaseRunRecorder::new(config.clone()).expect("calibration recorder");
    let context = timed.context();
    let full = Instant::now();
    for _ in 0..LOOP {
        let _ = context.operation(PhaseClass::OBSERVE_METADATA, || Ok::<(), ()>(()));
    }
    let serial_fully_timed_ns = full.elapsed().as_nanos();
    let pool_timed = PhaseRunRecorder::new(config).expect("calibration recorder");
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()
        .expect("calibration pool");
    let pool_full = Instant::now();
    pool.install(|| {
        for index in 0..LOOP {
            let worker = pool_timed.context().for_worker(index);
            let _ = worker.operation(PhaseClass::OBSERVE_METADATA, || Ok::<(), ()>(()));
        }
    });
    let pool_fully_timed_ns = pool_full.elapsed().as_nanos();
    let per =
        |total: u128, bare: u128| -> i64 { ((total as i128 - bare as i128) / LOOP as i128) as i64 };
    // Empty clock-pair distribution using the recorder's monotonic source.
    let mut zeros = 0usize;
    let mut pairs = Vec::with_capacity(CLOCKS);
    for _ in 0..CLOCKS {
        let start = Instant::now();
        let stop = Instant::now();
        let delta = stop.duration_since(start).as_nanos() as u64;
        if delta == 0 {
            zeros += 1;
        }
        pairs.push(delta);
    }
    pairs.sort_unstable();
    Calibration {
        loop_size: LOOP,
        serial_bare_ns,
        serial_counter_only_ns,
        serial_fully_timed_ns,
        pool_fully_timed_ns,
        serial_per_event_ns: per(serial_fully_timed_ns, serial_bare_ns),
        pool_per_event_ns: per(pool_fully_timed_ns, serial_bare_ns),
        clock_pair_loop: CLOCKS,
        clock_pair_min_ns: pairs[0],
        clock_pair_median_ns: pairs[CLOCKS / 2],
        clock_pair_p95_ns: pairs[(CLOCKS * 95) / 100],
        clock_pair_zero_fraction: zeros as f64 / CLOCKS as f64,
        histogram_mode: histograms,
        pool_workers: workers,
    }
}

#[cfg(feature = "phase-diagnostics")]
fn destination_row(index: usize, snapshot: &PhaseSnapshot) -> serde_json::Value {
    let classes: serde_json::Map<String, _> = snapshot
        .classes
        .iter()
        .filter(|class| {
            !matches!(
                class.status,
                PhaseStatus::Reserved | PhaseStatus::PlatformOpaque
            ) || class.count > 0
        })
        .map(|class| {
            let domain = PhaseClass::by_name(class.name)
                .expect("snapshot class from the declared table")
                .domain();
            let mut outcomes = serde_json::Map::new();
            for outcome in domain.outcomes() {
                outcomes.insert(
                    outcome.name().to_string(),
                    serde_json::json!(class.outcomes[outcome.index()]),
                );
            }
            let entry = serde_json::json!({
                "count": class.count,
                "duration_ns": class.duration_ns,
                "outcomes": outcomes,
                "histogram": class.histogram.as_ref().map(|h: &[u64; 65]| h.to_vec()),
            });
            (class.name.to_string(), entry)
        })
        .collect();
    serde_json::json!({
        "index": index,
        "valid": snapshot.validity.valid,
        "validity": {
            "valid": snapshot.validity.valid,
            "aborted_events": snapshot.validity.aborted_events,
            "active_guards": snapshot.validity.active_guards,
            "overflow": snapshot.validity.overflow,
            "clock_anomaly": snapshot.validity.clock_anomaly,
            "domain_mismatch": snapshot.validity.domain_mismatch,
        },
        "denominators": {
            "regular_dispatches": snapshot.denominators.regular_dispatches,
            "symlink_dispatches": snapshot.denominators.symlink_dispatches,
            "other_dispatches": snapshot.denominators.other_dispatches,
            "structural_conclusions": snapshot.denominators.structural_conclusions,
            "omitted_comparisons": snapshot.denominators.omitted_comparisons,
        },
        "events_recorded": snapshot.events_recorded,
        "clock_reads": snapshot.clock_reads,
        "shards_configured": snapshot.configured_shards,
        "shards_used": snapshot.used_shards,
        "allocated_bytes": snapshot.allocated_bytes,
        "classes": classes,
        "work": diff_dirs::PHASE_WORK_COUNTERS.iter().zip(snapshot.work).map(|(name,value)| (name.to_string(),serde_json::json!(value))).collect::<serde_json::Map<String,_>>(),
        "inactive_classes": snapshot
            .classes
            .iter()
            .filter(|class| matches!(class.status, PhaseStatus::Reserved | PhaseStatus::PlatformOpaque))
            .map(|class| serde_json::json!({"name": class.name, "status": format!("{:?}", class.status)}))
            .collect::<Vec<_>>(),
    })
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 5 || args[1] != "sample" {
        return Err("usage: operation sample CASE none|noop|admin THREADS".into());
    }
    let case = Case::load(Path::new(&args[2]))?;
    let mode = &args[3];
    let threads: usize = args[4].parse()?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .build()?;
    // Collector allocation and calibration precede the timer. Calibration
    // runs on an isolated calibration recorder, never the run's collectors.
    #[cfg(feature = "phase-diagnostics")]
    let calibration_started = Instant::now();
    #[cfg(feature = "phase-diagnostics")]
    let calibration = calibrate(threads.max(1), cfg!(feature = "phase-histograms"));
    #[cfg(feature = "phase-diagnostics")]
    let calibration_ns = calibration_started.elapsed().as_nanos();
    #[cfg(feature = "phase-diagnostics")]
    let recorders: Vec<_> = (0..case.destinations)
        .map(|_| {
            PhaseRunRecorder::new(PhaseRecorderConfig {
                worker_shards: threads.max(1),
                histograms: cfg!(feature = "phase-histograms"),
                coverage: "mirror-primitives-v1",
                ..PhaseRecorderConfig::default()
            })
        })
        .collect::<std::result::Result<_, _>>()?;
    let mut reports = Vec::with_capacity(case.destinations);
    let start = Instant::now();
    for (index, destination) in (0..case.destinations).map(|i| (i, case.target(i))) {
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            let _ = index;
            reports.push(apply(&case.source(), &destination, mode, threads, &pool)?);
        }
        #[cfg(feature = "phase-diagnostics")]
        reports.push(apply_diagnosed(
            &case.source(),
            &destination,
            mode,
            threads,
            &pool,
            &recorders[index],
        )?);
    }
    let api_ns = start.elapsed().as_nanos();
    // Snapshot, merge, validation and serialization follow the timer. Their
    // durations are self-reported; clock/counter work during execution stays
    // inside diagnostic api_ns and is never subtracted.
    #[cfg(feature = "phase-diagnostics")]
    let merged_started = Instant::now();
    #[cfg(feature = "phase-diagnostics")]
    let snapshots: Vec<_> = recorders.iter().map(PhaseRunRecorder::snapshot).collect();
    #[cfg(feature = "phase-diagnostics")]
    let mut total = snapshots
        .first()
        .cloned()
        .ok_or("case has no destinations")?;
    #[cfg(feature = "phase-diagnostics")]
    for snapshot in &snapshots[1..] {
        total = total
            .merge(snapshot)
            .map_err(|e| format!("destination merge failed: {e}"))?;
    }
    #[cfg(feature = "phase-diagnostics")]
    let snapshot_merge_ns = merged_started.elapsed().as_nanos();
    #[cfg(feature = "phase-diagnostics")]
    let validation_started = Instant::now();
    #[cfg(feature = "phase-diagnostics")]
    let failures = diagnostic_failures(&total, &snapshots, case.scenario, &reports);
    #[cfg(feature = "phase-diagnostics")]
    let counter_validation_ns = validation_started.elapsed().as_nanos();
    #[cfg(feature = "phase-diagnostics")]
    if !failures.is_empty() {
        return Err(format!("invalid phase diagnostics: {}", failures.join("; ")).into());
    }
    let verify = Instant::now();
    case.verify()?;
    let zero = reports.iter().all(|r| r.completed == Default::default());
    if case.scenario == Scenario::Clean && !zero {
        return Err("nonzero clean operations".into());
    }
    #[cfg(feature = "phase-diagnostics")]
    let zero_effect_phases = total
        .classes
        .iter()
        .filter(|class| class.name.starts_with("effect."))
        .all(|class| {
            class.count == 0
                && class.duration_ns == 0
                && class
                    .histogram
                    .as_ref()
                    .is_none_or(|h| h.iter().all(|&b| b == 0))
        });
    #[cfg(feature = "phase-diagnostics")]
    if case.scenario == Scenario::Clean && !zero_effect_phases {
        return Err("nonzero clean effect phases".into());
    }
    let completed: Vec<_> = reports
        .iter()
        .map(|r| {
            let p = &r.completed;
            serde_json::json!({
        "files_copied":p.files_copied,"files_reflinked":p.files_reflinked,"bytes_copied":p.bytes_copied,"bytes_reflinked":p.bytes_reflinked,
        "files_removed":p.files_removed,"directories_created":p.directories_created,"directories_removed":p.directories_removed,
        "links_created":p.symlinks_created,"links_removed":p.symlinks_removed,"directory_permissions_set":p.directory_permissions_set})
        })
        .collect();
    #[cfg(feature = "phase-diagnostics")]
    let estimated_recording_cost_ns: Option<u128> = (calibration.serial_per_event_ns > 0)
        .then(|| total.events_recorded as u128 * calibration.serial_per_event_ns as u128);
    #[cfg(feature = "phase-diagnostics")]
    let phase_counters = serde_json::json!({
        "schema": 1,
        "class_table": total.class_table,
        "coverage": total.coverage,
        "duration_scope": total.duration_scope,
        "histogram_layout": total.histogram_layout,
        "platform": std::env::consts::OS,
        "comparator": "diff-dirs.stat-key",
        "destinations": snapshots.iter().enumerate().map(|(index, snapshot)| destination_row(index, snapshot)).collect::<Vec<_>>(),
        "total": destination_row(0, &total),
        "validity": serde_json::json!({
            "valid": total.validity.valid,
            "invariants": failures,
            "arithmetic_failures": total.arithmetic_failures(),
            "zero_effect_phases": zero_effect_phases,
        }),
        "overhead": {
            "events_recorded": total.events_recorded,
            "clock_reads": total.clock_reads,
            "shards_configured": total.configured_shards,
            "shards_used": total.used_shards,
            "allocated_bytes": total.allocated_bytes,
            "denominator_updates": total.denominators.regular_dispatches + total.denominators.symlink_dispatches + total.denominators.other_dispatches
                + total.denominators.structural_conclusions + total.denominators.omitted_comparisons,
            "calibration": calibration,
            "calibration_ns": calibration_ns,
            "snapshot_merge_ns": snapshot_merge_ns,
            "counter_validation_ns": counter_validation_ns,
            "excluded_from_api_ns": ["snapshot_merge", "counter_validation", "json_emission", "fixture_verification"],
            "estimated_recording_cost_ns": estimated_recording_cost_ns,
            "estimated_recording_cost_note": "heuristic, not measured operation overhead; never subtracted",
        },
    });
    #[cfg(feature = "phase-diagnostics")]
    let measurement = "phase-diagnostic";
    #[cfg(not(feature = "phase-diagnostics"))]
    let measurement = "timing";
    #[cfg(not(feature = "phase-diagnostics"))]
    let phase_counters = serde_json::Value::Null;
    println!(
        "{}",
        serde_json::json!({"schema":2,
        "measurement": measurement,
        "scenario":case.scenario,"destinations":case.destinations,
        "mode":mode,"threads":threads,"api_ns":api_ns,"verification_ns":verify.elapsed().as_nanos(),"completed":completed,"zero_operations":zero,
        "phase_counters": phase_counters})
    );
    Ok(())
}

/// Cheap arithmetic, denominator, short-circuit and merge invariants. These
/// gates run beside the existing `zero_operations` check; the runner
/// re-checks the arithmetic independently rather than trusting this result.
#[cfg(feature = "phase-diagnostics")]
fn diagnostic_failures(
    total: &PhaseSnapshot,
    destinations: &[PhaseSnapshot],
    scenario: Scenario,
    reports: &[Report],
) -> Vec<String> {
    let mut failures = Vec::new();
    if !total.validity.valid {
        failures.push(format!("recorder validity: {:?}", total.validity));
    }
    failures.extend(total.arithmetic_failures().into_iter().map(String::from));
    if destinations.len() != reports.len() {
        failures.push("destination count mismatch".into());
    }
    for snapshot in destinations.iter().chain(std::iter::once(total)) {
        if !snapshot.validity.valid {
            failures.push("invalid destination snapshot".to_string());
            break;
        }
        let class = |name: &str| {
            snapshot
                .class(name)
                .cloned()
                .unwrap_or_else(|| unreachable!("class table missing {name}"))
        };
        let regular = snapshot.denominators.regular_dispatches;
        let symlink = snapshot.denominators.symlink_dispatches;
        // Built-in stat-family dispatch bounds. StatKey enables size+mtime;
        // mode is disabled and must stay zero.
        let (size, mtime, mode, link) = (
            class("compare.size"),
            class("compare.mtime"),
            class("compare.mode"),
            class("compare.literal_link"),
        );
        if size.count > regular || mtime.count > regular {
            failures.push("stat attempts exceed regular dispatches".into());
        }
        if link.count > symlink {
            failures.push("literal-link attempts exceed symlink dispatches".into());
        }
        if mode.count != 0 {
            failures.push("disabled mode check recorded events".into());
        }
        // Short circuit: mtime attempts cannot exceed size's true outcomes
        // (size enabled for every builtin dispatch here).
        if mtime.count > size.outcomes[PhaseOutcome::True.index()] {
            failures.push("mtime attempts exceed equal-size outcomes".into());
        }
        if scenario == Scenario::Clean
            && snapshot
                .classes
                .iter()
                .filter(|class| class.name.starts_with("effect."))
                .any(|class| class.count != 0)
        {
            failures.push("clean run recorded effect work".into());
        }
    }
    failures
}

#[cfg(test)]
mod phases_tests {
    //! Row-shape tests for the instrument's own emission gates. Timing uses
    //! no wall-clock thresholds; every check is structural.
    #[allow(unused_imports)]
    use super::Scenario;
    #[cfg(feature = "phase-diagnostics")]
    use super::{
        PhaseClass, PhaseRecorderConfig, PhaseRunRecorder, destination_row, diagnostic_failures,
    };
    #[cfg(feature = "phase-diagnostics")]
    #[test]
    fn clean_gate_rejects_injected_effect_work() {
        let recorder = PhaseRunRecorder::new(PhaseRecorderConfig {
            coverage: "mirror-primitives-v1",
            ..PhaseRecorderConfig::default()
        })
        .unwrap();
        recorder
            .context()
            .operation::<(), ()>(PhaseClass::EFFECT_CLONE, || Ok(()))
            .unwrap();
        let snapshot = recorder.snapshot();
        let failures = diagnostic_failures(
            &snapshot,
            std::slice::from_ref(&snapshot),
            Scenario::Clean,
            &[],
        );
        assert!(failures.iter().any(|f| f.contains("effect work")));
    }

    #[cfg(feature = "phase-diagnostics")]
    #[test]
    fn valid_empty_snapshot_passes_every_gate() {
        let recorder = PhaseRunRecorder::new(PhaseRecorderConfig {
            coverage: "mirror-primitives-v1",
            ..PhaseRecorderConfig::default()
        })
        .unwrap();
        let snapshot = recorder.snapshot();
        let reports = vec![crate::diff_dirs_sync::Report {
            planned: 0,
            completed: Default::default(),
            policy: Default::default(),
            observed: None,
        }];
        assert!(
            diagnostic_failures(
                &snapshot,
                std::slice::from_ref(&snapshot),
                Scenario::Clean,
                &reports
            )
            .is_empty()
        );
        let row = destination_row(0, &snapshot);
        assert!(row["valid"].as_bool().unwrap());
    }
}
