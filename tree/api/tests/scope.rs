mod support;
use diff_dirs_tree_api as diff_dirs;

use diff_dirs::{CheckError, Entry, NoCheck, Visit};
use std::path::Path;
use support::{Fixture, file};

fn scope(path: &Path) -> Visit {
    if path.file_name().is_some_and(|name| name == "private") {
        Visit::PreserveTree
    } else {
        Visit::Reconcile
    }
}

#[test]
fn scope_is_pair_wide_and_precedes_observation_of_equal_and_one_sided_names() {
    let f = Fixture::new();
    f.both_dir("private");
    file(&f.original.join("private/hidden"), b"source");
    file(&f.target.join("private/hidden"), b"different");
    f.both_file("equal", b"same");
    let check = |entry: Entry<'_>| -> Result<(), CheckError> {
        assert!(!entry.relative_path().starts_with("private"));
        Ok(())
    };
    let mut walk = diff_dirs::walk_scoped(&f.original, &f.target, check, scope).unwrap();
    assert!(walk.next().is_none());
    let summary = walk.into_summary();
    assert_eq!(summary.excluded, 1); // once per union name, not once per side
    assert!(!summary.is_clean());
    assert!(!summary.is_complete());
    assert_eq!(summary.state, diff_dirs::ScanState::Complete);
    std::fs::remove_dir_all(f.original.join("private")).unwrap();
    let mut walk = diff_dirs::walk_scoped(&f.original, &f.target, NoCheck, scope).unwrap();
    assert!(walk.next().is_none()); // hidden source absence is not a removal
    assert!(!diff_dirs::scope_includes(
        &scope,
        Path::new("private/fabricated/reincluded")
    ));
}

#[cfg(unix)]
#[test]
fn excluded_special_entries_and_unreadable_interiors_are_not_inspected() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let _socket = std::os::unix::net::UnixListener::bind(f.original.join("private")).unwrap();
    std::fs::create_dir(f.target.join("private")).unwrap();
    std::fs::set_permissions(
        f.target.join("private"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    let mut walk = diff_dirs::walk_scoped(&f.original, &f.target, NoCheck, scope).unwrap();
    assert!(walk.next().is_none());
    let audit =
        diff_dirs::audit_scoped(&f.original, diff_dirs::Side::Original, &NoCheck, &scope).unwrap();
    assert_eq!(audit.excluded, 1);
    std::fs::set_permissions(
        f.target.join("private"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
}

#[cfg(feature = "parallel")]
#[test]
fn scoped_frontier_joins_policy_before_children_and_commits_only_prefix_counts() {
    let f = Fixture::new();
    for name in ["a", "b", "c"] {
        f.both_dir(format!("{name}/private"));
        file(&f.original.join(format!("{name}/private/hidden")), b"x");
    }
    file(&f.original.join("b/new"), b"x");
    let mut serial = diff_dirs::walk_scoped(&f.original, &f.target, NoCheck, scope).unwrap();
    let records = serial.by_ref().collect::<Result<Vec<_>, _>>().unwrap();
    let expected = serial.into_summary();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    for k in [0, 4] {
        let limits = diff_dirs::ParallelLimits::new(std::num::NonZeroUsize::new(2).unwrap(), k);
        let mut walk =
            diff_dirs::walk_in_pool_scoped(&f.original, &f.target, &pool, limits, NoCheck, scope)
                .unwrap();
        assert_eq!(
            walk.by_ref().collect::<Result<Vec<_>, _>>().unwrap(),
            records
        );
        assert_eq!(walk.into_summary(), expected);
    }
}

#[test]
fn walk_scoped_root_preserve_tree_suppresses_contents_after_structural_checks() {
    let f = Fixture::new();
    file(&f.original.join("only_in_source"), b"new");
    file(&f.target.join("only_in_target"), b"old");

    let preserve_root = |p: &Path| {
        if p.as_os_str().is_empty() {
            Visit::PreserveTree
        } else {
            Visit::Reconcile
        }
    };

    // 1. Valid directory roots: zero diffs, exhausted, not complete, excluded == 1.
    let mut walk = diff_dirs::walk_scoped(&f.original, &f.target, NoCheck, preserve_root).unwrap();
    assert!(
        walk.next().is_none(),
        "preserving root must yield zero diffs"
    );
    let summary = walk.into_summary();
    assert!(summary.is_exhausted());
    assert!(!summary.is_complete());
    assert!(!summary.is_clean());
    assert!(summary.scoped);
    assert_eq!(summary.excluded, 1);
    assert_eq!(summary.examined_directories, 0);

    // 2. Mandatory root structural checks still run even when root is preserved!
    let leaf_target = f.root.join("not-a-dir");
    file(&leaf_target, b"file");
    assert!(matches!(
        diff_dirs::walk_scoped(&f.original, &leaf_target, NoCheck, preserve_root),
        Err(diff_dirs::Error::NotDirectory { .. })
    ));

    // 3. Mandatory root Check still runs even when root is preserved!
    let refuse_root = |entry: Entry<'_>| -> Result<(), CheckError> {
        if entry.relative_path().as_os_str().is_empty() {
            return Err("root refused".into());
        }
        Ok(())
    };
    assert!(matches!(
        diff_dirs::walk_scoped(&f.original, &f.target, refuse_root, preserve_root),
        Err(diff_dirs::Error::Refused { .. })
    ));

    // 4. Pooled walk_in_pool_scoped matches identically.
    #[cfg(feature = "parallel")]
    {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let limits = diff_dirs::ParallelLimits::for_pool(&pool);
        let mut pwalk = diff_dirs::walk_in_pool_scoped(
            &f.original,
            &f.target,
            &pool,
            limits,
            NoCheck,
            preserve_root,
        )
        .unwrap();
        assert!(pwalk.next().is_none());
        let psummary = pwalk.into_summary();
        assert_eq!(psummary, summary);
    }
}
