use std::fs;
use std::path::{Path, PathBuf};

use diff_dirs_examples_assessment_first::fixture::{Fixture, scratch};
use diff_dirs_examples_assessment_first::{Counts, DirectoryResult, Result, Sides, assess_grouped, assess_legacy, coordinated, drift};
use diff_dirs_tree_api::{Action, NoVisitor, Purpose, inspect_directory};

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    relative: PathBuf,
    modified: std::time::SystemTime,
    contents: Option<Vec<u8>>,
    #[cfg(unix)]
    identity_and_mode: (u64, u32, i64, i64),
}

fn snapshot(root: &Path) -> Result<Vec<Entry>> {
    fn collect(root: &Path, at: &Path, output: &mut Vec<Entry>) -> Result<()> {
        let path = if at.as_os_str().is_empty() { root.to_owned() } else { root.join(at) };
        let metadata = fs::symlink_metadata(&path)?;
        output.push(Entry {
            relative: at.to_owned(),
            modified: metadata.modified()?,
            contents: metadata.is_file().then(|| fs::read(&path)).transpose()?,
            #[cfg(unix)]
            identity_and_mode: {
                use std::os::unix::fs::MetadataExt;
                (metadata.ino(), metadata.mode(), metadata.ctime(), metadata.ctime_nsec())
            },
        });
        if metadata.is_dir() {
            for entry in fs::read_dir(&path)? {
                collect(root, &at.join(entry?.file_name()), output)?;
            }
        }
        Ok(())
    }
    let mut entries = Vec::new();
    collect(root, Path::new(""), &mut entries)?;
    entries.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(entries)
}

fn snapshot_all(fixture: &Fixture) -> Result<Vec<Vec<Entry>>> {
    std::iter::once(&fixture.source).chain(&fixture.targets).map(|root| snapshot(root)).collect()
}

#[test]
fn plain_drift_reports_boundaries_without_writing() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let before = snapshot_all(&fixture)?;
    let mut a = Vec::new();
    let mut b = Vec::new();
    let a_summary = drift(&fixture.source, &fixture.targets[0], |diff| a.push(diff))?;
    let b_summary = drift(&fixture.source, &fixture.targets[1], |diff| b.push(diff))?;

    assert_eq!(a[0].files.changed, ["changed"]);
    assert_eq!(a[0].dirs.added, ["new"]);
    assert_eq!(a[0].dirs.removed, ["retired"]);
    assert_eq!(a.len(), 1);
    assert_eq!(a_summary.examined_directories, 1);
    assert_eq!(b.len(), 2);
    assert_eq!(b[1].dir, Path::new("new"));
    assert_eq!(b[1].files.added, ["a"]);
    assert_eq!(b[1].dirs.removed, ["a"]);
    assert_eq!(b_summary.examined_directories, 3); // including clean new/empty
    assert!(a_summary.is_complete() && b_summary.is_complete()); // the paired contract
    assert_eq!(snapshot_all(&fixture)?, before);
    Ok(())
}

#[test]
fn current_and_grouped_assessors_agree_on_exact_once_postorder_without_writes() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let before = snapshot_all(&fixture)?;
    let mut legacy = Vec::new();
    let mut grouped = Vec::new();
    assess_legacy(&fixture.source, &fixture.targets, |finish| legacy.push(finish))?;
    assert_eq!(snapshot_all(&fixture)?, before);
    assess_grouped(&fixture.source, &fixture.targets, |_, _, _| true, |finish| grouped.push(finish))?;
    assert_eq!(snapshot_all(&fixture)?, before);

    use Sides::{Both, SourceOnly, TargetOnly};
    let expected = [
        (1, "new/a", TargetOnly, (0, 0, 0, 1)),
        (0, "new/empty", SourceOnly, (0, 0, 0, 0)),
        (1, "new/empty", Both, (0, 0, 0, 0)),
        (0, "new", SourceOnly, (0, 0, 2, 0)),
        (1, "new", Both, (1, 1, 0, 1)),
        (0, "retired", TargetOnly, (0, 0, 0, 1)),
        (0, "", Both, (1, 1, 3, 2)),
        (1, "", Both, (3, 2, 0, 1)),
    ];
    assert_eq!(grouped, legacy);
    assert_eq!(
        grouped,
        expected.map(|(target, path, sides, (equal, changed, source_only, target_only))| DirectoryResult {
            target,
            relative: path.into(),
            sides,
            descendants: Counts {
                equal,
                changed,
                source_only,
                target_only
            },
            omitted_interiors: 0,
        })
    );
    Ok(())
}

#[test]
fn partial_coverage_does_not_treat_an_omitted_lane_as_empty_or_add_hidden_counts() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let before = snapshot_all(&fixture)?;
    let mut finishes = Vec::new();
    assess_grouped(
        &fixture.source,
        &fixture.targets,
        |target, path, _| !(target == 0 && path == Path::new("new/empty")),
        |finish| finishes.push(finish),
    )?;

    assert!(!finishes.iter().any(|f| f.target == 0 && f.relative == Path::new("new/empty")));
    assert!(
        finishes
            .iter()
            .any(|f| f.target == 1 && f.relative == Path::new("new/empty") && f.is_complete())
    );
    assert_eq!(
        finishes
            .iter()
            .filter(|finish| !finish.is_complete())
            .map(|finish| (finish.target, finish.relative.as_path(), finish.omitted_interiors))
            .collect::<Vec<_>>(),
        [(0, Path::new("new"), 1), (0, Path::new(""), 1)]
    );
    // Omitting the nonempty retired interior conserves its observed boundary
    // slot but does not guess how many hidden names are below it.
    let mut a_root = None;
    assess_grouped(
        &fixture.source,
        &fixture.targets,
        |target, path, _| !(target == 0 && path == Path::new("retired")),
        |finish| {
            if finish.target == 0 && finish.relative.as_os_str().is_empty() {
                a_root = Some(finish);
            }
        },
    )?;
    let root = a_root.unwrap();
    assert_eq!(root.omitted_interiors, 1);
    assert_eq!(root.descendants.target_only, 1);
    assert_eq!(snapshot_all(&fixture)?, before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn error_keeps_successful_finishes_and_does_not_close_unfinished_ancestors() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let _socket = std::os::unix::net::UnixListener::bind(fixture.targets[0].join("retired/socket"))?;
    let mut finishes = Vec::new();
    let error = assess_grouped(&fixture.source, &fixture.targets, |_, _, _| true, |finish| finishes.push(finish)).unwrap_err();
    assert!(error.to_string().contains("unsupported"), "{error}");
    assert_eq!(finishes.len(), 5);
    assert!(finishes.iter().all(|f| f.relative.starts_with("new") && f.is_complete()));
    Ok(())
}

#[test]
fn one_sided_comparison_need_not_be_called_copy_but_still_carries_work() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let source = &fixture.source;
    let a = &fixture.targets[0];
    let dir = Path::new("new");
    let compare = inspect_directory(source, a, dir, Some(&source.join(dir)), None, Purpose::Compare, &NoVisitor)?;
    let copy = inspect_directory(source, a, dir, Some(&source.join(dir)), None, Purpose::Copy, &NoVisitor)?;
    assert_eq!(compare.diff(), copy.diff());
    assert_eq!(compare.operations().entries().get(0).unwrap().action(), Some(Action::InstallLeaf));
    assert_eq!(
        compare.operations().entries().get(1).unwrap().action(),
        copy.operations().entries().get(1).unwrap().action()
    );
    assert_eq!(compare.work(), 2);
    Ok(())
}

#[test]
fn omitting_comparison_alone_does_not_yield_an_action_free_batch() -> Result<()> {
    use diff_dirs_tree_api::{
        CheckError, DirectoryAdmission, DirectoryRequest, Execution, InspectionEpoch, NoExecutionDemand, Policy, SemanticId, ShapeChoices, SourceSession,
        StatKey, TargetInspection, inspect_group,
    };

    struct ObserveShape(SemanticId);
    impl Policy for ObserveShape {
        type Context = ();
        fn identity(&self) -> &SemanticId {
            &self.0
        }
        fn initial_context(&self) {}
        fn shape(&self, _: &(), batch: &mut ShapeChoices<'_, ()>) -> std::result::Result<(), CheckError> {
            for mut entry in batch.entries_mut() {
                entry.omit_comparison();
            }
            Ok(())
        }
    }
    let fixture = Fixture::new(&scratch()?)?;
    let a = &fixture.targets[0];
    let outcomes = inspect_group(
        &SourceSession::new(&fixture.source),
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&fixture.source),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &[TargetInspection {
            target: 0,
            logical_root: a,
            physical_directory: Some(a),
            context: &(),
            policy: &ObserveShape(SemanticId::new("example.observe-shape", 1, Vec::new())),
            comparator: &StatKey,
        }],
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )?;
    let error = outcomes.into_iter().next().unwrap().outcome.unwrap_err();
    assert!(error.to_string().contains("no assessed baseline or explicit policy selection"), "{error}");
    Ok(())
}

#[test]
fn coordinated_groups_share_donor_work_without_idle_retention_and_keep_paired_membership() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let before = snapshot_all(&fixture)?;
    let joint = coordinated(&fixture.source, &fixture.targets)?;
    let a = coordinated(&fixture.source, &fixture.targets[..1])?;
    let b = coordinated(&fixture.source, &fixture.targets[1..])?;

    assert_eq!(joint.root_work.listings, 1);
    assert_eq!(a.root_work.listings + b.root_work.listings, 2);
    assert!(joint.root_work.metadata > 0);
    assert_eq!(joint.root_work.metadata, a.root_work.metadata);
    assert_eq!(joint.root_work.metadata, b.root_work.metadata);
    assert_eq!(joint.total_work.listings, 3);
    assert_eq!(a.total_work.listings + b.total_work.listings, 4);
    assert_eq!(joint.groups[0].1[0].unvisited_directory_edges, 2);
    assert_eq!(joint.groups[1].0, Path::new("new"));
    assert_eq!(joint.groups[1].1.len(), 1);
    assert_eq!(joint.groups[1].1[0].target.0, "1");
    assert_eq!(joint.groups[1].1[0].unvisited_directory_edges, 1);
    assert_eq!(joint.groups[2].0, Path::new("new/empty"));
    assert_eq!(joint.groups[2].1[0].counts, Counts::default());
    assert_eq!(joint.groups.len(), 3);

    let grouped = assess_grouped(&fixture.source, &fixture.targets, |_, _, _| true, |_| {})?;
    let grouped_a = assess_grouped(&fixture.source, &fixture.targets[..1], |_, _, _| true, |_| {})?;
    let grouped_b = assess_grouped(&fixture.source, &fixture.targets[1..], |_, _, _| true, |_| {})?;
    assert_eq!(grouped.listings, 3);
    assert_eq!(grouped_a.listings + grouped_b.listings, 6);
    assert_eq!(snapshot_all(&fixture)?, before);
    Ok(())
}

#[cfg(feature = "mirror")]
#[test]
fn optional_mirror_applies_from_live_preparations_and_converges() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    let donor = snapshot(&fixture.source)?;
    let equal_before: Vec<_> = fixture.targets.iter().map(|root| snapshot(&root.join("equal")).unwrap()).collect();
    let result = diff_dirs_examples_assessment_first::mirror::run(&fixture.source, &fixture.targets)?;
    assert_eq!(result.lanes.len(), 2);
    assert!(result.lanes.iter().all(|lane| lane.satisfied && lane.observed.has_differences()));
    assert_eq!(result.lanes[0].totals.completed.files_copied, 2);
    assert_eq!(result.lanes[1].totals.completed.files_copied, 2);
    assert_eq!(result.lanes[0].totals.completed.files_removed, 1);
    assert_eq!(result.lanes[0].totals.completed.directories_created, 2);
    assert_eq!(result.comparison_work.listings, 3);
    assert_eq!(result.opaque_listings, 2);
    for (target, equal) in fixture.targets.iter().zip(equal_before) {
        assert_eq!(fs::read(target.join("changed"))?, b"donor bytes");
        assert_eq!(fs::read(target.join("new/a"))?, b"child");
        assert_eq!(fs::read_dir(target.join("new/empty"))?.count(), 0);
        assert!(!target.join("retired").exists());
        assert_eq!(snapshot(&target.join("equal"))?, equal);
        // Independent post-run assertion, not a phase of the mirror.
        assert!(drift(&fixture.source, target, |diff| panic!("remaining drift: {diff:?}"))?.is_clean());
    }
    assert_eq!(snapshot(&fixture.source)?, donor);
    Ok(())
}
