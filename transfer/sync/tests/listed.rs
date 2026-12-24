use diff_dirs_transfer_sync::*;
use diff_dirs_tree_inspect::{CheckError, ObservationResources, SourceCacheLimits, SourceSession};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Fixture {
    _temp: tempfile::TempDir,
    source: PathBuf,
    targets: Vec<PathBuf>,
}
impl Fixture {
    fn new(count: usize) -> Self {
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/listed");
        fs::create_dir_all(&scratch).unwrap();
        let temp = tempfile::tempdir_in(fs::canonicalize(scratch).unwrap()).unwrap();
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        let targets: Vec<_> = (0..count)
            .map(|i| temp.path().join(format!("target-{i}")))
            .collect();
        for target in &targets {
            fs::create_dir(target).unwrap();
        }
        Self {
            _temp: temp,
            source,
            targets,
        }
    }
    fn bindings(&self, policy: CopyPolicy) -> Vec<EffectBinding> {
        self.targets
            .iter()
            .map(|t| EffectBinding::new(&self.source, t, policy).unwrap())
            .collect()
    }
}
fn file(path: impl AsRef<Path>, bytes: &[u8]) {
    fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}
fn run(
    f: &Fixture,
    desired: &PreparedLeafList,
    owned: &OwnedLeafSet,
    intent: ListedIntent,
) -> ListedOutcome {
    let bindings = f.bindings(CopyPolicy::Copy);
    let id = TargetId("target".into());
    reconcile_listed(
        &SourceSession::new(&f.source),
        desired,
        &[ListedTarget {
            id: &id,
            binding: &bindings[0],
            owned,
            intent,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        }],
    )
    .unwrap()
    .outcomes
    .remove(0)
}
fn clean(path: &Path) {
    assert!(fs::read_dir(path).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .as_encoded_bytes()
            .starts_with(b".diff-dirs-sync-")
    }));
}

#[cfg(unix)]
fn stamp(from: &Path, to: &Path) {
    fs::File::options()
        .write(true)
        .open(to)
        .unwrap()
        .set_modified(fs::metadata(from).unwrap().modified().unwrap())
        .unwrap();
}

#[cfg(unix)]
#[test]
fn retained_manifest_executable_is_opt_in_in_place_and_only_counts_actual_changes() {
    use diff_dirs_tree_inspect::StatChecks;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    for (source_mode, target_mode, final_mode, changes) in [
        (0o755, 0o2640, 0o2751, 1),
        (0o644, 0o2751, 0o2640, 1),
        (0o755, 0o2641, 0o2641, 0), // any execute bit suffices; do not rewrite it
        (0o644, 0o2640, 0o2640, 0),
    ] {
        let f = Fixture::new(1);
        file(f.source.join("file"), b"source");
        file(f.targets[0].join("file"), b"source");
        stamp(&f.source.join("file"), &f.targets[0].join("file"));
        fs::set_permissions(
            f.source.join("file"),
            fs::Permissions::from_mode(source_mode),
        )
        .unwrap();
        fs::set_permissions(
            f.targets[0].join("file"),
            fs::Permissions::from_mode(target_mode),
        )
        .unwrap();
        let before = fs::metadata(f.targets[0].join("file")).unwrap();
        let desired = PreparedLeafList::from_specs([DesiredLeaf {
            relative: "file".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(source_mode & 0o111 != 0),
            },
        }])
        .unwrap();
        let owned = OwnedLeafSet::new(["file"]).unwrap();
        let intent = ListedIntent::RefreshOwned(StatChecks::default());
        let unchanged = run(&f, &desired, &owned, intent);
        assert!(unchanged.coverage.complete);
        assert_eq!(unchanged.outcome.unwrap().completed, Progress::default());
        assert_eq!(
            fs::metadata(f.targets[0].join("file")).unwrap().mode() & 0o7777,
            target_mode
        );
        let bindings = f.bindings(CopyPolicy::Copy);
        let id = TargetId("target".into());
        for expected_changes in [changes, 0] {
            let result = reconcile_listed(
                &SourceSession::new(&f.source),
                &desired,
                &[ListedTarget {
                    id: &id,
                    binding: &bindings[0],
                    owned: &owned,
                    intent,
                    guard: &NoListedGuard,
                    retained_attributes: RetainedAttributes::ManifestExecutable,
                }],
            )
            .unwrap()
            .outcomes
            .remove(0);
            assert!(result.coverage.complete);
            assert_eq!(
                (result.coverage.installed, result.coverage.retained),
                (0, 1)
            );
            assert_eq!(result.retained_permissions_set, expected_changes);
            assert_eq!(result.outcome.unwrap().completed, Progress::default());
            let after = fs::metadata(f.targets[0].join("file")).unwrap();
            assert_eq!(after.ino(), before.ino());
            assert_eq!(after.modified().unwrap(), before.modified().unwrap());
            assert_eq!(after.mode() & 0o7777, final_mode);
        }
    }
}

#[cfg(unix)]
#[test]
fn retained_normalization_failure_keeps_successful_metadata_prefix_and_refuses_coverage() {
    use std::os::unix::fs::PermissionsExt;
    // Test-only destructive fault, like the cleanup fault below: after actual
    // prepared attributes, remove the second leaf before its effect is attempted.
    struct Disappear(PathBuf);
    impl ListedGuard for Disappear {
        fn check(&self, at: ListedCandidate<'_>, _: ListedFacts<'_>) -> Result<(), CheckError> {
            if let ListedObserved::Entry(e) = at.observed
                && e.relative() == Path::new("z/file")
            {
                fs::remove_file(self.0.join("z/file")).unwrap();
            }
            Ok(())
        }
    }
    let f = Fixture::new(1);
    for path in ["a", "z/file"] {
        file(f.source.join(path), b"same");
        file(f.targets[0].join(path), b"same");
        stamp(&f.source.join(path), &f.targets[0].join(path));
        fs::set_permissions(f.source.join(path), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(f.targets[0].join(path), fs::Permissions::from_mode(0o640)).unwrap();
    }
    let desired = PreparedLeafList::from_specs(["a", "z/file"].map(|path| DesiredLeaf {
        relative: path.into(),
        expected: LeafExpectation::Exact {
            kind: LeafKind::RegularFile,
            executable: Some(true),
        },
    }))
    .unwrap();
    let owned = OwnedLeafSet::new(["a", "z/file"]).unwrap();
    let bindings = f.bindings(CopyPolicy::Copy);
    let guard = Disappear(f.targets[0].clone());
    let id = TargetId("failure".into());
    let lane = reconcile_listed(
        &SourceSession::new(&f.source),
        &desired,
        &[ListedTarget {
            id: &id,
            binding: &bindings[0],
            owned: &owned,
            intent: ListedIntent::RefreshOwned(Default::default()),
            guard: &guard,
            retained_attributes: RetainedAttributes::ManifestExecutable,
        }],
    )
    .unwrap()
    .outcomes
    .remove(0);
    assert!(!lane.coverage.complete);
    assert_eq!((lane.coverage.installed, lane.coverage.retained), (0, 1));
    assert_eq!(lane.retained_permissions_set, 1);
    let failure = lane.outcome.unwrap_err();
    assert_eq!(failure.primary.operation, "conform retained executable");
    assert_eq!(failure.completed.files_copied, 0);
    assert!(!failure.policy.satisfied);
}

#[cfg(unix)]
#[test]
fn retained_manifest_executable_refuses_aliased_inodes_before_chmod_and_keeps_controls() {
    use diff_dirs_tree_inspect::{Error as InspectError, StatChecks};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let mode_of = |p: &Path| fs::symlink_metadata(p).unwrap().mode() & 0o7777;

    // 1. Witness: only `tool` is desired & owned; donor `tool` is 0o755; receiver's
    //    stat-equal `tool` (0o644) is hardlinked to an unselected donor name (`unselected`).
    //    Also cover linked target sibling (`sibling`), linked outside name (`outside`),
    //    and clearing executable bit (`0o755` -> `0o644`) on a linked file.
    for (case, donor_mode, target_mode, alias_kind) in [
        ("linked-unselected-donor", 0o755, 0o644, "unselected-donor"),
        ("linked-target-sibling", 0o755, 0o644, "target-sibling"),
        ("linked-outside-name", 0o755, 0o644, "outside"),
        ("linked-clear-exec", 0o644, 0o755, "outside"),
    ] {
        let f = Fixture::new(1);
        file(f.source.join("tool"), b"same-len");
        fs::set_permissions(
            f.source.join("tool"),
            fs::Permissions::from_mode(donor_mode),
        )
        .unwrap();

        let alias_path = match alias_kind {
            "unselected-donor" => f.source.join("unselected"),
            "target-sibling" => f.targets[0].join("sibling"),
            "outside" => f._temp.path().join("outside-alias"),
            _ => unreachable!(),
        };
        file(&alias_path, b"same-len");
        stamp(&f.source.join("tool"), &alias_path);
        fs::set_permissions(&alias_path, fs::Permissions::from_mode(target_mode)).unwrap();
        fs::hard_link(&alias_path, f.targets[0].join("tool")).unwrap();

        let desired = PreparedLeafList::from_specs([DesiredLeaf {
            relative: "tool".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(donor_mode & 0o111 != 0),
            },
        }])
        .unwrap();
        let owned = OwnedLeafSet::new(["tool"]).unwrap();
        let intent = ListedIntent::RefreshOwned(StatChecks::default());

        // Control: original retention semantics (`RetainedAttributes::Preserve`) leaves
        // every mode untouched and succeeds cleanly without mutating the shared inode.
        let preserved = run(&f, &desired, &owned, intent);
        assert!(
            preserved.coverage.complete,
            "{case}: Preserve control must complete"
        );
        assert_eq!(
            (preserved.coverage.installed, preserved.coverage.retained),
            (0, 1),
            "{case}"
        );
        assert_eq!(preserved.retained_permissions_set, 0, "{case}");
        assert_eq!(
            preserved.outcome.unwrap().completed,
            Progress::default(),
            "{case}"
        );
        assert_eq!(mode_of(&f.source.join("tool")), donor_mode, "{case}");
        assert_eq!(mode_of(&f.targets[0].join("tool")), target_mode, "{case}");
        assert_eq!(mode_of(&alias_path), target_mode, "{case}");

        // Regression: `RetainedAttributes::ManifestExecutable` MUST refuse BEFORE `chmod`,
        // leaving EVERY name untouched and reporting incomplete coverage.
        let bindings = f.bindings(CopyPolicy::Copy);
        let id = TargetId(case.into());
        let lane = reconcile_listed(
            &SourceSession::new(&f.source),
            &desired,
            &[ListedTarget {
                id: &id,
                binding: &bindings[0],
                owned: &owned,
                intent,
                guard: &NoListedGuard,
                retained_attributes: RetainedAttributes::ManifestExecutable,
            }],
        )
        .unwrap()
        .outcomes
        .remove(0);

        assert!(
            !lane.coverage.complete,
            "{case}: refused correction must not complete coverage"
        );
        assert_eq!(
            (lane.coverage.installed, lane.coverage.retained),
            (0, 0),
            "{case}"
        );
        assert_eq!(lane.retained_permissions_set, 0, "{case}");
        let failure = lane
            .outcome
            .expect_err("aliased retained chmod must be refused");
        assert_eq!(
            failure.primary.operation, "conform retained executable",
            "{case}"
        );
        assert!(
            matches!(
                failure.primary.cause.downcast_ref::<InspectError>(),
                Some(InspectError::Refused { .. })
            ),
            "{case}: expected InspectError::Refused, got {:?}",
            failure.primary
        );
        assert!(!failure.policy.satisfied, "{case}");
        assert_eq!(failure.completed, Progress::default(), "{case}");
        assert_eq!(
            mode_of(&f.source.join("tool")),
            donor_mode,
            "{case}: donor mode must not change"
        );
        assert_eq!(
            mode_of(&f.targets[0].join("tool")),
            target_mode,
            "{case}: target mode must not change"
        );
        assert_eq!(
            mode_of(&alias_path),
            target_mode,
            "{case}: alias mode must not change"
        );
    }

    // 2. Prefix credit: earlier independent file (`a`, 0o2640 -> 0o2751) succeeds and stays
    //    credited when a later hardlinked file (`z/tool`, linked to unselected donor) is refused.
    {
        let f = Fixture::new(1);
        for rel in ["a", "z/tool"] {
            file(f.source.join(rel), b"payload");
            fs::set_permissions(f.source.join(rel), fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Independent `a` at 0o2640.
        file(f.targets[0].join("a"), b"payload");
        stamp(&f.source.join("a"), &f.targets[0].join("a"));
        fs::set_permissions(f.targets[0].join("a"), fs::Permissions::from_mode(0o2640)).unwrap();
        let a_before = fs::symlink_metadata(f.targets[0].join("a")).unwrap();

        // Linked `z/tool` -> unselected donor name at 0o644.
        let unselected = f.source.join("unselected");
        file(&unselected, b"payload");
        stamp(&f.source.join("z/tool"), &unselected);
        fs::set_permissions(&unselected, fs::Permissions::from_mode(0o644)).unwrap();
        fs::create_dir_all(f.targets[0].join("z")).unwrap();
        fs::hard_link(&unselected, f.targets[0].join("z/tool")).unwrap();

        let desired = PreparedLeafList::from_specs(["a", "z/tool"].map(|rel| DesiredLeaf {
            relative: rel.into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(true),
            },
        }))
        .unwrap();
        let owned = OwnedLeafSet::new(["a", "z/tool"]).unwrap();
        let bindings = f.bindings(CopyPolicy::Copy);
        let id = TargetId("prefix-credit".into());
        let lane = reconcile_listed(
            &SourceSession::new(&f.source),
            &desired,
            &[ListedTarget {
                id: &id,
                binding: &bindings[0],
                owned: &owned,
                intent: ListedIntent::RefreshOwned(StatChecks::default()),
                guard: &NoListedGuard,
                retained_attributes: RetainedAttributes::ManifestExecutable,
            }],
        )
        .unwrap()
        .outcomes
        .remove(0);

        assert!(!lane.coverage.complete);
        assert_eq!(lane.coverage.desired, 2);
        assert_eq!((lane.coverage.installed, lane.coverage.retained), (0, 1));
        assert_eq!(
            lane.retained_permissions_set, 1,
            "earlier successful chmod must stay credited"
        );
        let failure = lane.outcome.unwrap_err();
        assert_eq!(failure.primary.operation, "conform retained executable");
        assert!(!failure.policy.satisfied);
        assert_eq!(failure.completed, Progress::default());

        let a_after = fs::symlink_metadata(f.targets[0].join("a")).unwrap();
        assert_eq!(a_after.ino(), a_before.ino());
        assert_eq!(a_after.modified().unwrap(), a_before.modified().unwrap());
        assert_eq!(
            a_after.mode() & 0o7777,
            0o2751,
            "independent file changes only 0o111 bits"
        );
        assert_eq!(mode_of(&f.targets[0].join("z/tool")), 0o644);
        assert_eq!(mode_of(&unselected), 0o644);
        assert_eq!(mode_of(&f.source.join("z/tool")), 0o755);
    }

    // 3. Positive control: independent mismatched `tool` (0o2640) next to unselected donor (0o644)
    //    updates only `0o111` once and leaves unselected donor untouched.
    {
        let f = Fixture::new(1);
        file(f.source.join("tool"), b"same-len");
        fs::set_permissions(f.source.join("tool"), fs::Permissions::from_mode(0o755)).unwrap();
        let unselected = f.source.join("unselected");
        file(&unselected, b"same-len");
        fs::set_permissions(&unselected, fs::Permissions::from_mode(0o644)).unwrap();

        file(f.targets[0].join("tool"), b"same-len");
        stamp(&f.source.join("tool"), &f.targets[0].join("tool"));
        fs::set_permissions(
            f.targets[0].join("tool"),
            fs::Permissions::from_mode(0o2640),
        )
        .unwrap();
        let before = fs::symlink_metadata(f.targets[0].join("tool")).unwrap();

        let desired = PreparedLeafList::from_specs([DesiredLeaf {
            relative: "tool".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(true),
            },
        }])
        .unwrap();
        let owned = OwnedLeafSet::new(["tool"]).unwrap();
        let bindings = f.bindings(CopyPolicy::Copy);
        let id = TargetId("independent-control".into());
        for expected_changes in [1, 0] {
            let lane = reconcile_listed(
                &SourceSession::new(&f.source),
                &desired,
                &[ListedTarget {
                    id: &id,
                    binding: &bindings[0],
                    owned: &owned,
                    intent: ListedIntent::RefreshOwned(StatChecks::default()),
                    guard: &NoListedGuard,
                    retained_attributes: RetainedAttributes::ManifestExecutable,
                }],
            )
            .unwrap()
            .outcomes
            .remove(0);
            assert!(lane.coverage.complete);
            assert_eq!((lane.coverage.installed, lane.coverage.retained), (0, 1));
            assert_eq!(lane.retained_permissions_set, expected_changes);
            assert_eq!(lane.outcome.unwrap().completed, Progress::default());
        }
        let after = fs::symlink_metadata(f.targets[0].join("tool")).unwrap();
        assert_eq!(after.ino(), before.ino());
        assert_eq!(after.modified().unwrap(), before.modified().unwrap());
        assert_eq!(after.mode() & 0o7777, 0o2751);
        assert_eq!(mode_of(&unselected), 0o644);
    }
}

#[cfg(unix)]
#[test]
fn retained_manifest_executable_no_op_hardlinks_succeed_without_writes_or_extra_stats() {
    use diff_dirs_tree_inspect::StatChecks;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let mode_of = |p: &Path| fs::symlink_metadata(p).unwrap().mode() & 0o7777;
    let f = Fixture::new(1);

    // 1. Linked directly to donor's same name (0o755, executable: true).
    file(f.source.join("same_donor"), b"exec-same");
    fs::set_permissions(
        f.source.join("same_donor"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    fs::hard_link(f.source.join("same_donor"), f.targets[0].join("same_donor")).unwrap();

    // 2. Linked to unselected donor name with partial execute bit (0o641, executable: true -> no-op!).
    file(f.source.join("other_donor"), b"exec-part");
    fs::set_permissions(
        f.source.join("other_donor"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let unselected = f.source.join("unselected_exec");
    file(&unselected, b"exec-part");
    stamp(&f.source.join("other_donor"), &unselected);
    fs::set_permissions(&unselected, fs::Permissions::from_mode(0o641)).unwrap();
    fs::hard_link(&unselected, f.targets[0].join("other_donor")).unwrap();

    // 3. Linked to target sibling (0o644, executable: false).
    file(f.source.join("sibling_plain"), b"plain-sib");
    fs::set_permissions(
        f.source.join("sibling_plain"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let sibling = f.targets[0].join("unowned_sibling");
    file(&sibling, b"plain-sib");
    stamp(&f.source.join("sibling_plain"), &sibling);
    fs::set_permissions(&sibling, fs::Permissions::from_mode(0o644)).unwrap();
    fs::hard_link(&sibling, f.targets[0].join("sibling_plain")).unwrap();

    // 4. Linked to outside file (0o640, executable: false).
    file(f.source.join("outside_plain"), b"plain-out");
    fs::set_permissions(
        f.source.join("outside_plain"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let outside = f._temp.path().join("outside_plain_alias");
    file(&outside, b"plain-out");
    stamp(&f.source.join("outside_plain"), &outside);
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o640)).unwrap();
    fs::hard_link(&outside, f.targets[0].join("outside_plain")).unwrap();

    let desired = PreparedLeafList::from_specs([
        DesiredLeaf {
            relative: "same_donor".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(true),
            },
        },
        DesiredLeaf {
            relative: "other_donor".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(true),
            },
        },
        DesiredLeaf {
            relative: "sibling_plain".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(false),
            },
        },
        DesiredLeaf {
            relative: "outside_plain".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::RegularFile,
                executable: Some(false),
            },
        },
    ])
    .unwrap();
    let owned = OwnedLeafSet::new([
        "same_donor",
        "other_donor",
        "sibling_plain",
        "outside_plain",
    ])
    .unwrap();
    let bindings = f.bindings(CopyPolicy::Copy);
    let id = TargetId("noop-hardlinks".into());
    let source = SourceSession::new(&f.source);

    let lane = reconcile_listed(
        &source,
        &desired,
        &[ListedTarget {
            id: &id,
            binding: &bindings[0],
            owned: &owned,
            intent: ListedIntent::RefreshOwned(StatChecks::default()),
            guard: &NoListedGuard,
            retained_attributes: RetainedAttributes::ManifestExecutable,
        }],
    )
    .unwrap()
    .outcomes
    .remove(0);

    assert!(lane.coverage.complete);
    assert_eq!((lane.coverage.installed, lane.coverage.retained), (0, 4));
    assert_eq!(lane.retained_permissions_set, 0);
    assert_eq!(lane.outcome.unwrap().completed, Progress::default());
    // Exactly one donor metadata acquisition per desired leaf — zero extra stats.
    assert_eq!(source.diagnostics().declared.metadata_acquisitions, 4);

    assert_eq!(mode_of(&f.targets[0].join("same_donor")), 0o755);
    assert_eq!(mode_of(&f.targets[0].join("other_donor")), 0o641);
    assert_eq!(mode_of(&unselected), 0o641);
    assert_eq!(mode_of(&f.targets[0].join("sibling_plain")), 0o644);
    assert_eq!(mode_of(&sibling), 0o644);
    assert_eq!(mode_of(&f.targets[0].join("outside_plain")), 0o640);
    assert_eq!(mode_of(&outside), 0o640);
}

#[cfg(unix)]
#[test]
fn refresh_is_an_owned_metadata_heuristic_not_a_private_inode_or_content_proof() {
    use diff_dirs_tree_inspect::{Comparator, StatChecks, StatComparator};
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new(1);
    file(f.source.join("same"), b"source");
    file(f.targets[0].join("same"), b"target"); // deliberately different, same size
    stamp(&f.source.join("same"), &f.targets[0].join("same"));
    fs::hard_link(f.targets[0].join("same"), f.targets[0].join("alias")).unwrap();
    let before = fs::metadata(f.targets[0].join("same")).unwrap().ino();
    let desired = PreparedLeafList::new(["same"]).unwrap();
    let intent = ListedIntent::RefreshOwned(StatChecks::default());
    let unowned = run(
        &f,
        &desired,
        &OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
        intent,
    );
    assert!(unowned.outcome.is_err());
    let owned = OwnedLeafSet::new(["same"]).unwrap();
    let done = run(&f, &desired, &owned, intent);
    assert_eq!((done.coverage.installed, done.coverage.retained), (0, 1));
    assert!(done.coverage.complete);
    assert_eq!(done.outcome.unwrap().completed, Progress::default());
    assert_eq!(
        fs::metadata(f.targets[0].join("same")).unwrap().ino(),
        before
    );
    assert_eq!(fs::read(f.targets[0].join("same")).unwrap(), b"target");
    assert_ne!(
        StatComparator::default().identity(),
        StatComparator::new(StatChecks::MODE).identity()
    );
    assert_eq!(
        StatComparator::new("size,mtime".parse().unwrap()).identity(),
        StatComparator::default().identity()
    );
    for malformed in [
        "",
        "mtime,",
        ",size",
        "size,size",
        "mtime,unknown",
        " size",
        "none",
    ] {
        assert!(malformed.parse::<StatChecks>().is_err(), "{malformed:?}");
    }
    assert_eq!(
        "mode,size,mtime".parse::<StatChecks>().unwrap().to_string(),
        "mtime,size,mode"
    );
}

#[cfg(unix)]
#[test]
fn refresh_selected_checks_replace_instead_of_extending_the_default() {
    use diff_dirs_tree_inspect::StatChecks;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    for (change, checks, installed) in [
        ("size", "mtime", false),
        ("size", "size", true),
        ("mtime", "size", false),
        ("mtime", "mtime", true),
        ("mode", "mtime,size", false),
        ("mode", "mtime,size,mode", true),
        ("special-mode", "mode", true),
    ] {
        let f = Fixture::new(1);
        file(f.source.join("file"), b"source");
        file(
            f.targets[0].join("file"),
            if change == "size" {
                b"longer target"
            } else {
                b"source"
            },
        );
        stamp(&f.source.join("file"), &f.targets[0].join("file"));
        fs::set_permissions(f.source.join("file"), fs::Permissions::from_mode(0o640)).unwrap();
        fs::set_permissions(
            f.targets[0].join("file"),
            fs::Permissions::from_mode(match change {
                "mode" => 0o740,
                "special-mode" => 0o1640,
                _ => 0o640,
            }),
        )
        .unwrap();
        if change == "mtime" {
            fs::File::options()
                .write(true)
                .open(f.targets[0].join("file"))
                .unwrap()
                .set_modified(std::time::SystemTime::UNIX_EPOCH)
                .unwrap();
        }
        let before = fs::metadata(f.targets[0].join("file")).unwrap().ino();
        let done = run(
            &f,
            &PreparedLeafList::new(["file"]).unwrap(),
            &OwnedLeafSet::new(["file"]).unwrap(),
            ListedIntent::RefreshOwned(checks.parse::<StatChecks>().unwrap()),
        );
        assert!(
            done.coverage.complete,
            "{change} {checks}: {:?}",
            done.outcome
        );
        assert_eq!(
            done.coverage.installed,
            u64::from(installed),
            "{change} {checks}"
        );
        assert_eq!(done.coverage.retained, u64::from(!installed));
        assert_eq!(
            fs::metadata(f.targets[0].join("file")).unwrap().ino() != before,
            installed
        );
        assert_eq!(
            done.outcome.unwrap().completed.files_copied,
            u64::from(installed)
        );
    }
}

#[cfg(unix)]
#[test]
fn refresh_covers_literal_links_transitions_obsolete_leaves_and_preserved_directories() {
    use diff_dirs_tree_inspect::StatChecks;
    use std::os::unix::fs::{MetadataExt, symlink};
    let f = Fixture::new(1);
    for (name, s, t) in [
        ("equal-link", "../literal", "../literal"),
        ("changed-link", "../source", "../target"),
    ] {
        symlink(s, f.source.join(name)).unwrap();
        symlink(t, f.targets[0].join(name)).unwrap();
    }
    file(f.source.join("collapse"), b"new leaf");
    file(f.targets[0].join("collapse/old"), b"owned");
    file(f.source.join("expand/new"), b"new child");
    symlink("old", f.targets[0].join("expand")).unwrap();
    file(f.source.join("kept/new"), b"new");
    file(f.targets[0].join("kept/obsolete"), b"old");
    file(f.source.join("kind"), b"file");
    symlink("file", f.targets[0].join("kind")).unwrap();
    let directory = fs::metadata(f.targets[0].join("kept")).unwrap().ino();
    let link = fs::symlink_metadata(f.targets[0].join("equal-link"))
        .unwrap()
        .ino();
    let done = run(
        &f,
        &PreparedLeafList::new([
            "equal-link",
            "changed-link",
            "collapse",
            "expand/new",
            "kept/new",
            "kind",
        ])
        .unwrap(),
        &OwnedLeafSet::new([
            "equal-link",
            "changed-link",
            "collapse/old",
            "expand",
            "kept/obsolete",
            "kind",
        ])
        .unwrap(),
        ListedIntent::RefreshOwned(StatChecks::default()),
    );
    assert!(done.coverage.complete, "{:?}", done.outcome);
    assert_eq!(
        (
            done.coverage.installed,
            done.coverage.retained,
            done.coverage.owned_retired
        ),
        (5, 1, 3)
    );
    assert_eq!(
        fs::symlink_metadata(f.targets[0].join("equal-link"))
            .unwrap()
            .ino(),
        link
    );
    assert_eq!(
        fs::read_link(f.targets[0].join("changed-link")).unwrap(),
        Path::new("../source")
    );
    assert_eq!(
        fs::metadata(f.targets[0].join("kept")).unwrap().ino(),
        directory
    );
    assert!(!f.targets[0].join("kept/obsolete").exists());
    clean(&f.targets[0]);
}

#[cfg(unix)]
#[test]
fn refresh_retained_prefix_does_not_cover_a_later_unowned_collapse() {
    use diff_dirs_tree_inspect::StatChecks;
    let f = Fixture::new(1);
    file(f.source.join("a"), b"retain");
    file(f.targets[0].join("a"), b"retain");
    stamp(&f.source.join("a"), &f.targets[0].join("a"));
    file(f.source.join("z"), b"collapse");
    file(f.targets[0].join("z/owned"), b"owned");
    file(f.targets[0].join("z/local"), b"unowned");
    let done = run(
        &f,
        &PreparedLeafList::new(["a", "z"]).unwrap(),
        &OwnedLeafSet::new(["a", "z/owned"]).unwrap(),
        ListedIntent::RefreshOwned(StatChecks::default()),
    );
    assert!(done.outcome.is_err());
    assert!(!done.coverage.complete);
    assert_eq!(
        (
            done.coverage.installed,
            done.coverage.retained,
            done.coverage.owned_retired
        ),
        (0, 1, 0)
    );
    assert_eq!(fs::read(f.targets[0].join("z/owned")).unwrap(), b"owned");
    assert_eq!(fs::read(f.targets[0].join("z/local")).unwrap(), b"unowned");
    clean(&f.targets[0]);
}

#[cfg(target_os = "linux")]
fn postcheck_installer_probe(postcheck: Postcheck) {
    let f = Fixture::new(2);
    file(f.source.join("payload"), b"tiny installer payload");
    fs::File::options()
        .write(true)
        .open(f.source.join("payload"))
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::new(12345, 6789))
        .unwrap();
    for (index, policy) in [CopyPolicy::Copy, CopyPolicy::ReflinkRequired]
        .into_iter()
        .enumerate()
    {
        let binding = EffectBinding::new(&f.source, &f.targets[index], policy)
            .unwrap()
            .with_postcheck(postcheck);
        let id = TargetId("probe".into());
        let result = reconcile_listed(
            &SourceSession::new(&f.source),
            &PreparedLeafList::new(["payload"]).unwrap(),
            &[ListedTarget {
                id: &id,
                binding: &binding,
                owned: &OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
                intent: ListedIntent::CreateAbsent,
                guard: &NoListedGuard,
                retained_attributes: Default::default(),
            }],
        )
        .unwrap()
        .outcomes
        .remove(0);
        assert!(result.coverage.complete, "{:?}", result.outcome);
        let progress = result.outcome.unwrap().completed;
        assert_eq!(
            progress.files_reflinked,
            u64::from(policy == CopyPolicy::ReflinkRequired)
        );
        assert_eq!(progress.files_copied, u64::from(policy == CopyPolicy::Copy));
        assert_eq!(
            fs::metadata(f.targets[index].join("payload"))
                .unwrap()
                .modified()
                .unwrap(),
            fs::metadata(f.source.join("payload"))
                .unwrap()
                .modified()
                .unwrap()
        );
    }
}
#[cfg(target_os = "linux")]
#[test]
fn install_postcheck_none_probe() {
    postcheck_installer_probe(Postcheck::None);
}
#[cfg(target_os = "linux")]
#[test]
fn install_postcheck_mtime_probe() {
    postcheck_installer_probe(Postcheck::Mtime);
}

#[cfg(unix)]
#[test]
fn ordinary_refresh_uses_the_same_mask_and_postcheck_is_a_saved_binding() {
    use diff_dirs_tree_inspect::{ComparisonRecipe, ObserveAll, StatChecks};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let f = Fixture::new(1);
    file(f.source.join("cache/deep/file"), b"source");
    file(f.targets[0].join("cache/deep/file"), b"source");
    stamp(
        &f.source.join("cache/deep/file"),
        &f.targets[0].join("cache/deep/file"),
    );
    fs::set_permissions(
        f.source.join("cache/deep/file"),
        fs::Permissions::from_mode(0o640),
    )
    .unwrap();
    fs::set_permissions(
        f.targets[0].join("cache/deep/file"),
        fs::Permissions::from_mode(0o740),
    )
    .unwrap();
    let before = fs::metadata(f.targets[0].join("cache/deep/file"))
        .unwrap()
        .ino();
    let run_stream = |checks: StatChecks, postcheck: Postcheck| {
        let obs = ObserveAll::paired_only().with_recipe(ComparisonRecipe::stat(checks));
        let spec = StreamLaneSpec::writer(
            &f.targets[0],
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkRequired,
                postcheck,
                ..ScopeOptions::default()
            },
        );
        let stream = SyncStream::bind(
            obs,
            MirrorEffectPolicy::default(),
            &f.source,
            vec![spec],
            SyncStreamConfig::default(),
        )
        .unwrap();
        stream.run_to_completion().unwrap()
    };
    let retained = run_stream(StatChecks::default(), Postcheck::Mtime);
    assert_eq!(retained.lanes[0].accounting.progress, Progress::default());
    assert_eq!(
        fs::metadata(f.targets[0].join("cache/deep/file"))
            .unwrap()
            .ino(),
        before
    );
    let renewed = run_stream(StatChecks::MODE, Postcheck::Mtime);
    assert_eq!(renewed.lanes[0].accounting.progress.files_reflinked, 1);
    assert_eq!(
        fs::metadata(f.targets[0].join("cache/deep/file"))
            .unwrap()
            .mode()
            & 0o7777,
        0o640
    );

    // Verify `Postcheck::Mtime` is saved inside forward-only `PartsV7` checkpoints.
    #[cfg(feature = "experimental-continuation")]
    {
        let spec = StreamLaneSpec::writer(
            &f.targets[0],
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkRequired,
                postcheck: Postcheck::Mtime,
                ..ScopeOptions::default()
            },
        );
        let mut sync = QuiescentSync::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            &f.source,
            vec![spec],
            SyncStreamConfig::default(),
        )
        .unwrap();
        let parts = sync.drain_and_pause().unwrap();
        assert_eq!(parts.version, PARTS_V7_VERSION);
        assert_eq!(
            parts.lanes[0].postcheck,
            diff_dirs_transfer_sync::stream::checkpoint::SavedPostcheck::Mtime
        );
        let resumed = QuiescentSync::resume(
            parts,
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            Default::default(),
        )
        .unwrap();
        assert!(resumed.is_finished() || !resumed.is_pinned());
    }
}

#[test]
fn preparation_is_canonical_filesystem_free_and_rejects_conflicting_obligations() {
    let a = PreparedLeafList::new(["z/a", "p/b"]).unwrap();
    let b = PreparedLeafList::new(["p//b", "z/./a"]).unwrap();
    assert_eq!(a.id(), b.id());
    assert_ne!(a.id(), OwnedLeafSet::new(["p/b", "z/a"]).unwrap().id());
    assert!(PreparedLeafList::new(["a", "a/b"]).is_err());
    assert!(PreparedLeafList::new(["a/b", "a/./b"]).is_err());
    for bad in ["", "/a", "a/../b", "a\0b"] {
        assert!(OwnedLeafSet::new([bad]).is_err());
    }
    assert!(
        PreparedLeafList::from_specs([DesiredLeaf {
            relative: "link".into(),
            expected: LeafExpectation::Exact {
                kind: LeafKind::Symlink,
                executable: Some(true)
            }
        }])
        .is_err()
    );
}

#[test]
fn actual_missing_wrong_kind_and_mode_fail_whole_immediate_obligation_batch() {
    for variant in 0..3 {
        let f = Fixture::new(1);
        file(f.source.join("a"), b"must not install before later failure");
        let expected = match variant {
            0 => LeafExpectation::SupportedLeaf,
            1 => {
                fs::create_dir(f.source.join("z")).unwrap();
                LeafExpectation::Exact {
                    kind: LeafKind::RegularFile,
                    executable: None,
                }
            }
            _ => {
                file(f.source.join("z"), b"non executable");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(f.source.join("z"), fs::Permissions::from_mode(0o644))
                        .unwrap();
                }
                LeafExpectation::Exact {
                    kind: LeafKind::RegularFile,
                    executable: Some(true),
                }
            }
        };
        let desired = PreparedLeafList::from_specs([
            DesiredLeaf {
                relative: "a".into(),
                expected: LeafExpectation::SupportedLeaf,
            },
            DesiredLeaf {
                relative: "z".into(),
                expected,
            },
        ]);
        #[cfg(not(unix))]
        if variant == 2 {
            assert!(desired.is_err());
            continue;
        }
        let outcome = run(
            &f,
            &desired.unwrap(),
            &OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
            ListedIntent::CreateAbsent,
        );
        assert!(outcome.outcome.is_err());
        assert!(!outcome.coverage.complete);
        assert_eq!(outcome.coverage.installed, 0);
        assert!(!f.targets[0].join("a").exists());
        clean(&f.targets[0]);
    }
}

#[cfg(unix)]
#[test]
fn strict_equal_occupancy_refuses_but_exact_owned_equal_renewal_uses_private_inode() {
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new(1);
    file(f.source.join("same"), b"equal payload");
    file(f.targets[0].join("same"), b"equal payload");
    fs::hard_link(f.targets[0].join("same"), f.targets[0].join("old-alias")).unwrap();
    let old = fs::metadata(f.targets[0].join("same")).unwrap().ino();
    let desired = PreparedLeafList::new(["same"]).unwrap();
    let owned = OwnedLeafSet::new(["same"]).unwrap();
    let strict = run(&f, &desired, &owned, ListedIntent::CreateAbsent);
    assert!(strict.outcome.is_err());
    assert_eq!(strict.coverage.owned_obsolete, 0);
    assert_eq!(fs::metadata(f.targets[0].join("same")).unwrap().ino(), old);
    let renewed = run(&f, &desired, &owned, ListedIntent::RenewOwned);
    assert!(renewed.outcome.is_ok());
    assert!(renewed.coverage.complete);
    assert_eq!(renewed.coverage.installed, 1);
    assert_eq!(renewed.coverage.owned_obsolete, 0);
    assert_ne!(fs::metadata(f.targets[0].join("same")).unwrap().ino(), old);
    assert_eq!(
        fs::metadata(f.targets[0].join("old-alias")).unwrap().ino(),
        old
    );
    assert_ne!(
        fs::metadata(f.source.join("same")).unwrap().ino(),
        fs::metadata(f.targets[0].join("same")).unwrap().ino()
    );
    clean(&f.targets[0]);
}

#[test]
fn obsolete_only_never_touches_the_source_and_retains_empty_structural_directories() {
    let f = Fixture::new(1);
    file(f.targets[0].join("keep/old"), b"old");
    let bindings = f.bindings(CopyPolicy::Copy);
    let source = SourceSession::new(&f.source);
    fs::rename(&f.source, f.source.with_file_name("source-not-admitted")).unwrap();
    let desired = PreparedLeafList::new(Vec::<PathBuf>::new()).unwrap();
    let owned = OwnedLeafSet::new(["keep/old", "missing/a", "missing/b", "absent-leaf"]).unwrap();
    let id = TargetId("only-old".into());
    let outcome = reconcile_listed(
        &source,
        &desired,
        &[ListedTarget {
            id: &id,
            binding: &bindings[0],
            owned: &owned,
            intent: ListedIntent::RenewOwned,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        }],
    )
    .unwrap()
    .outcomes
    .remove(0);
    assert!(outcome.coverage.complete);
    assert_eq!(outcome.coverage.owned_retired, 4);
    assert_eq!(outcome.outcome.unwrap().completed.files_removed, 1);
    assert!(f.targets[0].join("keep").is_dir());
    assert_eq!(fs::read_dir(f.targets[0].join("keep")).unwrap().count(), 0);
    assert_eq!(source.diagnostics().declared.metadata_acquisitions, 0);
    assert_eq!(source.diagnostics().declared.listings, 0);
}

#[test]
fn missing_owned_prefix_is_settled_once_before_new_desired_materialization() {
    let f = Fixture::new(1);
    file(f.source.join("p/new"), b"new");
    let outcome = run(
        &f,
        &PreparedLeafList::new(["p/new"]).unwrap(),
        &OwnedLeafSet::new(["p/old/a", "p/old/b"]).unwrap(),
        ListedIntent::RenewOwned,
    );
    assert!(outcome.coverage.complete);
    assert_eq!(outcome.coverage.installed, 1);
    assert_eq!(outcome.coverage.owned_retired, 2);
    let report = outcome.outcome.unwrap();
    assert_eq!(report.completed.files_removed, 0);
    assert_eq!(report.completed.directories_created, 1);
    assert!(!f.targets[0].join("p/old").exists());
}

#[cfg(unix)]
#[test]
fn collapse_unknown_file_or_empty_directory_vetoes_before_staging_chmod_or_owned_deletion() {
    use std::os::unix::fs::PermissionsExt;
    for empty_directory in [false, true] {
        let f = Fixture::new(1);
        file(f.source.join("q"), b"replacement");
        file(f.targets[0].join("q/a"), b"owned-a");
        file(f.targets[0].join("q/deep/b"), b"owned-b");
        if empty_directory {
            fs::create_dir(f.targets[0].join("q/deep/local")).unwrap();
        } else {
            file(f.targets[0].join("q/deep/local"), b"unowned");
        }
        fs::set_permissions(f.targets[0].join("q"), fs::Permissions::from_mode(0o555)).unwrap();
        let outcome = run(
            &f,
            &PreparedLeafList::new(["q"]).unwrap(),
            &OwnedLeafSet::new(["q/a", "q/deep/b"]).unwrap(),
            ListedIntent::RenewOwned,
        );
        assert!(!outcome.coverage.complete);
        assert_eq!(outcome.coverage.owned_retired, 0);
        let failure = outcome.outcome.unwrap_err();
        assert_eq!(failure.completed, Progress::default());
        assert!(
            matches!(
                failure
                    .primary
                    .cause
                    .downcast_ref::<diff_dirs_tree_inspect::Error>(),
                Some(diff_dirs_tree_inspect::Error::Refused { .. })
            ),
            "collapse preflight veto must preserve Error::Refused, got {:?}",
            failure.primary.cause
        );
        assert_eq!(fs::read(f.targets[0].join("q/a")).unwrap(), b"owned-a");
        assert_eq!(fs::read(f.targets[0].join("q/deep/b")).unwrap(), b"owned-b");
        assert!(fs::symlink_metadata(f.targets[0].join("q/deep/local")).is_ok());
        assert_eq!(
            fs::metadata(f.targets[0].join("q"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o555
        );
        clean(&f.targets[0]);
        clean(&f.targets[0].join("q"));
    }
}

#[test]
fn expansion_is_manifest_only_and_failed_private_preparation_keeps_old_leaf() {
    for missing in [false, true] {
        let f = Fixture::new(1);
        file(f.targets[0].join("p"), b"old-leaf");
        file(f.source.join("p/a"), b"a");
        file(f.source.join("p/unlisted"), b"must never enter output");
        if !missing {
            file(f.source.join("p/b"), b"b");
        }
        let outcome = run(
            &f,
            &PreparedLeafList::new(["p/a", "p/b"]).unwrap(),
            &OwnedLeafSet::new(["p"]).unwrap(),
            ListedIntent::RenewOwned,
        );
        if missing {
            assert!(outcome.outcome.is_err());
            assert_eq!(outcome.coverage.installed, 0);
            assert_eq!(outcome.coverage.owned_retired, 0);
            assert_eq!(fs::read(f.targets[0].join("p")).unwrap(), b"old-leaf");
        } else {
            assert!(outcome.coverage.complete);
            assert_eq!(outcome.coverage.installed, 2);
            assert_eq!(outcome.coverage.owned_retired, 1);
            let report = outcome.outcome.unwrap();
            assert_eq!(report.completed.files_copied, 2);
            assert_eq!(report.completed.files_removed, 1);
            assert_eq!(report.completed.directories_created, 1);
            assert!(!f.targets[0].join("p/unlisted").exists());
        }
        clean(&f.targets[0]);
    }
}

#[test]
fn owned_leaf_now_directory_refuses_and_successful_collapse_consumes_obsolete_subtree_once() {
    let f = Fixture::new(1);
    file(f.source.join("q"), b"new");
    file(f.targets[0].join("q/a"), b"old-a");
    let refused = run(
        &f,
        &PreparedLeafList::new(["q"]).unwrap(),
        &OwnedLeafSet::new(["q"]).unwrap(),
        ListedIntent::RenewOwned,
    );
    assert!(refused.outcome.is_err());
    assert!(f.targets[0].join("q/a").is_file());
    let outcome = run(
        &f,
        &PreparedLeafList::new(["q"]).unwrap(),
        &OwnedLeafSet::new(["q/a", "q/missing"]).unwrap(),
        ListedIntent::RenewOwned,
    );
    assert!(outcome.coverage.complete);
    assert_eq!(outcome.coverage.owned_retired, 2);
    assert_eq!(outcome.coverage.installed, 1);
    let report = outcome.outcome.unwrap();
    assert_eq!(report.completed.files_removed, 1);
    assert_eq!(report.completed.directories_removed, 1);
    assert_eq!(fs::read(f.targets[0].join("q")).unwrap(), b"new");
}

#[derive(Clone, Copy)]
struct Guard {
    refuse: bool,
}
impl ListedGuard for Guard {
    fn check(&self, at: ListedCandidate<'_>, _: ListedFacts<'_>) -> Result<(), CheckError> {
        if self.refuse && matches!(at.observed, ListedObserved::Entry(e) if e.name == "z") {
            return Err("actual later guard refusal".into());
        }
        Ok(())
    }
}
#[test]
fn late_guard_refusal_is_zero_effect_for_its_lane_and_peers_remain_independent() {
    let f = Fixture::new(2);
    file(f.source.join("a"), b"a");
    file(f.source.join("z"), b"z");
    let bindings = f.bindings(CopyPolicy::Copy);
    let ids = [TargetId("bad".into()), TargetId("good".into())];
    let guards = [Guard { refuse: true }, Guard { refuse: false }];
    let owned = OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap();
    let desired = PreparedLeafList::new(["a", "z"]).unwrap();
    let targets: Vec<_> = (0..2)
        .map(|i| ListedTarget {
            id: &ids[i],
            binding: &bindings[i],
            owned: &owned,
            intent: ListedIntent::CreateAbsent,
            guard: &guards[i],
            retained_attributes: Default::default(),
        })
        .collect();
    let outcomes = reconcile_listed(&SourceSession::new(&f.source), &desired, &targets)
        .unwrap()
        .outcomes;
    assert!(outcomes[0].outcome.is_err());
    assert_eq!(outcomes[0].coverage.installed, 0);
    assert_eq!(fs::read_dir(&f.targets[0]).unwrap().count(), 0);
    assert!(outcomes[1].coverage.complete);
    assert_eq!(outcomes[1].coverage.installed, 2);
}

#[test]
fn absent_retained_and_staged_lanes_share_real_source_lookup_once_with_zero_cache() {
    let f = Fixture::new(3);
    let mut leaves = Vec::new();
    for i in 0..40 {
        let path = format!("q/branch-{i:02}/file");
        file(f.source.join(&path), b"payload");
        leaves.push(path);
    }
    fs::create_dir(f.targets[1].join("q")).unwrap();
    file(f.targets[2].join("q"), b"owned obstruction");
    let policy = if std::env::var_os("DIFF_DIRS_SYNC_REQUIRE_REFLINK").is_some() {
        CopyPolicy::ReflinkRequired
    } else {
        CopyPolicy::Copy
    };
    let bindings = f.bindings(policy);
    let owned = [
        OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
        OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
        OwnedLeafSet::new(["q"]).unwrap(),
    ];
    let ids = [
        TargetId("absent".into()),
        TargetId("retained".into()),
        TargetId("staged".into()),
    ];
    let targets: Vec<_> = (0..3)
        .map(|i| ListedTarget {
            id: &ids[i],
            binding: &bindings[i],
            owned: &owned[i],
            intent: ListedIntent::RenewOwned,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        })
        .collect();
    let source = SourceSession::with_cache_limits(
        &f.source,
        ObservationResources::default(),
        SourceCacheLimits {
            batches: 0,
            charged_capacity: 0,
        },
    );
    let report =
        reconcile_listed(&source, &PreparedLeafList::new(&leaves).unwrap(), &targets).unwrap();
    for (i, outcome) in report.outcomes.into_iter().enumerate() {
        assert!(outcome.coverage.complete, "lane {i}: {:?}", outcome.outcome);
        assert_eq!(outcome.coverage.installed, 40);
        if policy == CopyPolicy::ReflinkRequired {
            assert_eq!(outcome.outcome.unwrap().completed.files_reflinked, 40);
        }
        clean(&f.targets[i]);
    }
    let diagnostic = source.diagnostics();
    assert_eq!(diagnostic.declared.metadata_acquisitions, 81);
    assert_eq!(diagnostic.declared.listings, 0);
    assert_eq!(diagnostic.active_batches, 0);
    assert_eq!(diagnostic.retained_batches, 0);
}

#[test]
fn absent_structural_proof_has_zero_retention_but_complete_owned_retirement() {
    let f = Fixture::new(1);
    let outcome = run(
        &f,
        &PreparedLeafList::new(Vec::<PathBuf>::new()).unwrap(),
        &OwnedLeafSet::new(["missing/a", "missing/deep/b"]).unwrap(),
        ListedIntent::RenewOwned,
    );
    assert!(outcome.coverage.complete);
    assert_eq!(outcome.coverage.owned_retired, 2);
    let report = outcome.outcome.unwrap();
    assert_eq!(report.policy.retained, 0);
    assert_eq!(report.completed, Progress::default());
}

#[cfg(target_os = "linux")]
#[test]
fn actual_clone_failure_keeps_known_retirement_and_healthy_peer_complete() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut f = Fixture::new(2);
    file(f.source.join("z"), b"actual required reflink");
    let external = tempfile::tempdir_in("/tmp/opencode").unwrap();
    f.targets[0] = external.path().join("receiver");
    fs::create_dir(&f.targets[0]).unwrap();
    assert_ne!(
        fs::metadata(&f.source).unwrap().dev(),
        fs::metadata(&f.targets[0]).unwrap().dev(),
        "real distinct filesystems required"
    );
    for target in &f.targets {
        file(target.join("a"), b"obsolete");
        fs::set_permissions(target, fs::Permissions::from_mode(0o555)).unwrap();
    }
    let bindings = f.bindings(CopyPolicy::ReflinkRequired);
    let ids = [TargetId("bad".into()), TargetId("good".into())];
    let owned = OwnedLeafSet::new(["a", "already-absent"]).unwrap();
    let desired = PreparedLeafList::new(["z"]).unwrap();
    let targets: Vec<_> = (0..2)
        .map(|i| ListedTarget {
            id: &ids[i],
            binding: &bindings[i],
            owned: &owned,
            intent: ListedIntent::RenewOwned,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        })
        .collect();
    let report = reconcile_listed(&SourceSession::new(&f.source), &desired, &targets).unwrap();
    let failed = &report.outcomes[0];
    assert!(!failed.coverage.complete);
    assert_eq!(failed.coverage.installed, 0);
    assert_eq!(failed.coverage.owned_retired, 2);
    let failure = failed.outcome.as_ref().unwrap_err();
    assert_eq!(failure.primary.operation, "prepare reflink");
    assert_eq!(failure.completed.files_removed, 1);
    assert!(
        failure
            .primary
            .cause
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .raw_os_error()
            .is_some()
    );
    assert!(report.outcomes[1].coverage.complete);
    assert_eq!(
        report.outcomes[1]
            .outcome
            .as_ref()
            .unwrap()
            .completed
            .files_reflinked,
        1
    );
    for target in &f.targets {
        assert_eq!(
            fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o555
        );
        clean(target);
        fs::set_permissions(target, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

// Deliberately impure test-only fault injection at the pure guard seam. Production
// guards must not mutate trees; these force genuine cleanup/publication I/O errors
// after known effects, without adding a production fault API or post-failure scan.
struct Fault {
    target: PathBuf,
    cleanup: bool,
    seen: std::sync::atomic::AtomicUsize,
}
impl ListedGuard for Fault {
    fn check(&self, at: ListedCandidate<'_>, _: ListedFacts<'_>) -> Result<(), CheckError> {
        if let ListedObserved::Entry(entry) = at.observed {
            let trigger = if self.cleanup {
                entry.parent == Path::new("z")
            } else {
                at.mode == ListedMode::CoupledRemoval
            };
            if trigger {
                let call = self.seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if self.cleanup || call == 1 {
                    let arena = fs::read_dir(&self.target)
                        .unwrap()
                        .map(Result::unwrap)
                        .find(|e| {
                            e.file_name()
                                .as_encoded_bytes()
                                .starts_with(b".diff-dirs-sync-")
                        })
                        .unwrap()
                        .path();
                    if self.cleanup {
                        fs::write(
                            arena.join("unexpected-private-artifact"),
                            b"force cleanup error",
                        )
                        .unwrap();
                    } else {
                        fs::remove_file(arena.join("0")).unwrap();
                    }
                }
            }
        }
        Ok(())
    }
}
#[test]
fn cleanup_failure_cannot_complete_even_when_all_desired_renames_succeeded() {
    let f = Fixture::new(1);
    file(f.source.join("a"), b"a");
    file(f.source.join("z/b"), b"b");
    let bindings = f.bindings(CopyPolicy::Copy);
    let id = TargetId("cleanup".into());
    let desired = PreparedLeafList::new(["a", "z/b"]).unwrap();
    let owned = OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap();
    let guard = Fault {
        target: f.targets[0].clone(),
        cleanup: true,
        seen: Default::default(),
    };
    let report = reconcile_listed(
        &SourceSession::new(&f.source),
        &desired,
        &[ListedTarget {
            id: &id,
            binding: &bindings[0],
            owned: &owned,
            intent: ListedIntent::CreateAbsent,
            guard: &guard,
            retained_attributes: Default::default(),
        }],
    )
    .unwrap();
    let outcome = &report.outcomes[0];
    assert_eq!(outcome.coverage.installed, 2);
    assert!(!outcome.coverage.complete);
    let failure = outcome.outcome.as_ref().unwrap_err();
    assert_eq!(failure.primary.operation, "clean private staging directory");
    assert_eq!(failure.completed.files_copied, 2);
    assert_eq!(fs::read(f.targets[0].join("z/b")).unwrap(), b"b");
}
#[test]
fn coupled_old_retirement_survives_later_publication_failure_without_postfailure_census() {
    let f = Fixture::new(1);
    file(f.source.join("q"), b"new");
    file(f.targets[0].join("q/a"), b"old");
    let bindings = f.bindings(CopyPolicy::Copy);
    let id = TargetId("publication".into());
    let desired = PreparedLeafList::new(["q"]).unwrap();
    let owned = OwnedLeafSet::new(["q/a", "q/absent"]).unwrap();
    let guard = Fault {
        target: f.targets[0].clone(),
        cleanup: false,
        seen: Default::default(),
    };
    let report = reconcile_listed(
        &SourceSession::new(&f.source),
        &desired,
        &[ListedTarget {
            id: &id,
            binding: &bindings[0],
            owned: &owned,
            intent: ListedIntent::RenewOwned,
            guard: &guard,
            retained_attributes: Default::default(),
        }],
    )
    .unwrap();
    let outcome = &report.outcomes[0];
    assert!(!outcome.coverage.complete);
    assert_eq!(outcome.coverage.installed, 0);
    assert_eq!(outcome.coverage.owned_retired, 2);
    let failure = outcome.outcome.as_ref().unwrap_err();
    assert_eq!(failure.primary.operation, "install prepared node");
    assert_eq!(failure.completed.files_removed, 1);
    assert_eq!(failure.completed.directories_removed, 1);
    assert_eq!(guard.seen.load(std::sync::atomic::Ordering::Relaxed), 2);
    assert!(!f.targets[0].join("q").exists());
    clean(&f.targets[0]);
}

#[cfg(unix)]
#[test]
fn restrictive_umask_preserves_one_created_scope_through_inspection_and_postorder_failure() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "DIFF_DIRS_LISTED_UMASK_CHILD";
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/listed-umask");
    if std::env::var_os(CHILD).is_none() {
        fs::create_dir_all(&scratch).unwrap();
        let output = std::process::Command::new("sh")
            .args([
                "-c",
                "umask 0777; exec \"$1\" --exact restrictive_umask_preserves_one_created_scope_through_inspection_and_postorder_failure --nocapture",
                "listed-umask-test",
            ])
            .arg(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let temp = tempfile::tempdir_in(fs::canonicalize(scratch).unwrap()).unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let source_root = temp.path().join("source");
    fs::create_dir(&source_root).unwrap();
    fs::set_permissions(&source_root, fs::Permissions::from_mode(0o700)).unwrap();
    for path in ["p", "p/deep"] {
        fs::create_dir(source_root.join(path)).unwrap();
        fs::set_permissions(source_root.join(path), fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(
        source_root.join("p/deep/value"),
        b"post-umask physical copy",
    )
    .unwrap();
    fs::set_permissions(
        source_root.join("p/deep/value"),
        fs::Permissions::from_mode(0o444),
    )
    .unwrap();
    fs::set_permissions(source_root.join("p"), fs::Permissions::from_mode(0o751)).unwrap();
    fs::set_permissions(
        source_root.join("p/deep"),
        fs::Permissions::from_mode(0o750),
    )
    .unwrap();
    let paths: Vec<_> = (0..3)
        .map(|i| temp.path().join(format!("target-{i}")))
        .collect();
    for path in &paths[1..] {
        fs::create_dir(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(paths[2].join("p"), b"old owned leaf").unwrap();
    fs::set_permissions(paths[2].join("p"), fs::Permissions::from_mode(0o444)).unwrap();
    let policy = if std::env::var_os("DIFF_DIRS_SYNC_REQUIRE_REFLINK").is_some() {
        CopyPolicy::ReflinkRequired
    } else {
        CopyPolicy::Copy
    };
    let bindings: Vec<_> = paths
        .iter()
        .map(|p| EffectBinding::new(&source_root, p, policy).unwrap())
        .collect();
    let desired = PreparedLeafList::new(["p/deep/value"]).unwrap();
    let owned = [
        OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
        OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap(),
        OwnedLeafSet::new(["p"]).unwrap(),
    ];
    let ids = [
        TargetId("new-root".into()),
        TargetId("retained".into()),
        TargetId("staged".into()),
    ];
    struct Refuse(bool);
    impl ListedGuard for Refuse {
        fn check(&self, at: ListedCandidate<'_>, _: ListedFacts<'_>) -> Result<(), CheckError> {
            if self.0 && matches!(at.observed, ListedObserved::Entry(e) if e.name == "value") {
                Err("deep batch refusal".into())
            } else {
                Ok(())
            }
        }
    }
    for refuse in [true, false] {
        let guard = Refuse(refuse);
        let targets: Vec<_> = (0..3)
            .map(|i| ListedTarget {
                id: &ids[i],
                binding: &bindings[i],
                owned: &owned[i],
                intent: ListedIntent::RenewOwned,
                guard: &guard,
                retained_attributes: Default::default(),
            })
            .collect();
        let source = SourceSession::new(&source_root);
        let report = reconcile_listed(&source, &desired, &targets).unwrap();
        assert_eq!(source.diagnostics().declared.metadata_acquisitions, 3);
        for (i, outcome) in report.outcomes.into_iter().enumerate() {
            if refuse {
                let failure = outcome.outcome.unwrap_err();
                assert_eq!(outcome.coverage.installed, 0);
                assert!(!outcome.coverage.complete);
                assert_eq!(failure.completed.directories_created, [3, 2, 0][i]);
                assert_eq!(failure.completed.directory_permissions_set, [6, 4, 0][i]);
                if i == 2 {
                    assert_eq!(fs::read(paths[i].join("p")).unwrap(), b"old owned leaf");
                    clean(&paths[i]);
                    continue;
                }
            } else {
                assert!(outcome.coverage.complete, "lane {i}: {:?}", outcome.outcome);
                assert_eq!(outcome.coverage.installed, 1);
                assert_eq!(
                    fs::read(paths[i].join("p/deep/value")).unwrap(),
                    b"post-umask physical copy"
                );
            }
            assert_eq!(
                fs::metadata(paths[i].join("p"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o751
            );
            assert_eq!(
                fs::metadata(paths[i].join("p/deep"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o750
            );
            clean(&paths[i]);
        }
    }
}

#[test]
fn absent_only_publish_refuses_occupied_destination_and_preserves_collider_bytes() {
    let f = Fixture::new(2);
    file(f.source.join("a.txt"), b"donor-new-bytes");
    file(f.source.join("b.txt"), b"donor-b-bytes");

    // 1. Pre-existing collider at destination under CreateAbsent is refused without overwriting it.
    let target_pre = &f.targets[0];
    file(target_pre.join("a.txt"), b"pre-existing-collider");
    let desired = PreparedLeafList::new(["a.txt"]).unwrap();
    let owned = OwnedLeafSet::new(["a.txt"]).unwrap();
    let binding_pre = EffectBinding::new(&f.source, target_pre, CopyPolicy::Copy).unwrap();
    let source = SourceSession::new(&f.source);
    let id = TargetId("pre".into());
    let report_pre = reconcile_listed(
        &source,
        &desired,
        &[ListedTarget {
            id: &id,
            binding: &binding_pre,
            owned: &owned,
            intent: ListedIntent::CreateAbsent,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        }],
    )
    .unwrap();
    assert!(report_pre.outcomes[0].outcome.is_err());
    assert!(!report_pre.outcomes[0].coverage.complete);
    assert_eq!(
        fs::read(target_pre.join("a.txt")).unwrap(),
        b"pre-existing-collider"
    );

    // 2. Late collider appearing AFTER observation saw Absent (injected inside ListedGuard::check)
    //    hits `ListedScope::publish`'s kernel `atomic_noreplace_rename` (`RENAME_NOREPLACE`) path:
    //    MUST refuse with `publish prepared node` and preserve the collider's exact bytes untouched!
    struct RaceColliderGuard {
        target_file: PathBuf,
    }
    impl ListedGuard for RaceColliderGuard {
        fn check(&self, at: ListedCandidate<'_>, _: ListedFacts<'_>) -> Result<(), CheckError> {
            if matches!(at.observed, ListedObserved::Entry(e) if e.name == "b.txt") {
                fs::write(&self.target_file, b"late-collider-bytes").unwrap();
            }
            Ok(())
        }
    }

    let target_race = &f.targets[1];
    let desired_b = PreparedLeafList::new(["b.txt"]).unwrap();
    let empty_owned = OwnedLeafSet::new(Vec::<PathBuf>::new()).unwrap();
    let binding_race = EffectBinding::new(&f.source, target_race, CopyPolicy::Copy).unwrap();
    let guard = RaceColliderGuard {
        target_file: target_race.join("b.txt"),
    };
    let id_race = TargetId("race".into());
    let source_race = SourceSession::new(&f.source);
    let report_race = reconcile_listed(
        &source_race,
        &desired_b,
        &[ListedTarget {
            id: &id_race,
            binding: &binding_race,
            owned: &empty_owned,
            intent: ListedIntent::CreateAbsent,
            guard: &guard,
            retained_attributes: Default::default(),
        }],
    )
    .unwrap();

    let outcome = &report_race.outcomes[0];
    let failure = outcome
        .outcome
        .as_ref()
        .expect_err("AbsentOnly publish must refuse late collider");
    assert_eq!(failure.primary.operation, "publish prepared node");
    assert!(
        failure
            .primary
            .to_string()
            .contains("destination changed or exceeds selected grant"),
        "unexpected error: {}",
        failure.primary
    );
    assert!(!outcome.coverage.complete);
    assert_eq!(outcome.coverage.installed, 0);
    assert_eq!(
        fs::read(target_race.join("b.txt")).unwrap(),
        b"late-collider-bytes",
        "kernel no-replace rename MUST preserve collider bytes untouched"
    );
    // Staging directory must also have been cleaned up cleanly.
    let entries: Vec<_> = fs::read_dir(target_race).unwrap().collect();
    assert_eq!(
        entries.len(),
        1,
        "only collider b.txt should remain, no leaked staging dir"
    );
}

#[cfg(unix)]
#[test]
fn annealing1_listed_preserves_primary_walker_observation_error_without_masking_or_duplication() {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new(1);
    fs::create_dir_all(f.source.join("a/b/sealed")).unwrap();
    fs::write(f.source.join("a/b/sealed/file"), b"donor").unwrap();
    fs::set_permissions(
        f.source.join("a/b/sealed"),
        fs::Permissions::from_mode(0o000),
    )
    .unwrap();

    let failure = diff_dirs_transfer_sync::seed_leaves(
        &f.source,
        &f.targets[0],
        ["a/b/sealed/file"],
        CopyPolicy::Copy,
        diff_dirs_tree_inspect::NoCheck,
    )
    .expect_err("unsearchable donor directory must fail");

    fs::set_permissions(
        f.source.join("a/b/sealed"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();

    assert_ne!(
        failure.primary.operation, "finish listed coverage",
        "primary observation cause must not be masked by finish listed coverage"
    );
    assert_eq!(
        failure.primary.path,
        f.source.join("a/b/sealed/file"),
        "primary error path must identify donor sealed/file, not target root"
    );
    let io_err = failure
        .primary
        .cause
        .downcast_ref::<std::io::Error>()
        .expect("primary cause must retain std::io::Error");
    assert_eq!(io_err.kind(), ErrorKind::PermissionDenied);
    assert!(
        failure.secondary.is_empty(),
        "primary error must be preserved once across multiple cleanup frames, got secondary: {:?}",
        failure.secondary
    );
}
