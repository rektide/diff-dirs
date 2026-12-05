//! Called by run.sh as an integration test of the pinned scratch build.
#![cfg(all(target_os = "linux", feature = "assessment-lowering-experiment"))]

use std::ffi::OsStr;
use std::fs;
use std::os::unix::{
    fs::{MetadataExt, PermissionsExt, symlink},
    net::UnixListener,
};
use std::path::{Path, PathBuf};

use diff_dirs_transfer_sync::{Applier, CopyPolicy, assessment_lowering::Ready};
use diff_dirs_tree_inspect::{
    Comparison, DirectoryAdmission, DirectoryRequest, Execution, InspectionEpoch, Mirror, NoExecutionDemand, SourceCacheLimits, SourceSession,
    StatKey, TargetInspection,
    assessment_lowering::{Joined, ObservedEntry, Sides},
    inspect_group,
};

struct Fixture {
    _dir: tempfile::TempDir,
    donor: PathBuf,
    targets: [PathBuf; 2],
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let donor = dir.path().join("donor");
        let targets = [dir.path().join("A"), dir.path().join("B")];
        fs::create_dir_all(donor.join("new/empty")).unwrap();
        fs::write(donor.join("new/a"), b"donor\n").unwrap();
        symlink("a", donor.join("new/link")).unwrap();
        fs::set_permissions(donor.join("new"), fs::Permissions::from_mode(0o751)).unwrap();
        fs::set_permissions(donor.join("new/a"), fs::Permissions::from_mode(0o640)).unwrap();
        fs::set_permissions(donor.join("new/empty"), fs::Permissions::from_mode(0o710)).unwrap();
        fs::create_dir(&targets[0]).unwrap();
        fs::create_dir_all(targets[1].join("new/empty")).unwrap();
        fs::create_dir(targets[1].join("new/a")).unwrap();
        fs::write(targets[1].join("new/a/old"), b"B only\n").unwrap();
        Self { _dir: dir, donor, targets }
    }
    fn applier(&self, lane: usize) -> Applier<Mirror, StatKey> {
        Applier::new_policy(&self.donor, &self.targets[lane], CopyPolicy::Copy, Mirror, StatKey).unwrap()
    }
    fn source(&self) -> SourceSession {
        SourceSession::with_cache_limits(
            &self.donor,
            Default::default(),
            SourceCacheLimits {
                batches: 0,
                charged_capacity: 0,
            },
        )
    }
    fn snapshots(&self) -> [Vec<Snapshot>; 3] {
        [&self.donor, &self.targets[0], &self.targets[1]].map(|root| snapshot(root))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    path: PathBuf,
    inode: u64,
    mode: u32,
    mtime: (i64, i64),
    ctime: (i64, i64),
    contents: Option<Vec<u8>>,
    link: Option<PathBuf>,
}
fn snapshot(root: &Path) -> Vec<Snapshot> {
    fn collect(root: &Path, path: &Path, entries: &mut Vec<Snapshot>) {
        let m = fs::symlink_metadata(path).unwrap();
        entries.push(Snapshot {
            path: path.strip_prefix(root).unwrap().to_owned(),
            inode: m.ino(),
            mode: m.mode(),
            mtime: (m.mtime(), m.mtime_nsec()),
            ctime: (m.ctime(), m.ctime_nsec()),
            contents: m.is_file().then(|| fs::read(path).unwrap()),
            link: m.is_symlink().then(|| fs::read_link(path).unwrap()),
        });
        if m.is_dir() {
            for child in fs::read_dir(path).unwrap() {
                collect(root, &child.unwrap().path(), entries);
            }
        }
    }
    let mut entries = Vec::new();
    collect(root, root, &mut entries);
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
}

// The recipe here is a caller-owned fold over physical presence and comparison.
// The directory's own slot counts in its parent. Empty interiors still finish.
type Counts = [usize; 4]; // equal, changed, source-only, target-only
fn finish(lane: usize, group: &Joined<'_>, children: &[Counts], emitted: &mut Vec<(usize, PathBuf, Counts)>) -> Counts {
    let mut counts = [0; 4];
    for entry in group.entries(lane).unwrap().unwrap() {
        let bucket = match (entry.shape.source.kind(), entry.shape.target, entry.comparison) {
            (Some(_), None, _) => 2,
            (None, Some(_), _) => 3,
            (Some(_), Some(_), Comparison::Equal) => 0,
            (Some(_), Some(_), Comparison::Different) => 1,
            _ => panic!("unassessed entry"),
        };
        counts[bucket] += 1;
    }
    for child in children {
        for (count, extra) in counts.iter_mut().zip(child) {
            *count += extra;
        }
    }
    emitted.push((lane, group.relative().to_owned(), counts));
    counts
}

fn entry<'a>(group: &'a Joined<'_>, lane: usize, name: &str) -> &'a ObservedEntry {
    group.entries(lane).unwrap().unwrap().iter().find(|e| e.name == name).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Observe,
    Prepare,
    Fail,
    Apply,
    Rescan,
}

fn run(mode: Mode) {
    let f = Fixture::new();
    let before = f.snapshots();
    let binding = f.applier(0);
    assert_eq!(binding.original(), f.donor);
    assert_eq!(binding.target(), f.targets[0]);
    let source = f.source();
    let epoch = InspectionEpoch::new();
    let root = Joined::root(&source, &epoch, &f.targets);
    let new = root.descend(OsStr::new("new")).unwrap();
    assert_eq!(new.sides(0).unwrap(), Sides { source: true, target: false });
    assert_eq!(new.sides(1).unwrap(), Sides { source: true, target: true });
    let empty = new.descend(OsStr::new("empty")).unwrap();
    let observed = source.diagnostics();
    assert_eq!(observed.paired.listings, 3);
    assert_eq!(observed.active_batches, 3);
    assert_eq!(observed.retained_batches, 0);
    assert_eq!(observed.paired.link_acquisitions, 0);
    assert!(entry(&new, 0, "link").facts().source.unwrap().literal_link.known().is_none());
    assert!(entry(&new, 1, "link").facts().source.unwrap().literal_link.known().is_none());

    let mut emitted = Vec::new();
    let a_empty = finish(0, &empty, &[], &mut emitted);
    let a_new = finish(0, &new, &[a_empty], &mut emitted);
    let a_root = finish(0, &root, &[a_new], &mut emitted);
    let mut ready = None;
    if !matches!(mode, Mode::Observe) {
        match Ready::prepare(&binding, &root, &new, &empty, matches!(mode, Mode::Fail)) {
            Err(failure) if matches!(mode, Mode::Fail) => {
                assert!(failure.primary.cause.to_string().contains("read link (injected)"));
                assert_eq!(failure.primary.path, f.donor.join("new/link"));
                assert_eq!(failure.completed, Default::default());
            }
            other => {
                assert!(!matches!(mode, Mode::Fail), "injection unexpectedly returned a ready batch");
                let validated = other.unwrap();
                assert_eq!(validated.batches().map(|b| b.selection().len()), [1, 3, 0]);
                assert_eq!(validated.batches().map(|b| b.selection().coverage().planned), [1, 3, 0]);
                assert_eq!(validated.literal_link(), Path::new("a"));
                ready = Some(validated);
            }
        }
    }
    let lowered = source.diagnostics();
    assert_eq!(lowered.paired.listings, observed.paired.listings);
    assert_eq!(lowered.opaque.listings, 0);
    assert_eq!(lowered.paired.link_acquisitions, u64::from(!matches!(mode, Mode::Observe)));
    assert!(entry(&new, 0, "link").facts().source.unwrap().literal_link.known().is_none());
    assert!(entry(&new, 1, "link").facts().source.unwrap().literal_link.known().is_none());

    // B keeps going even after a refused A lowering. The collision's physical
    // directory belongs to B only; the donor regular leaf is never descended.
    let collision = new.descend(OsStr::new("a")).unwrap();
    assert!(collision.entries(0).is_none());
    assert_eq!(collision.sides(1).unwrap(), Sides { source: false, target: true });
    let b_old = finish(1, &collision, &[], &mut emitted);
    let b_empty = finish(1, &empty, &[], &mut emitted);
    let b_new = finish(1, &new, &[b_old, b_empty], &mut emitted);
    let b_root = finish(1, &root, &[b_new], &mut emitted);
    assert_eq!(a_root, [0, 0, 4, 0]);
    assert_eq!(b_root, [2, 1, 1, 1]);
    let expected = [
        (0, "new/empty", [0, 0, 0, 0]),
        (0, "new", [0, 0, 3, 0]),
        (0, "", [0, 0, 4, 0]),
        (1, "new/a", [0, 0, 0, 1]),
        (1, "new/empty", [0, 0, 0, 0]),
        (1, "new", [1, 1, 1, 1]),
        (1, "", [2, 1, 1, 1]),
    ]
    .map(|(lane, path, counts)| (lane, PathBuf::from(path), counts));
    assert_eq!(emitted, expected);
    drop(collision);
    drop(empty);
    drop(new);
    drop(root);
    let released = source.diagnostics();
    assert_eq!(released.active_batches, 0);
    assert_eq!(released.retained_batches, 0);
    assert_eq!(f.snapshots(), before);
    eprintln!(
        "{mode:?}: donor after observe/lower: listings {}/{}, metadata {}/{}, link attempts {}/{}, caller finishes {}",
        observed.paired.listings,
        lowered.paired.listings,
        observed.paired.metadata_acquisitions,
        lowered.paired.metadata_acquisitions,
        observed.paired.link_acquisitions,
        lowered.paired.link_acquisitions,
        emitted.len(),
    );

    if matches!(mode, Mode::Apply | Mode::Rescan) {
        let (result, final_diagnostics) = ready.unwrap().apply(matches!(mode, Mode::Apply));
        let report = result.unwrap();
        assert!(report.policy.satisfied);
        assert_eq!(report.planned, 4);
        assert_eq!(report.completed.files_copied, 1);
        assert_eq!(report.completed.bytes_copied, 6);
        assert_eq!(report.completed.symlinks_created, 1);
        assert_eq!(report.completed.directories_created, 2);
        assert_eq!(
            report.completed.files_removed + report.completed.directories_removed + report.completed.symlinks_removed,
            0
        );
        assert_eq!(fs::read(f.targets[0].join("new/a")).unwrap(), b"donor\n");
        assert_eq!(fs::read_link(f.targets[0].join("new/link")).unwrap(), Path::new("a"));
        assert_eq!(fs::read_dir(f.targets[0].join("new/empty")).unwrap().count(), 0);
        for path in ["new", "new/a", "new/empty"] {
            let donor = fs::symlink_metadata(f.donor.join(path)).unwrap();
            let installed = fs::symlink_metadata(f.targets[0].join(path)).unwrap();
            assert_eq!(installed.mode(), donor.mode());
            if donor.is_file() {
                assert_eq!(installed.modified().unwrap(), donor.modified().unwrap());
            }
        }
        let after = f.snapshots();
        let final_names: Vec<_> = after[1].iter().map(|e| e.path.as_path()).collect();
        assert_eq!(final_names, ["", "new", "new/a", "new/empty", "new/link"].map(Path::new));
        assert_eq!(after[0], before[0]);
        assert_eq!(after[2], before[2]);
        assert_eq!(final_diagnostics.paired, released.paired);
        let relist = if matches!(mode, Mode::Rescan) { 2 } else { 0 };
        assert_eq!(final_diagnostics.opaque.listings, relist);
        assert_eq!(final_diagnostics.opaque.link_acquisitions, u64::from(matches!(mode, Mode::Rescan)));
        assert_eq!(final_diagnostics.active_batches, 0);
        assert_eq!(final_diagnostics.retained_batches, 0);
        eprintln!(
            "{mode:?}: opaque counters {:?}; actual progress {:?}",
            final_diagnostics.opaque, report.completed
        );
    }
}

#[test]
fn observe_only() {
    run(Mode::Observe);
}
#[test]
fn validate_without_effects() {
    run(Mode::Prepare);
}
#[test]
fn failed_late_read_keeps_both_observations_honest() {
    run(Mode::Fail);
}
#[test]
fn execute_without_relisting() {
    run(Mode::Apply);
}
#[test]
fn stock_opaque_recursion_relists_with_no_active_or_idle_donor_cache() {
    run(Mode::Rescan);
}

#[test]
fn stock_selection_projects_same_facts_but_constructs_actions() {
    let f = Fixture::new();
    let before = f.snapshots();
    let source = f.source();
    let epoch = InspectionEpoch::new();
    let root = Joined::root(&source, &epoch, &f.targets);
    let new = root.descend(OsStr::new("new")).unwrap();
    let empty = new.descend(OsStr::new("empty")).unwrap();
    let collision = new.descend(OsStr::new("a")).unwrap();
    let control = f.source();
    let control_epoch = InspectionEpoch::new();
    let mut selected_slots = 0;
    for group in [&root, &new, &empty, &collision] {
        let relative = group.relative();
        let from = f.donor.join(relative);
        let routes = f.targets.each_ref().map(|p| p.join(relative));
        let lanes: Vec<_> = (0..2)
            .filter_map(|target| {
                let sides = group.sides(target)?;
                let physical_directory = sides.target.then_some(routes[target].as_path());
                if let Some(p) = physical_directory {
                    control_epoch.directory(p).unwrap();
                }
                Some(TargetInspection {
                    target,
                    logical_root: &f.targets[target],
                    physical_directory,
                    context: &(),
                    policy: &Mirror,
                    comparator: &StatKey,
                })
            })
            .collect();
        let request = DirectoryRequest {
            relative,
            source_directory: (0..2).filter_map(|i| group.sides(i)).any(|s| s.source).then_some(from.as_path()),
            purpose: diff_dirs_tree_inspect::Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        };
        for result in inspect_group(&control, request, &lanes, &NoExecutionDemand, &control_epoch, Execution::Sequential).unwrap() {
            let batch = result.outcome.unwrap();
            let stock: Vec<_> = batch
                .selection()
                .entries()
                .map(|e| (e.name().to_owned(), e.shape(), e.comparison))
                .collect();
            let neutral: Vec<_> = group
                .entries(result.target)
                .unwrap()
                .unwrap()
                .iter()
                .map(|e| (e.name.clone(), e.shape, e.comparison))
                .collect();
            assert_eq!(stock, neutral);
            selected_slots += stock.len();
        }
    }
    assert_eq!(selected_slots, 9);
    assert_eq!(control.diagnostics().paired.listings, 3);
    assert_eq!(
        control.diagnostics().paired.metadata_acquisitions,
        source.diagnostics().paired.metadata_acquisitions
    );
    assert_eq!(control.diagnostics().paired.link_acquisitions, 0);
    assert_eq!(f.snapshots(), before);
}

#[test]
fn rejects_another_applier_or_another_parent_acquisition() {
    let f = Fixture::new();
    let before = f.snapshots();
    let source = f.source();
    let epoch = InspectionEpoch::new();
    let root = Joined::root(&source, &epoch, &f.targets);
    let other = Joined::root(&source, &epoch, &f.targets);
    let new = root.descend(OsStr::new("new")).unwrap();
    let empty = new.descend(OsStr::new("empty")).unwrap();
    assert!(Ready::prepare(&f.applier(1), &root, &new, &empty, false).is_err());
    assert!(Ready::prepare(&f.applier(0), &other, &new, &empty, false).is_err());
    assert_eq!(source.diagnostics().paired.link_acquisitions, 0);
    assert_eq!(f.snapshots(), before);
}

#[test]
fn failed_b_collision_is_an_error_not_a_zero_finish_for_b() {
    let f = Fixture::new();
    let _socket = UnixListener::bind(f.targets[1].join("new/a/socket")).unwrap();
    let before = f.snapshots();
    let source = f.source();
    let binding = f.applier(0);
    let epoch = InspectionEpoch::new();
    let root = Joined::root(&source, &epoch, &f.targets);
    let new = root.descend(OsStr::new("new")).unwrap();
    let empty = new.descend(OsStr::new("empty")).unwrap();
    let collision = new.descend(OsStr::new("a")).unwrap();
    assert!(collision.entries(0).is_none());
    let error = collision.entries(1).unwrap().err().unwrap();
    assert_eq!(error.path(), f.targets[1].join("new/a/socket"));
    let mut emitted = Vec::new();
    let b_empty = finish(1, &empty, &[], &mut emitted);
    let a_empty = finish(0, &empty, &[], &mut emitted);
    let a_new = finish(0, &new, &[a_empty], &mut emitted);
    assert_eq!(finish(0, &root, &[a_new], &mut emitted), [0, 0, 4, 0]);
    assert_eq!(b_empty, [0, 0, 0, 0]);
    assert_eq!(emitted.iter().filter(|(lane, _, _)| *lane == 1).count(), 1);
    assert!(Ready::prepare(&binding, &root, &new, &empty, false).is_ok());
    assert_eq!(f.snapshots(), before);
}
