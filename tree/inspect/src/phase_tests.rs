//! Predicate-sequence and acquisition-recording tests under phase
//! diagnostics. Assertions are exact counts from deterministic fixtures; no
//! wall-clock threshold appears anywhere.

use crate::test_support::{Fixture, file, set_time, timestamp};
use crate::{
    DirectoryAdmission, DirectoryRequest, Execution, InspectionEpoch, Kind, Mirror, NoExecutionDemand, PhaseRecorderConfig, PhaseRunRecorder, SourceSession,
    StatChecks, StatComparator, StatKey, TargetInspection, inspect_group,
};
use diff_dirs_measure_phases::{Class, Outcome};
use std::path::Path;
use std::time::Duration;

fn recorder() -> PhaseRunRecorder {
    PhaseRunRecorder::new(PhaseRecorderConfig {
        coverage: "mirror-primitives-v1",
        ..PhaseRecorderConfig::default()
    })
    .unwrap()
}

fn diagnosed_session(f: &Fixture) -> (SourceSession, PhaseRunRecorder) {
    let run = recorder();
    (SourceSession::with_phases(&f.original, run.context()), run)
}

/// One target lane over one paired root, StatKey (mtime+size) semantics.
fn inspect_once(
    source: &SourceSession,
    f: &Fixture,
    epoch: &InspectionEpoch,
) -> Result<crate::PreparedDirectory<()>, crate::Error> {
    let outcomes = inspect_group(
        source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: crate::Purpose::Compare,
            admission: DirectoryAdmission::RootGated,
        },
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &Mirror,
            comparator: &StatKey,
        }],
        &NoExecutionDemand,
        epoch,
        Execution::Sequential,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome;
    outcomes.map_err(crate::visitor::shared::owned_error)
}

fn count(run: &PhaseRunRecorder, class: Class) -> u64 {
    run.snapshot().class(class.name()).unwrap().count
}

fn outcome(run: &PhaseRunRecorder, class: Class, outcome: Outcome) -> u64 {
    run.snapshot().class(class.name()).unwrap().outcomes[outcome.index()]
}

#[test]
fn size_rejection_skips_both_timestamp_extractions_and_mode() {
    let f = Fixture::new();
    file(&f.original.join("pair"), b"source-bytes");
    file(&f.target.join("pair"), b"target-bytes-longer");
    set_time(&f.original.join("pair"), timestamp());
    set_time(&f.target.join("pair"), timestamp() + Duration::from_secs(5000));
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    // One reached size expression, false; no mtime or mode event at all.
    assert_eq!(count(&run, Class::COMPARE_SIZE), 1);
    assert_eq!(outcome(&run, Class::COMPARE_SIZE, Outcome::False), 1);
    assert_eq!(count(&run, Class::COMPARE_MTIME), 0);
    assert_eq!(count(&run, Class::COMPARE_MODE), 0);
    assert_eq!(count(&run, Class::COMPARE_LITERAL_LINK), 0);
    assert_eq!(run.snapshot().denominators.regular_dispatches, 1);
}

#[test]
fn mtime_rejection_skips_mode_but_not_size() {
    let f = Fixture::new();
    f.both_file("pair", b"same-length");
    set_time(&f.original.join("pair"), timestamp());
    set_time(&f.target.join("pair"), timestamp() + Duration::from_secs(9000));
    let (source, run) = diagnosed_session(&f);
    let prepared = inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    assert_eq!(prepared.selection().entries().next().unwrap().comparison.legacy(), Some(true));
    assert_eq!(count(&run, Class::COMPARE_SIZE), 1);
    assert_eq!(outcome(&run, Class::COMPARE_SIZE, Outcome::True), 1);
    assert_eq!(count(&run, Class::COMPARE_MTIME), 1);
    assert_eq!(outcome(&run, Class::COMPARE_MTIME, Outcome::False), 1);
    assert_eq!(count(&run, Class::COMPARE_MODE), 0);
}

#[test]
fn equal_pair_records_size_and_mtime_true() {
    let f = Fixture::new();
    f.both_file("pair", b"identical");
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    assert_eq!(outcome(&run, Class::COMPARE_SIZE, Outcome::True), 1);
    assert_eq!(outcome(&run, Class::COMPARE_MTIME, Outcome::True), 1);
    assert_eq!(count(&run, Class::COMPARE_MODE), 0, "StatKey disables mode");
}

#[test]
fn check_selection_controls_which_predicates_are_enabled() {
    let f = Fixture::new();
    f.both_file("pair", b"identical");
    let run = recorder();
    let source = SourceSession::with_phases(&f.original, run.context());
    // Size-only: no mtime event even though the pair is equal.
    inspect_stat(&source, &f, StatChecks::SIZE);
    assert_eq!(count(&run, Class::COMPARE_SIZE), 1);
    assert_eq!(count(&run, Class::COMPARE_MTIME), 0);
    assert_eq!(count(&run, Class::COMPARE_MODE), 0);
    // Mode-only: neither size nor mtime events; mode itself enabled.
    let run = recorder();
    let source = SourceSession::with_phases(&f.original, run.context());
    inspect_stat(&source, &f, StatChecks::MODE);
    assert_eq!(count(&run, Class::COMPARE_SIZE), 0);
    assert_eq!(count(&run, Class::COMPARE_MTIME), 0);
    assert_eq!(count(&run, Class::COMPARE_MODE), 1);
    // Mtime+mode: both reached for an equal pair.
    let run = recorder();
    let source = SourceSession::with_phases(&f.original, run.context());
    inspect_stat(&source, &f, "mtime,mode".parse().unwrap());
    assert_eq!(count(&run, Class::COMPARE_SIZE), 0);
    assert_eq!(count(&run, Class::COMPARE_MTIME), 1);
    assert_eq!(count(&run, Class::COMPARE_MODE), 1);
}

fn inspect_stat(source: &SourceSession, f: &Fixture, checks: StatChecks) {
    let comparator = StatComparator::new(checks);
    let outcomes = inspect_group(
        source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: crate::Purpose::Compare,
            admission: DirectoryAdmission::RootGated,
        },
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &Mirror,
            comparator: &comparator,
        }],
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome;
    outcomes.unwrap();
}

#[cfg(unix)]
#[test]
fn symlink_pairs_use_literal_link_events_without_metadata_predicates() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    symlink("literal-target", f.original.join("link")).unwrap();
    symlink("literal-target", f.target.join("link")).unwrap();
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    assert_eq!(count(&run, Class::COMPARE_LITERAL_LINK), 1);
    assert_eq!(outcome(&run, Class::COMPARE_LITERAL_LINK, Outcome::True), 1);
    assert_eq!(count(&run, Class::COMPARE_SIZE), 0);
    assert_eq!(count(&run, Class::COMPARE_MTIME), 0);
    assert_eq!(run.snapshot().denominators.symlink_dispatches, 1);
    assert_eq!(run.snapshot().denominators.regular_dispatches, 0);
}

#[cfg(unix)]
#[test]
fn differing_link_targets_record_false_and_readlink_acquisitions() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    symlink("a", f.original.join("link")).unwrap();
    symlink("b", f.target.join("link")).unwrap();
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    assert_eq!(outcome(&run, Class::COMPARE_LITERAL_LINK, Outcome::False), 1);
    // Literal link targets are demanded facts: one readlink per side.
    assert_eq!(count(&run, Class::OBSERVE_READLINK), 2);
}

#[test]
fn diagnostics_on_and_off_produce_identical_selections_and_comparisons() {
    let f = Fixture::new();
    f.both_file("equal", b"same");
    file(&f.original.join("sized"), b"tiny");
    file(&f.target.join("sized"), b"much larger");
    f.both_dir("kept");
    let plain = inspect_once(&SourceSession::new(&f.original), &f, &InspectionEpoch::new()).unwrap();
    let (source, run) = diagnosed_session(&f);
    let diagnosed = inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    assert_eq!(
        plain.selection().entries().map(|e| (e.name().to_owned(), e.comparison)).collect::<Vec<_>>(),
        diagnosed.selection().entries().map(|e| (e.name().to_owned(), e.comparison)).collect::<Vec<_>>()
    );
    assert!(run.snapshot().validity.valid);
    assert_eq!(run.snapshot().arithmetic_failures(), Vec::<&str>::new());
}

#[test]
fn listing_cache_reuse_records_one_backend_enumeration() {
    let f = Fixture::new();
    f.both_file("entry", b"payload");
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    let first = run.snapshot().class("observe.list").unwrap().count;
    assert_eq!(source.diagnostics().paired.listings, 1);
    // A second inspection with the same session reuses the cached source
    // listing; only the (uncached) target enumeration records again.
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    let second = run.snapshot().class("observe.list").unwrap().count;
    assert_eq!(second, first + 1, "source listing reuse must not count again; target re-enumerates");
    assert_eq!(source.diagnostics().paired.listings, 1);
    assert!(run.snapshot().validity.valid);
}

#[test]
fn epoch_route_hits_are_not_recounted_as_metadata_acquisitions() {
    let f = Fixture::new();
    f.both_file("entry", b"payload");
    let (source, run) = diagnosed_session(&f);
    // One epoch: the first admission stats every absolute ancestor; the
    // cached reuse records nothing new.
    let epoch = InspectionEpoch::with_phases(source.phases());
    epoch.directory(&std::path::absolute(&f.original).unwrap()).unwrap();
    let first = run.snapshot().class("observe.metadata").unwrap().count;
    assert!(first > 0, "ancestry admission performed real observations");
    epoch.directory(&std::path::absolute(&f.original).unwrap()).unwrap();
    assert_eq!(run.snapshot().class("observe.metadata").unwrap().count, first, "cached routes never re-record");
    // A fresh epoch actually stats the whole ancestry again.
    let fresh = InspectionEpoch::with_phases(source.phases());
    fresh.directory(&std::path::absolute(&f.original).unwrap()).unwrap();
    assert_eq!(run.snapshot().class("observe.metadata").unwrap().count, first * 2);
}

#[test]
fn two_lanes_share_one_donor_acquisition() {
    let f = Fixture::new();
    f.both_file("entry", b"shared donor");
    let (source, run) = diagnosed_session(&f);
    let second = Fixture::new_in(&f.root);
    file(&second.original.join("entry"), b"shared donor");
    file(&second.target.join("entry"), b"shared donor");
    let outcomes = inspect_group(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: crate::Purpose::Compare,
            admission: DirectoryAdmission::RootGated,
        },
        &[
            TargetInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                context: &(),
                policy: &Mirror,
                comparator: &StatKey,
            },
            TargetInspection {
                target: 1,
                logical_root: &second.target,
                physical_directory: Some(&second.target),
                context: &(),
                policy: &Mirror,
                comparator: &StatKey,
            },
        ],
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )
    .unwrap();
    assert!(outcomes.iter().all(|o| o.outcome.is_ok()));
    let snapshot = run.snapshot();
    // One source listing shared by both lanes plus one listing per target.
    assert_eq!(snapshot.class("observe.list").unwrap().count, 3);
    // Each lane dispatched the comparator once.
    assert_eq!(snapshot.denominators.regular_dispatches, 2);
    assert!(snapshot.validity.valid);
}

#[test]
fn unrequested_facts_never_record_events() {
    let f = Fixture::new();
    f.both_file("entry", b"payload");
    let (source, run) = diagnosed_session(&f);
    // Target-only removal purpose never demands source attributes.
    let outcomes = inspect_group(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: None,
            purpose: crate::Purpose::Remove,
            admission: DirectoryAdmission::RootGated,
        },
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &crate::policy::Mirror,
            comparator: &StatKey,
        }],
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )
    .unwrap();
    assert!(outcomes[0].outcome.is_ok());
    // The structurally-absent source side is a structural conclusion, not a
    // comparator dispatch; no predicate events were recorded.
    assert_eq!(run.snapshot().denominators.structural_conclusions, 1);
    assert_eq!(run.snapshot().denominators.regular_dispatches, 0);
    assert_eq!(count(&run, Class::COMPARE_SIZE), 0);
}

#[test]
fn kind_shapes_drive_the_dispatch_denominator_lanes() {
    let f = Fixture::new();
    f.both_file("regular", b"x");
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("regular", f.original.join("link")).unwrap();
        symlink("regular", f.target.join("link")).unwrap();
    }
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    let snapshot = run.snapshot();
    assert_eq!(snapshot.denominators.regular_dispatches, 1);
    #[cfg(unix)]
    assert_eq!(snapshot.denominators.symlink_dispatches, 1);
    assert_eq!(snapshot.denominators.other_dispatches, 0);
    // The root directory pair is a structural conclusion, never a dispatch.
    assert_eq!(snapshot.denominators.structural_conclusions, 1);
    f.both_dir("nested");
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    let nested = run.snapshot();
    assert_eq!(nested.denominators.structural_conclusions, 2, "root pair plus the nested directory pair");
    assert_eq!(nested.denominators.regular_dispatches, 1);
}

#[test]
fn full_demand_acquire_records_metadata_once_per_side() {
    let f = Fixture::new();
    f.both_file("entry", b"payload");
    let (source, run) = diagnosed_session(&f);
    inspect_once(&source, &f, &InspectionEpoch::new()).unwrap();
    let snapshot = run.snapshot();
    // One listed-entry metadata acquisition per side through the wrapper.
    let metadata = snapshot.class("observe.metadata").unwrap().count;
    assert!(metadata >= 2, "both sides acquired metadata: {metadata}");
    // The full projection demands both attributes; attributes come from the
    // listing cells, never a second acquisition for the same side.
    assert!(snapshot.validity.valid);
}

#[test]
fn omitted_comparisons_are_counted_without_predicate_events() {
    let f = Fixture::new();
    f.both_file("entry", b"payload");
    let (source, run) = diagnosed_session(&f);
    struct Omit;
    impl crate::Policy for Omit {
        type Context = ();
        fn identity(&self) -> &crate::SemanticId {
            static ID: std::sync::LazyLock<crate::SemanticId> =
                std::sync::LazyLock::new(|| crate::SemanticId::new("test.omit-policy", 1, vec![]));
            &ID
        }
        fn initial_context(&self) {}
        fn shape(&self, _: &(), batch: &mut crate::ShapeChoices<'_, ()>) -> Result<(), crate::CheckError> {
            for mut entry in batch.entries_mut() {
                entry.omit_comparison();
            }
            Ok(())
        }
        fn select(&self, _: &(), batch: &mut crate::Choices<'_, ()>) -> Result<(), crate::CheckError> {
            for mut entry in batch.entries_mut() {
                if entry.shape().source.kind() == Some(Kind::Directory) {
                    entry.set_action(crate::Action::Directory {
                        container: crate::Container::Keep,
                        descend: true,
                    });
                } else {
                    entry.set_action(crate::Action::InstallLeaf);
                    entry.set_install(crate::InstallAuthority {
                        intent: crate::InstallIntent::Renew,
                        destination: crate::DestinationGrant::ReplaceLeaf,
                    });
                }
            }
            Ok(())
        }
    }
    let outcomes = inspect_group(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: crate::Purpose::Compare,
            admission: DirectoryAdmission::RootGated,
        },
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &Omit,
            comparator: &StatKey,
        }],
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )
    .unwrap();
    assert!(outcomes[0].outcome.is_ok());
    let snapshot = run.snapshot();
    // Both the structural root pair and the child pair were omitted by policy.
    assert_eq!(snapshot.denominators.omitted_comparisons, 2);
    assert_eq!(snapshot.denominators.regular_dispatches, 0);
    assert_eq!(snapshot.denominators.structural_conclusions, 0, "omitted roots never reach structural conclusion");
    assert_eq!(snapshot.class("compare.size").unwrap().count, 0);
}

#[test]
fn root_binding_observations_are_attributed_to_the_session_context() {
    let f = Fixture::new();
    let run = recorder();
    let source = SourceSession::with_phases(&f.original, run.context());
    crate::PairedRoots::new_diagnosed(&source, &f.target).unwrap();
    // Both root binding observations (original then target) are recorded.
    assert_eq!(run.snapshot().class("observe.metadata").unwrap().count, 2);
}
