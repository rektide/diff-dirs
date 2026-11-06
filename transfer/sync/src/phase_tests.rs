//! Effect-boundary and parallel-attribution tests under phase diagnostics.
//! Counts are exact for deterministic plans; failed attempts stay measured
//! while `Progress` semantics remain unchanged. No wall-clock thresholds.

use crate::{Applier, CopyPolicy, Failure, Postcheck, Progress, Report};
use diff_dirs_measure_phases::{Class, Outcome};
use diff_dirs_tree_inspect::{PhaseRecorderConfig, PhaseRunRecorder, SlotId};
use std::fs;
use std::path::Path;
use std::sync::Arc;

fn tempdir() -> tempfile::TempDir {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/sync-phase-tests");
    fs::create_dir_all(&path).unwrap();
    tempfile::tempdir_in(fs::canonicalize(&path).unwrap()).unwrap()
}

fn recorder() -> PhaseRunRecorder {
    PhaseRunRecorder::new(PhaseRecorderConfig {
        coverage: "mirror-primitives-v1",
        ..PhaseRecorderConfig::default()
    })
    .unwrap()
}

fn count(run: &PhaseRunRecorder, class: Class) -> u64 {
    run.snapshot().class(class.name()).unwrap().count
}

fn outcome(run: &PhaseRunRecorder, class: Class, outcome: Outcome) -> u64 {
    run.snapshot().class(class.name()).unwrap().outcomes[outcome.index()]
}

/// Whether ioctl_ficlone works in this directory's filesystem.
fn reflink_supported(dir: &Path) -> bool {
    let a = dir.join("probe-a");
    let b = dir.join("probe-b");
    fs::write(&a, b"probe").unwrap();
    let source = fs::File::open(&a).unwrap();
    let output = fs::OpenOptions::new().read(true).write(true).create_new(true).open(&b).unwrap();
    let cloned = rustix::fs::ioctl_ficlone(&output, &source).is_ok();
    drop((source, output));
    let _ = fs::remove_file(&a);
    let _ = fs::remove_file(&b);
    cloned
}

fn mirror_into(run: &PhaseRunRecorder, original: &Path, target: &Path, policy: CopyPolicy) -> Result<Report, Failure> {
    Applier::new(original, target, policy)?.mirror_diagnosed(run)
}

#[test]
fn first_fill_delta_and_clean_effect_events() {
    let owned = tempdir();
    let original = owned.path().join("original");
    let target = owned.path().join("target");
    fs::create_dir(&original).unwrap();
    fs::write(original.join("one"), b"one payload").unwrap();
    fs::create_dir(original.join("nested")).unwrap();
    fs::write(original.join("nested").join("two"), b"two payload").unwrap();
    let clone_capable = reflink_supported(owned.path());

    // First fill: every supported leaf/file class works and stays open.
    let run = recorder();
    let report = mirror_into(&run, &original, &target, CopyPolicy::ReflinkOrCopy).unwrap();
    assert_eq!(report.completed.files_copied + report.completed.files_reflinked, 2);
    assert_eq!(count(&run, Class::OBSERVE_OPEN_SOURCE), 2);
    assert_eq!(count(&run, Class::EFFECT_OPEN_OUTPUT), 2);
    assert_eq!(count(&run, Class::EFFECT_SET_MTIME), 2);
    // File preservation writes plus directory relax/finalize writes share the
    // set_permissions class by design; at least the two file writes exist.
    assert!(count(&run, Class::EFFECT_SET_PERMISSIONS) >= 2, "file permission preservation");
    assert_eq!(
        count(&run, Class::EFFECT_PUBLISH),
        2,
        "leaf publications; directories are creates, not publications"
    );
    assert!(count(&run, Class::EFFECT_CREATE_DIRECTORY) >= 1);
    if clone_capable {
        assert_eq!(count(&run, Class::EFFECT_CLONE), 2);
        assert_eq!(count(&run, Class::EFFECT_COPY), 0);
    } else {
        assert_eq!(count(&run, Class::EFFECT_CLONE), 2, "failed clone attempts are recorded");
        assert_eq!(count(&run, Class::EFFECT_TRUNCATE), 2);
        assert_eq!(count(&run, Class::EFFECT_COPY), 2, "fallback copies are recorded");
    }
    assert!(run.snapshot().validity.valid);

    // Delta: one changed file (size differs) plus one stale target leaf.
    fs::write(original.join("one"), b"one payload enlarged").unwrap();
    fs::write(target.join("stale"), b"obsolete").unwrap();
    let run = recorder();
    let report = mirror_into(&run, &original, &target, CopyPolicy::ReflinkOrCopy).unwrap();
    assert_eq!(report.completed.files_removed, 1);
    assert_eq!(count(&run, Class::EFFECT_REMOVE_LEAF), 1);
    assert!(count(&run, Class::OBSERVE_OPEN_SOURCE) >= 1, "the changed file is re-prepared");
    // The clean nested directory is comparison work only: no effects inside it.
    assert_eq!(count(&run, Class::EFFECT_CREATE_DIRECTORY), 0);
    assert!(run.snapshot().validity.valid);

    // Clean re-run: zero operations and every supported effect class zero.
    let run = recorder();
    let report = mirror_into(&run, &original, &target, CopyPolicy::ReflinkOrCopy).unwrap();
    assert_eq!(report.completed, Progress::default());
    for class in run.snapshot().classes {
        assert!(
            class.count == 0 || !class.name.starts_with("effect."),
            "clean run recorded {}: {}",
            class.name,
            class.count
        );
    }
}

#[test]
fn progress_is_identical_with_and_without_recording() {
    let owned = tempdir();
    let original = owned.path().join("original");
    fs::create_dir(&original).unwrap();
    fs::write(original.join("one"), b"payload").unwrap();
    let plain = {
        let target = owned.path().join("target-plain");
        Applier::new(&original, &target, CopyPolicy::Copy).unwrap().mirror().unwrap()
    };
    let run = recorder();
    let target = owned.path().join("target-diagnosed");
    let diagnosed = mirror_into(&run, &original, &target, CopyPolicy::Copy).unwrap();
    assert_eq!(plain.completed, diagnosed.completed);
    assert_eq!(plain.policy, diagnosed.policy);
    assert_eq!(count(&run, Class::EFFECT_COPY), 1);
}

#[test]
fn clone_failure_falls_back_to_copy_on_a_non_reflink_filesystem() {
    let shm = Path::new("/dev/shm");
    if !shm.is_dir() || reflink_supported(shm) {
        eprintln!("skipping: no non-reflink filesystem available to this test");
        return;
    }
    let owned = tempfile::tempdir_in(shm).unwrap();
    let original = owned.path().join("original");
    let target = owned.path().join("target");
    fs::create_dir(&original).unwrap();
    fs::write(original.join("one"), b"payload that must fall back to copy").unwrap();
    let run = recorder();
    let report = mirror_into(&run, &original, &target, CopyPolicy::ReflinkOrCopy).unwrap();
    assert_eq!(report.completed.files_copied, 1);
    // The failed clone and the successful fallback are both visible, with
    // the raw Result and Progress semantics unchanged.
    assert_eq!(outcome(&run, Class::EFFECT_CLONE, Outcome::Error), 1);
    assert_eq!(outcome(&run, Class::EFFECT_TRUNCATE, Outcome::Ok), 1);
    assert_eq!(outcome(&run, Class::EFFECT_COPY, Outcome::Ok), 1);
    assert!(run.snapshot().validity.valid, "a handled clone fallback is not a diagnostic abort");
}

#[cfg(unix)]
#[test]
fn clone_success_then_publish_failure_keeps_both_attempts_measured() {
    use crate::kernel::{BoundDestination, DirectoryScope, Phases};

    use diff_dirs_tree_inspect::{DestinationGrant, InspectionEpoch};
    use std::os::unix::fs::PermissionsExt;

    let owned = tempdir();
    let target = owned.path().join("target");
    fs::create_dir(&target).unwrap();
    let source = owned.path().join("donor");
    fs::write(&source, b"cloned then unpublished").unwrap();
    let run = recorder();
    let epoch = InspectionEpoch::with_phases(Some(&run.context()));
    let scope = DirectoryScope::new(&target, std::iter::empty());
    let staged = scope.stage_slot(SlotId(0), &target.join("leaf"), &epoch).unwrap();
    let metadata = fs::symlink_metadata(&source).unwrap();
    let leaf = crate::kernel::prepare_leaf(
        &source,
        diff_dirs_tree_inspect::SideFacts {
            comparison: diff_dirs_tree_inspect::Available::NotRequested,
            early: diff_dirs_tree_inspect::EarlyFacts::from_acquired_metadata(&metadata),
            kind: diff_dirs_tree_inspect::Kind::File,
            origin: diff_dirs_tree_inspect::FactOrigin::AcquiredMetadata,
            attributes: diff_dirs_tree_inspect::Available::Known(&metadata),
            literal_link: diff_dirs_tree_inspect::Available::NotRequested,
        },
        &staged,
        &target.join("leaf"),
        CopyPolicy::ReflinkOrCopy,
        Postcheck::None,
        Phases::from_epoch(&epoch),
    )
    .unwrap();
    // Make the publication rename itself fail after preparation succeeded.
    let leaf_path = target.join("leaf");
    let destination = BoundDestination::new(&leaf_path, &scope, DestinationGrant::ReplaceLeaf, None).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o500)).unwrap();
    let failed = crate::kernel::publish_leaf(leaf, &staged, &destination, &epoch);
    fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(failed.is_err());
    assert!(matches!(failed.as_ref().unwrap_err().primary.operation, "install prepared node"));
    // The successful clone stays measured; the failed publish is an error
    // outcome, and neither rolled back the other's accounting.
    assert_eq!(outcome(&run, Class::EFFECT_CLONE, Outcome::Ok), 1);
    assert_eq!(outcome(&run, Class::EFFECT_PUBLISH, Outcome::Error), 1);
    assert!(run.snapshot().validity.valid, "a failed primitive attempt is not a diagnostic abort");
    fs::remove_dir_all(&target).ok();
}

#[cfg(unix)]
#[test]
fn private_cleanup_failures_stay_measured_and_progress_unchanged() {
    use crate::kernel::Phases;
    use crate::kernel::{DirectoryEnd, DirectoryScope};
    use diff_dirs_tree_inspect::InspectionEpoch;
    use std::os::unix::fs::PermissionsExt;

    let owned = tempdir();
    let target = owned.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("installed"), b"payload").unwrap();
    let run = recorder();
    let epoch = InspectionEpoch::with_phases(Some(&run.context()));
    let scope = DirectoryScope::new(&target, std::iter::empty());
    let installed = {
        let staged = scope.stage_slot(SlotId(0), &target.join("installed"), &epoch).unwrap();
        let metadata = fs::symlink_metadata(target.join("installed")).unwrap();
        crate::kernel::prepare_leaf(
            &target.join("installed"),
            diff_dirs_tree_inspect::SideFacts {
                comparison: diff_dirs_tree_inspect::Available::NotRequested,
                early: diff_dirs_tree_inspect::EarlyFacts::from_acquired_metadata(&metadata),
                kind: diff_dirs_tree_inspect::Kind::File,
                origin: diff_dirs_tree_inspect::FactOrigin::AcquiredMetadata,
                attributes: diff_dirs_tree_inspect::Available::Known(&metadata),
                literal_link: diff_dirs_tree_inspect::Available::NotRequested,
            },
            &staged,
            &target.join("installed"),
            CopyPolicy::Copy,
            Postcheck::None,
            Phases::from_epoch(&epoch),
        )
        .unwrap()
    };
    // Take the incomplete path so cleanup runs remove_private: the arena and
    // the staged leaf must both be measured as private removal work.
    fs::set_permissions(&target, fs::Permissions::from_mode(0o500)).unwrap();
    let result = scope.finish(
        Err(Failure::invalid("inspect source leaf", &target, "injected")),
        DirectoryEnd::Retained,
        false,
        &epoch,
    );
    fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
    let _ = installed;
    assert!(
        count(&run, Class::EFFECT_REMOVE_DIRECTORY) + count(&run, Class::EFFECT_REMOVE_LEAF) >= 1,
        "private cleanup removals recorded"
    );
    assert!(count(&run, Class::EFFECT_SET_PERMISSIONS) >= 1, "cleanup permission writes recorded");
    assert!(run.snapshot().validity.valid);
    fs::remove_dir_all(&target).ok();
}

#[test]
fn postcheck_metadata_is_separate_from_metadata_writes() {
    use crate::kernel::{DirectoryScope, Phases};
    use diff_dirs_tree_inspect::InspectionEpoch;

    let owned = tempdir();
    let target = owned.path().join("target");
    fs::create_dir(&target).unwrap();
    let source = owned.path().join("donor");
    fs::write(&source, b"postchecked").unwrap();
    let metadata = fs::symlink_metadata(&source).unwrap();
    let facts = diff_dirs_tree_inspect::SideFacts {
        comparison: diff_dirs_tree_inspect::Available::NotRequested,
        early: diff_dirs_tree_inspect::EarlyFacts::from_acquired_metadata(&metadata),
        kind: diff_dirs_tree_inspect::Kind::File,
        origin: diff_dirs_tree_inspect::FactOrigin::AcquiredMetadata,
        attributes: diff_dirs_tree_inspect::Available::Known(&metadata),
        literal_link: diff_dirs_tree_inspect::Available::NotRequested,
    };
    let mut postcheck_counts = Vec::new();
    for postcheck in [Postcheck::None, Postcheck::Mtime] {
        let run = recorder();
        let epoch = InspectionEpoch::with_phases(Some(&run.context()));
        let scope = DirectoryScope::new(&target, std::iter::empty());
        let staged = scope.stage_slot(SlotId(0), &target.join("leaf"), &epoch).unwrap();
        crate::kernel::prepare_leaf(
            &source,
            facts,
            &staged,
            &target.join("leaf"),
            CopyPolicy::Copy,
            postcheck,
            Phases::from_epoch(&epoch),
        )
        .unwrap();
        // The mtime write is always one event; only the postcheck mode adds a
        // distinct descriptor metadata observation on top of route admissions.
        assert_eq!(count(&run, Class::EFFECT_SET_MTIME), 1);
        // The staged file's own write plus the private arena relax.
        assert!(count(&run, Class::EFFECT_SET_PERMISSIONS) >= 1);
        postcheck_counts.push(count(&run, Class::OBSERVE_METADATA));
        drop(scope);
    }
    assert!(
        postcheck_counts[1] > postcheck_counts[0],
        "descriptor postcheck is a separate observation from writes: {postcheck_counts:?}"
    );
}

#[test]
fn a_later_run_never_updates_the_previous_recorder() {
    let owned = tempdir();
    let original = owned.path().join("original");
    let target = owned.path().join("target");
    fs::create_dir(&original).unwrap();
    fs::write(original.join("one"), b"first").unwrap();
    let first = recorder();
    mirror_into(&first, &original, &target, CopyPolicy::Copy).unwrap();
    let frozen = first.snapshot();
    // Mutate and run again with a fresh recorder and its own session.
    fs::write(original.join("two"), b"second").unwrap();
    let second = recorder();
    mirror_into(&second, &original, &target, CopyPolicy::Copy).unwrap();
    assert_eq!(first.snapshot(), frozen, "the previous run's recorder is untouched");
    assert!(count(&second, Class::EFFECT_COPY) >= 1);
    assert!(second.snapshot().events_recorded > frozen.events_recorded);
}

#[test]
fn early_refusal_records_only_executed_work() {
    use diff_dirs_tree_inspect::{CheckError, Entry};
    let owned = tempdir();
    let original = owned.path().join("original");
    let target = owned.path().join("target");
    fs::create_dir(&original).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(original.join("keep"), b"kept").unwrap();
    fs::write(original.join("refuse"), b"refused").unwrap();
    fs::write(target.join("refuse"), b"stale").unwrap();
    let run = recorder();
    let applier = Applier::new_checked(&original, &target, CopyPolicy::Copy, |entry: Entry<'_>| -> Result<(), CheckError> {
        if entry.name == "refuse" { Err("administrative name".into()) } else { Ok(()) }
    })
    .unwrap();
    let failed = applier.mirror_diagnosed(&run).unwrap_err();
    assert!(!failed.primary.operation.is_empty());
    // Executed attempts remain visible with consistent arithmetic even though
    // the run stopped early and joined its outstanding work.
    assert!(run.snapshot().events_recorded > 0);
    assert!(run.snapshot().validity.valid, "a handled policy refusal is not a diagnostic abort");
    assert_eq!(run.snapshot().arithmetic_failures(), Vec::<&str>::new());
}

#[cfg(feature = "parallel")]
#[test]
fn pool_runs_record_across_shards_with_exact_totals() {
    let owned = tempdir();
    let original = owned.path().join("original");
    fs::create_dir(&original).unwrap();
    for index in 0..70 {
        fs::write(original.join(format!("file-{index:03}")), b"pool payload").unwrap();
    }
    // Serial reference counts.
    let serial = recorder();
    mirror_into(&serial, &original, &owned.path().join("target-serial"), CopyPolicy::Copy).unwrap();
    let serial_snapshot = serial.snapshot();

    let pool = Arc::new(rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap());
    let run = PhaseRunRecorder::new(PhaseRecorderConfig {
        worker_shards: 4,
        coverage: "mirror-primitives-v1",
        ..PhaseRecorderConfig::default()
    })
    .unwrap();
    let target = owned.path().join("target-pool");
    let applier = Applier::new(&original, &target, CopyPolicy::Copy).unwrap();
    let limits = diff_dirs_tree_compare::ParallelLimits::new(std::num::NonZeroUsize::new(4).unwrap(), 256);
    let report = pool.install(|| applier.mirror_in_pool_diagnosed(&run, &pool, limits).unwrap());
    assert_eq!(report.completed.files_copied, 70);
    let snapshot = run.snapshot();
    // Identical work on identical trees: per-class counts must match the
    // serial reference regardless of shard assignment.
    for (name, expected) in [
        ("effect.copy", serial_snapshot.class("effect.copy").unwrap().count),
        ("effect.publish", serial_snapshot.class("effect.publish").unwrap().count),
        ("compare.size", serial_snapshot.class("compare.size").unwrap().count),
    ] {
        assert_eq!(snapshot.class(name).unwrap().count, expected, "{name}");
    }
    assert!(snapshot.validity.valid);
    assert_eq!(snapshot.arithmetic_failures(), Vec::<&str>::new());
}

#[cfg(feature = "parallel")]
#[test]
fn concurrent_runs_on_one_pool_keep_exact_per_recorder_attribution() {
    let owned = tempdir();
    let original = owned.path().join("original");
    fs::create_dir(&original).unwrap();
    for index in 0..24 {
        fs::write(original.join(format!("file-{index:03}")), b"concurrent payload").unwrap();
    }
    // Reference: one serial run's counts.
    let reference = recorder();
    mirror_into(&reference, &original, &owned.path().join("target-ref"), CopyPolicy::Copy).unwrap();
    let expected = reference.snapshot();

    let pool = Arc::new(rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap());
    let runs: Vec<_> = (0..2)
        .map(|index| {
            let run = PhaseRunRecorder::new(PhaseRecorderConfig {
                worker_shards: 4,
                coverage: "mirror-primitives-v1",
                ..PhaseRecorderConfig::default()
            })
            .unwrap();
            let target = owned.path().join(format!("target-{index}"));
            let original = original.clone();
            let pool = Arc::clone(&pool);
            std::thread::spawn(move || {
                let applier = Applier::new(&original, &target, CopyPolicy::Copy).unwrap();
                let limits = diff_dirs_tree_compare::ParallelLimits::new(std::num::NonZeroUsize::new(4).unwrap(), 256);
                pool.install(|| applier.mirror_in_pool_diagnosed(&run, &pool, limits)).unwrap();
                run
            })
        })
        .collect();
    for handle in runs {
        let run = handle.join().unwrap();
        let snapshot = run.snapshot();
        assert_eq!(snapshot.class("effect.copy").unwrap().count, expected.class("effect.copy").unwrap().count);
        assert_eq!(snapshot.class("compare.size").unwrap().count, expected.class("compare.size").unwrap().count);
        assert!(snapshot.validity.valid, "each concurrent run owns its own collector");
    }
}
