//! Behavioral and semantic regression suite for the unified `SyncStream` / `Walker`
//! convenience facades (`mirror`, `mirror_checked`, `mirror_in_pool`, `update`,
//! `clear`, `seed_leaves`) and core filesystem semantics (permissions, symlinks,
//! hardlinks, CoW reflinks, restrictive umask, checked refusals, and scope preservation).

use std::fs;
use std::path::{Path, PathBuf};

use diff_dirs_transfer_sync::{
    CopyPolicy, Progress, clear, mirror, mirror_checked, seed_leaves, update,
};
use diff_dirs_tree_inspect::{CheckError, Entry, NoCheck, Visit};

struct Fixture {
    _temp: tempfile::TempDir,
    source: PathBuf,
    target: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let scratch =
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../.test-agent/facade-{name}"));
        fs::create_dir_all(&scratch).unwrap();
        let temp = tempfile::tempdir_in(fs::canonicalize(&scratch).unwrap()).unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        Self {
            _temp: temp,
            source,
            target,
        }
    }

    /// Short-path tempdir fixture for Unix-domain socket tests so `UnixListener::bind`
    /// stays well under Linux's 108-byte `SUN_LEN` even in deep checkouts or unpacked crates.
    #[cfg(unix)]
    fn new_socket(tag: &str) -> Self {
        let temp = tempfile::Builder::new()
            .prefix(&format!("dd-{tag}-"))
            .tempdir()
            .unwrap();
        let source = temp.path().join("s");
        let target = temp.path().join("t");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        Self {
            _temp: temp,
            source,
            target,
        }
    }
}

#[cfg(unix)]
impl Drop for Fixture {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        fn relax(p: &Path) {
            if let Ok(m) = fs::symlink_metadata(p)
                && m.is_dir()
            {
                let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o700));
                if let Ok(rd) = fs::read_dir(p) {
                    for e in rd.flatten() {
                        relax(&e.path());
                    }
                }
            }
        }
        relax(self._temp.path());
    }
}

fn file(path: impl AsRef<Path>, content: &[u8]) {
    let p = path.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, content).unwrap();
}

#[test]
fn mirror_absent_target_initializes_and_clean_repeat_is_noop() {
    let f = Fixture::new("init");
    fs::remove_dir(&f.target).unwrap();
    file(f.source.join("a.txt"), b"alpha");
    file(f.source.join("sub/b.txt"), b"beta");
    fs::create_dir(f.source.join("empty")).unwrap();

    let first = mirror(&f.source, &f.target, CopyPolicy::Copy).unwrap();
    assert!(first.policy.satisfied);
    assert_eq!(first.completed.files_copied, 2);
    assert_eq!(fs::read(f.target.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(fs::read(f.target.join("sub/b.txt")).unwrap(), b"beta");
    assert!(f.target.join("empty").is_dir());

    #[cfg(unix)]
    let before_ino = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(f.target.join("a.txt")).unwrap().ino()
    };

    let second = mirror(&f.source, &f.target, CopyPolicy::Copy).unwrap();
    assert!(second.policy.satisfied);
    assert_eq!(second.completed, Progress::default());

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::metadata(f.target.join("a.txt")).unwrap().ino(),
            before_ino
        );
    }

    // Existing leaf root is rejected without overwriting it.
    let leaf_root = f._temp.path().join("leaf-root");
    fs::write(&leaf_root, b"not-a-dir").unwrap();
    assert!(mirror(&f.source, &leaf_root, CopyPolicy::Copy).is_err());
    assert_eq!(fs::read(&leaf_root).unwrap(), b"not-a-dir");
}

#[cfg(unix)]
#[test]
fn mirror_covers_all_six_type_transitions_literal_links_and_native_names() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    let f = Fixture::new("transitions");
    // 1. file -> symlink
    symlink("../dangling-target", f.source.join("file_to_link")).unwrap();
    file(f.target.join("file_to_link"), b"old-file");
    // 2. symlink -> file
    file(f.source.join("link_to_file"), b"new-file");
    symlink("../old-link", f.target.join("link_to_file")).unwrap();
    // 3. file -> directory (Expand)
    file(f.source.join("file_to_dir/child"), b"expanded");
    file(f.target.join("file_to_dir"), b"old-leaf");
    // 4. symlink -> directory (Expand)
    file(f.source.join("link_to_dir/child"), b"expanded-link");
    symlink("old", f.target.join("link_to_dir")).unwrap();
    // 5. directory -> file (Collapse)
    file(f.source.join("dir_to_file"), b"collapsed");
    file(f.target.join("dir_to_file/nested/old"), b"gone");
    // 6. directory -> symlink (Collapse)
    symlink("collapsed-link", f.source.join("dir_to_link")).unwrap();
    file(f.target.join("dir_to_link/old"), b"gone");
    // 7. non-UTF8 native filename
    let raw_name = OsStr::from_bytes(b"native-\xff-name");
    file(f.source.join(raw_name), b"native-bytes");

    let report = mirror(&f.source, &f.target, CopyPolicy::Copy).unwrap();
    assert!(report.policy.satisfied);
    assert_eq!(
        fs::read_link(f.target.join("file_to_link")).unwrap(),
        Path::new("../dangling-target")
    );
    assert_eq!(
        fs::read(f.target.join("link_to_file")).unwrap(),
        b"new-file"
    );
    assert_eq!(
        fs::read(f.target.join("file_to_dir/child")).unwrap(),
        b"expanded"
    );
    assert_eq!(
        fs::read(f.target.join("link_to_dir/child")).unwrap(),
        b"expanded-link"
    );
    assert_eq!(
        fs::read(f.target.join("dir_to_file")).unwrap(),
        b"collapsed"
    );
    assert_eq!(
        fs::read_link(f.target.join("dir_to_link")).unwrap(),
        Path::new("collapsed-link")
    );
    assert_eq!(fs::read(f.target.join(raw_name)).unwrap(), b"native-bytes");

    let clean = mirror(&f.source, &f.target, CopyPolicy::Copy).unwrap();
    assert_eq!(clean.completed, Progress::default());
}

#[cfg(unix)]
#[test]
fn hardlink_alias_is_preserved_and_readonly_dirs_restore_mode_and_mtime() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let f = Fixture::new("perms-hardlink");
    file(f.source.join("ro/file"), b"new-content-longer");
    let src_mtime =
        std::time::SystemTime::UNIX_EPOCH + std::time::Duration::new(1_700_000_123, 456_789_000);
    fs::File::options()
        .write(true)
        .open(f.source.join("ro/file"))
        .unwrap()
        .set_modified(src_mtime)
        .unwrap();
    fs::set_permissions(f.source.join("ro/file"), fs::Permissions::from_mode(0o640)).unwrap();

    file(f.target.join("ro/file"), b"old");
    let alias = f._temp.path().join("alias");
    fs::hard_link(f.target.join("ro/file"), &alias).unwrap();
    let alias_ino = fs::metadata(&alias).unwrap().ino();
    fs::set_permissions(f.target.join("ro"), fs::Permissions::from_mode(0o555)).unwrap();

    let report = mirror(&f.source, &f.target, CopyPolicy::Copy).unwrap();
    assert!(report.policy.satisfied);
    assert_eq!(
        fs::read(f.target.join("ro/file")).unwrap(),
        b"new-content-longer"
    );
    assert_eq!(fs::read(&alias).unwrap(), b"old");
    assert_eq!(fs::metadata(&alias).unwrap().ino(), alias_ino);
    assert_ne!(
        fs::metadata(f.target.join("ro/file")).unwrap().ino(),
        alias_ino
    );
    assert_eq!(
        fs::metadata(f.target.join("ro/file"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
    assert_eq!(
        fs::metadata(f.target.join("ro/file"))
            .unwrap()
            .modified()
            .unwrap(),
        src_mtime
    );
    assert_eq!(
        fs::metadata(f.target.join("ro"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o555
    );
}

#[cfg(target_os = "linux")]
#[test]
fn cow_reflink_required_cross_fs_fails_and_reflink_or_copy_falls_back() {
    use std::os::unix::fs::MetadataExt;

    let f = Fixture::new("cow-xfs");
    let payload = vec![b'x'; 65536];
    file(f.source.join("data.bin"), &payload);

    // Same-filesystem (Btrfs workspace) ReflinkRequired succeeds and edits are independent.
    let same_fs = mirror(&f.source, &f.target, CopyPolicy::ReflinkRequired).unwrap();
    assert_eq!(same_fs.completed.files_reflinked, 1);
    assert_eq!(same_fs.completed.files_copied, 0);
    fs::write(f.target.join("data.bin"), b"mutated").unwrap();
    assert_eq!(fs::read(f.source.join("data.bin")).unwrap(), payload);

    // Cross-filesystem (/tmp tmpfs) ReflinkRequired fails cleanly; ReflinkOrCopy falls back to copy.
    let xfs_temp = tempfile::tempdir_in("/tmp").unwrap();
    let xfs_target = xfs_temp.path().join("dst");
    fs::create_dir(&xfs_target).unwrap();
    if fs::metadata(&f.source).unwrap().dev() != fs::metadata(&xfs_target).unwrap().dev() {
        assert!(mirror(&f.source, &xfs_target, CopyPolicy::ReflinkRequired).is_err());
        let fallback = mirror(&f.source, &xfs_target, CopyPolicy::ReflinkOrCopy).unwrap();
        assert_eq!(fallback.completed.files_copied, 1);
        assert_eq!(fallback.completed.files_reflinked, 0);
        assert_eq!(fs::read(xfs_target.join("data.bin")).unwrap(), payload);
    }
}

#[test]
fn update_preserves_target_only_entries_while_syncing_donor() {
    let f = Fixture::new("update");
    file(f.source.join("shared.txt"), b"updated");
    file(f.source.join("added/new.txt"), b"new");
    file(f.target.join("shared.txt"), b"old");
    file(f.target.join("extra.txt"), b"keep-extra");
    file(f.target.join("extra_dir/leaf.txt"), b"keep-extra-dir");

    let report = update(&f.source, &f.target, CopyPolicy::Copy).unwrap();
    assert!(report.policy.satisfied);
    assert_eq!(fs::read(f.target.join("shared.txt")).unwrap(), b"updated");
    assert_eq!(fs::read(f.target.join("added/new.txt")).unwrap(), b"new");
    assert_eq!(fs::read(f.target.join("extra.txt")).unwrap(), b"keep-extra");
    assert_eq!(
        fs::read(f.target.join("extra_dir/leaf.txt")).unwrap(),
        b"keep-extra-dir"
    );
}

#[test]
fn mirror_checked_refuses_forbidden_entries_including_equal_and_expand() {
    fn refuse_admin(entry: Entry<'_>) -> Result<(), CheckError> {
        if entry.name == ".git" || entry.name == ".jj" {
            return Err("administrative entry forbidden".into());
        }
        Ok(())
    }

    // 1. Even equal `.git` entry is refused.
    let f = Fixture::new("checked-equal");
    file(f.source.join(".git/HEAD"), b"ref: main");
    file(f.target.join(".git/HEAD"), b"ref: main");
    assert!(mirror_checked(&f.source, &f.target, CopyPolicy::Copy, refuse_admin).is_err());

    // 2. Refusal inside Expand preserves old target leaf intact.
    let f2 = Fixture::new("checked-expand");
    file(f2.source.join("pkg/.jj/store"), b"forbidden");
    file(f2.target.join("pkg"), b"old-leaf-must-survive");
    assert!(mirror_checked(&f2.source, &f2.target, CopyPolicy::Copy, refuse_admin).is_err());
    assert_eq!(
        fs::read(f2.target.join("pkg")).unwrap(),
        b"old-leaf-must-survive"
    );
}

#[test]
fn clear_preserves_scoped_boundaries_and_containers() {
    let f = Fixture::new("clear-scope");
    file(f.target.join("delete/a.txt"), b"del");
    file(f.target.join("mixed/delete.txt"), b"del");
    file(f.target.join("mixed/local/keep.txt"), b"keep");
    file(f.target.join("local/keep2.txt"), b"keep2");

    let scope = |rel: &Path| {
        if rel == Path::new("local") || rel == Path::new("mixed/local") {
            Visit::PreserveTree
        } else {
            Visit::Reconcile
        }
    };
    let report = clear(&f.target, scope, NoCheck).unwrap();
    assert!(report.policy.satisfied);
    assert!(!f.target.join("delete").exists());
    assert!(!f.target.join("mixed/delete.txt").exists());
    assert_eq!(
        fs::read(f.target.join("mixed/local/keep.txt")).unwrap(),
        b"keep"
    );
    assert_eq!(
        fs::read(f.target.join("local/keep2.txt")).unwrap(),
        b"keep2"
    );

    // Repeating clear is a zero-work no-op.
    let repeat = clear(&f.target, scope, NoCheck).unwrap();
    assert_eq!(repeat.completed, Progress::default());
}

#[test]
fn seed_leaves_installs_absent_leaves_and_rejects_occupied_missing_and_invalid_paths() {
    let f = Fixture::new("seed");
    file(f.source.join("listed/deep/file"), b"payload");
    file(f.source.join("unlisted/ignored"), b"must-not-copy");
    #[cfg(unix)]
    std::os::unix::fs::symlink("deep/file", f.source.join("listed/link")).unwrap();

    #[cfg(unix)]
    let leaves = ["listed/deep/file", "listed/link"];
    #[cfg(not(unix))]
    let leaves = ["listed/deep/file"];

    let progress = seed_leaves(&f.source, &f.target, leaves, CopyPolicy::Copy, NoCheck).unwrap();
    assert_eq!(progress.files_copied, 1);
    assert!(!f.target.join("unlisted").exists());

    // Occupied leaf refuses.
    assert!(
        seed_leaves(
            &f.source,
            &f.target,
            ["listed/deep/file"],
            CopyPolicy::Copy,
            NoCheck
        )
        .is_err()
    );
    // Missing donor refuses.
    assert!(seed_leaves(&f.source, &f.target, ["missing"], CopyPolicy::Copy, NoCheck).is_err());
    // Directory as leaf refuses.
    assert!(seed_leaves(&f.source, &f.target, ["listed"], CopyPolicy::Copy, NoCheck).is_err());
    // Invalid parent-escape path refuses.
    assert!(
        seed_leaves(
            &f.source,
            &f.target,
            ["../escape"],
            CopyPolicy::Copy,
            NoCheck
        )
        .is_err()
    );
}

#[cfg(feature = "parallel")]
#[test]
fn mirror_in_pool_converges_across_pool_sizes() {
    use diff_dirs_transfer_sync::mirror_in_pool;
    use diff_dirs_tree_compare::ParallelLimits;
    use std::num::NonZeroUsize;

    for threads in [1usize, 4] {
        let f = Fixture::new(&format!("pool-{threads}"));
        for d in 0..8 {
            for i in 0..8 {
                file(
                    f.source.join(format!("dir_{d}/file_{i}.txt")),
                    format!("d{d}-f{i}").as_bytes(),
                );
            }
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let limits = ParallelLimits::new(NonZeroUsize::new(threads).unwrap(), 16);
        let r1 = mirror_in_pool(&f.source, &f.target, CopyPolicy::Copy, &pool, limits).unwrap();
        assert_eq!(r1.completed.files_copied, 64);
        let r2 = mirror_in_pool(&f.source, &f.target, CopyPolicy::Copy, &pool, limits).unwrap();
        assert_eq!(r2.completed, Progress::default());
    }
}

#[cfg(unix)]
#[test]
fn restrictive_umask_does_not_block_mirror_or_final_donor_modes() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "DIFF_DIRS_FACADE_UMASK_CHILD";
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/facade-umask");
    if std::env::var_os(CHILD).is_none() {
        fs::create_dir_all(&scratch).unwrap();
        let output = std::process::Command::new("sh")
            .args([
                "-c",
                "umask 0777; exec \"$1\" --exact restrictive_umask_does_not_block_mirror_or_final_donor_modes --nocapture",
                "facade-umask-test",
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

    let temp = tempfile::tempdir_in(fs::canonicalize(&scratch).unwrap()).unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let source = temp.path().join("source");
    let target = temp.path().join("target");
    fs::create_dir(&source).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir(source.join("sub")).unwrap();
    fs::set_permissions(source.join("sub"), fs::Permissions::from_mode(0o751)).unwrap();
    fs::write(source.join("sub/file"), b"umask-ok").unwrap();
    fs::set_permissions(source.join("sub/file"), fs::Permissions::from_mode(0o640)).unwrap();

    let report = mirror(&source, &target, CopyPolicy::Copy).unwrap();
    assert!(report.policy.satisfied);
    assert_eq!(fs::read(target.join("sub/file")).unwrap(), b"umask-ok");
    assert_eq!(
        fs::metadata(target.join("sub"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o751
    );
    assert_eq!(
        fs::metadata(target.join("sub/file"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
}

#[test]
fn facade_report_observed_summary_planned_and_policy_parity() {
    use diff_dirs_transfer_sync::{
        MirrorEffectPolicy, Policy, ScopeOptions, StreamLaneSpec, SyncStream, SyncStreamConfig,
    };
    use diff_dirs_tree_compare::{EntryCounts, ScanState};
    use diff_dirs_tree_inspect::ObserveAll;

    // 1. Absent-target initialization (`mirror`): observed MUST be None, planned == 5 (root + 2 files + 2 dirs).
    let f_init = Fixture::new("w4-report-init");
    fs::remove_dir(&f_init.target).unwrap();
    file(f_init.source.join("a.txt"), b"alpha");
    file(f_init.source.join("sub/b.txt"), b"beta");
    fs::create_dir(f_init.source.join("empty")).unwrap();

    let init = mirror(&f_init.source, &f_init.target, CopyPolicy::Copy).unwrap();
    assert!(
        init.observed.is_none(),
        "absent-target init must report observed: None"
    );
    assert_eq!(init.planned, 5);
    assert_eq!(init.completed.files_copied, 2);
    assert_eq!(init.completed.directories_created, 3);
    assert_eq!(
        init.policy,
        Policy {
            satisfied: true,
            deviated: 0,
            retained: 0,
            excluded: 0,
        }
    );

    // 2. Clean paired repeat (`mirror`): observed MUST be Some(Summary) and `is_clean() == true`.
    let clean = mirror(&f_init.source, &f_init.target, CopyPolicy::Copy).unwrap();
    let clean_obs = clean
        .observed
        .as_ref()
        .expect("paired mirror must populate Report.observed");
    assert_eq!(clean_obs.state, ScanState::Complete);
    assert!(
        clean_obs.is_clean(),
        "clean paired mirror observed summary should certify clean"
    );
    assert_eq!(clean_obs.examined_directories, 3);
    assert_eq!(clean_obs.equal, 4);
    assert_eq!(clean_obs.different, 0);
    assert_eq!(clean_obs.counts, EntryCounts::default());
    assert!(clean_obs.topmost_divergent.is_empty());
    assert!(clean_obs.changed_dirs.is_empty());
    assert_eq!(clean.planned, 0);
    assert_eq!(clean.completed, Progress::default());
    assert!(clean.policy.satisfied);

    // 3. Paired `mirror` with mixed deltas + opaque subtrees (added_dir & removed_dir):
    //    `observed.counts` counts opaque boundaries, while `planned` includes recursive batches!
    let f_mix = Fixture::new("w4-report-mixed");
    file(f_mix.source.join("same.txt"), b"identical");
    file(f_mix.target.join("same.txt"), b"identical");
    // Sync mtime so `same.txt` compares Equal under StatKey.
    let same_mtime = fs::metadata(f_mix.source.join("same.txt"))
        .unwrap()
        .modified()
        .unwrap();
    fs::File::options()
        .write(true)
        .open(f_mix.target.join("same.txt"))
        .unwrap()
        .set_modified(same_mtime)
        .unwrap();
    file(f_mix.source.join("changed.txt"), b"new-body-longer");
    file(f_mix.target.join("changed.txt"), b"old");
    file(f_mix.source.join("added.txt"), b"fresh");
    file(f_mix.source.join("added_dir/nested1.txt"), b"n1");
    file(f_mix.source.join("added_dir/nested2.txt"), b"n2");
    file(f_mix.source.join("file_to_dir/child.txt"), b"expanded");
    file(f_mix.target.join("file_to_dir"), b"old-leaf");
    file(f_mix.source.join("dir_to_file"), b"collapsed");
    file(f_mix.target.join("dir_to_file/old_inner.txt"), b"gone");
    file(f_mix.target.join("removed.txt"), b"del-leaf");
    file(f_mix.target.join("removed_dir/stale.txt"), b"del-nested");

    let mix = mirror(&f_mix.source, &f_mix.target, CopyPolicy::Copy).unwrap();
    let mix_obs = mix
        .observed
        .as_ref()
        .expect("paired mirror must populate Report.observed");
    assert_eq!(mix_obs.state, ScanState::Complete);
    assert!(!mix_obs.is_clean());
    assert!(mix_obs.has_differences());
    assert_eq!(
        mix_obs.examined_directories, 1,
        "only root is paired; one-sided subtrees are opaque"
    );
    assert_eq!(mix_obs.equal, 1);
    assert_eq!(mix_obs.different, 7);
    assert_eq!(mix_obs.counts.files.changed, 1);
    assert_eq!(mix_obs.counts.files.added, 2); // added.txt, dir_to_file
    assert_eq!(mix_obs.counts.files.removed, 2); // removed.txt, file_to_dir
    assert_eq!(mix_obs.counts.dirs.added, 2); // added_dir, file_to_dir
    assert_eq!(mix_obs.counts.dirs.removed, 2); // removed_dir, dir_to_file
    assert_eq!(mix_obs.topmost_divergent, vec![PathBuf::new()]);
    assert_eq!(mix_obs.changed_dirs, vec![PathBuf::new()]);
    // Immediate observed planned = 7; total recursive finalized planned = 7 + 2 (added_dir) + 1 (file_to_dir) + 1 (dir_to_file inner) + 1 (removed_dir) = 12!
    assert_eq!(mix_obs.planned, 7);
    assert_eq!(mix.planned, 12);
    assert_eq!(mix.completed.files_copied, 6);
    assert_eq!(mix.completed.directories_created, 2);
    assert_eq!(mix.completed.files_removed, 4);
    assert_eq!(mix.completed.directories_removed, 2);

    // 4. Paired `update`: preserves target-only entries -> `policy.retained == 2`, `observed == Some(Summary)`.
    let f_upd = Fixture::new("w4-report-update");
    file(f_upd.source.join("shared.txt"), b"updated-content");
    file(f_upd.source.join("added/new.txt"), b"new");
    file(f_upd.target.join("shared.txt"), b"old");
    file(f_upd.target.join("extra.txt"), b"keep");
    file(f_upd.target.join("extra_dir/leaf.txt"), b"keep-dir");

    let upd = update(&f_upd.source, &f_upd.target, CopyPolicy::Copy).unwrap();
    let upd_obs = upd
        .observed
        .as_ref()
        .expect("paired update must populate Report.observed");
    assert_eq!(upd_obs.state, ScanState::Complete);
    assert_eq!(upd_obs.examined_directories, 1);
    assert_eq!(upd_obs.counts.files.changed, 1);
    assert_eq!(upd_obs.counts.dirs.added, 1);
    assert_eq!(upd_obs.counts.files.removed, 1);
    assert_eq!(upd_obs.counts.dirs.removed, 1);
    assert_eq!(upd_obs.retained, 2);
    assert_eq!(upd.planned, 3); // shared.txt, added, added/new.txt
    assert_eq!(
        upd.policy,
        Policy {
            satisfied: true,
            deviated: 0,
            retained: 2,
            excluded: 0,
        }
    );

    // 5. `clear` with `PreserveTree` scope: `observed == None`, `excluded == 2`, `retained == 1`
    //    (necessary retained container `mixed/`), and `planned (4) != visible_completed (3)`!
    let f_clr = Fixture::new("w4-report-clear");
    file(f_clr.target.join("delete/a.txt"), b"del");
    file(f_clr.target.join("mixed/delete.txt"), b"del");
    file(f_clr.target.join("mixed/local/keep.txt"), b"keep");
    file(f_clr.target.join("local/keep2.txt"), b"keep2");
    let scope = |rel: &Path| {
        if rel == Path::new("local") || rel == Path::new("mixed/local") {
            Visit::PreserveTree
        } else {
            Visit::Reconcile
        }
    };
    let clr = clear(&f_clr.target, scope, NoCheck).unwrap();
    assert!(clr.observed.is_none(), "clear must report observed: None");
    assert_eq!(clr.planned, 4); // delete, delete/a.txt, mixed, mixed/delete.txt
    assert_eq!(clr.completed.files_removed, 2);
    assert_eq!(clr.completed.directories_removed, 1);
    assert_eq!(
        clr.policy,
        Policy {
            satisfied: true,
            deviated: 0,
            retained: 1,
            excluded: 2,
        }
    );

    // 6. Mid-run partial `Failure` via `mirror_checked`: root installs `a_ok.txt`, then
    //    `z_sub/.git/HEAD` is refused -> truthful partial `planned`, `completed`, `policy`, `observed`!
    let f_fail = Fixture::new("w4-report-partial-fail");
    file(f_fail.source.join("a_ok.txt"), b"copied-before-refusal");
    file(f_fail.source.join("z_sub/.git/HEAD"), b"ref: main");
    fs::create_dir(f_fail.target.join("z_sub")).unwrap();
    fn refuse_git(entry: Entry<'_>) -> Result<(), CheckError> {
        if entry.name == ".git" {
            return Err("git metadata refused".into());
        }
        Ok(())
    }
    let fail =
        mirror_checked(&f_fail.source, &f_fail.target, CopyPolicy::Copy, refuse_git).unwrap_err();
    assert!(!fail.policy.satisfied);
    assert_eq!(
        fail.planned, 1,
        "root planned a_ok.txt before z_sub selection was refused"
    );
    assert_eq!(fail.completed.files_copied, 1);
    let fail_obs = fail
        .observed
        .as_deref()
        .expect("paired partial Failure must preserve observed Summary");
    assert_eq!(fail_obs.state, ScanState::Failed);
    assert_eq!(fail_obs.examined_directories, 1);
    assert_eq!(fail_obs.counts.files.added, 1);
    assert_eq!(fail_obs.topmost_divergent, vec![PathBuf::new()]);
    assert_eq!(fail_obs.changed_dirs, vec![PathBuf::new()]);

    // 7. Equal-file renewal (`RenewOwned`) records `policy.deviated == 1` on `SyncStream`!
    let f_dev = Fixture::new("w4-report-deviated");
    file(f_dev.source.join("eq.txt"), b"same-data");
    file(f_dev.target.join("eq.txt"), b"same-data");
    let eq_mtime = fs::metadata(f_dev.source.join("eq.txt"))
        .unwrap()
        .modified()
        .unwrap();
    fs::File::options()
        .write(true)
        .open(f_dev.target.join("eq.txt"))
        .unwrap()
        .set_modified(eq_mtime)
        .unwrap();
    let dev_report = SyncStream::bind(
        ObserveAll::paired_only(),
        MirrorEffectPolicy::default().with_renew_equal_files(true),
        &f_dev.source,
        vec![StreamLaneSpec::writer(
            &f_dev.target,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let dev_lane = &dev_report.lanes[0];
    assert_eq!(dev_lane.accounting.planned, 1);
    assert_eq!(dev_lane.accounting.renewed_owned, 1);
    assert_eq!(dev_lane.accounting.policy.deviated, 1);
    assert!(dev_lane.accounting.policy.satisfied);
    let dev_obs = dev_lane.observed.as_ref().unwrap();
    assert_eq!(dev_obs.equal, 1);
    assert_eq!(dev_obs.different, 0);
    assert_eq!(dev_obs.deviated, 1);
    assert_eq!(dev_obs.planned, 1);
}

#[cfg(unix)]
#[test]
fn annealing1_p1_mirror_checked_refuses_protected_descendant_in_both_removal_and_collapse() {
    use diff_dirs_tree_inspect::{Purpose, Side};
    use std::os::unix::fs::symlink;
    use std::sync::{Arc, Mutex};

    for collapse in [false, true] {
        let f = Fixture::new(&format!("p1-collapse-{collapse}"));
        if collapse {
            file(f.source.join("d"), b"donor-file");
        }
        file(f.target.join("d/a-removable"), b"must-survive-on-collapse");
        file(f.target.join("d/z/protected"), b"local-secret");
        symlink("link-dest", f.target.join("d/z/sym")).unwrap();

        type SeenCheck = (PathBuf, Side, Purpose, Option<PathBuf>);
        let seen: Arc<Mutex<Vec<SeenCheck>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_c = Arc::clone(&seen);
        let checker = move |entry: Entry<'_>| -> Result<(), CheckError> {
            seen_c.lock().unwrap().push((
                entry.relative_path().to_path_buf(),
                entry.side,
                entry.purpose,
                entry.link_target.map(Path::to_path_buf),
            ));
            if entry.name == "protected" {
                assert_eq!(entry.side, Side::Target);
                assert_eq!(entry.purpose, Purpose::Remove);
                assert_eq!(entry.relative_path(), Path::new("d/z/protected"));
                assert_eq!(entry.metadata.len(), b"local-secret".len() as u64);
                return Err("protected".into());
            }
            Ok(())
        };

        let err = mirror_checked(&f.source, &f.target, CopyPolicy::Copy, checker)
            .expect_err("protected descendant MUST be refused in both removal and collapse");
        assert!(!err.policy.satisfied);
        assert!(
            f.target.join("d/z/protected").is_file(),
            "protected file must survive (collapse={collapse})"
        );
        if collapse {
            assert!(
                f.target.join("d/a-removable").is_file(),
                "collapse preflight refusal must leave earlier sibling untouched"
            );
            assert!(f.target.join("d").is_dir());
        }

        // Also verify symlink literal target is delivered to Check during Collapse preflight!
        let f_sym = Fixture::new(&format!("p1-collapse-sym-{collapse}"));
        if collapse {
            file(f_sym.source.join("d"), b"donor-file");
        }
        file(f_sym.target.join("d/a-removable"), b"sibling");
        fs::create_dir_all(f_sym.target.join("d/z")).unwrap();
        symlink("../secret-target", f_sym.target.join("d/z/bad-link")).unwrap();
        let sym_err = mirror_checked(
            &f_sym.source,
            &f_sym.target,
            CopyPolicy::Copy,
            |entry: Entry<'_>| -> Result<(), CheckError> {
                if entry.name == "bad-link" {
                    assert_eq!(entry.side, Side::Target);
                    assert_eq!(entry.purpose, Purpose::Remove);
                    assert_eq!(entry.relative_path(), Path::new("d/z/bad-link"));
                    assert_eq!(entry.link_target, Some(Path::new("../secret-target")));
                    return Err("forbidden symlink target".into());
                }
                Ok(())
            },
        );
        assert!(
            sym_err.is_err(),
            "symlink refusal must block removal/collapse={collapse}"
        );
        assert!(f_sym.target.join("d/z/bad-link").symlink_metadata().is_ok());
        if collapse {
            assert!(f_sym.target.join("d/a-removable").is_file());
        }
    }

    #[cfg(feature = "parallel")]
    {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let limits = diff_dirs_tree_compare::ParallelLimits::for_pool(&pool);
        for collapse in [false, true] {
            let f = Fixture::new(&format!("p1-pool-collapse-{collapse}"));
            if collapse {
                file(f.source.join("d"), b"donor-file");
            }
            file(f.target.join("d/a-removable"), b"sibling");
            file(f.target.join("d/z/protected"), b"secret");
            let res = diff_dirs_transfer_sync::mirror_checked_in_pool(
                &f.source,
                &f.target,
                CopyPolicy::Copy,
                |entry: Entry<'_>| -> Result<(), CheckError> {
                    if entry.name == "protected" {
                        return Err("protected".into());
                    }
                    Ok(())
                },
                &pool,
                limits,
            );
            assert!(
                res.is_err(),
                "pooled mirror_checked must refuse collapse={collapse}"
            );
            assert!(f.target.join("d/z/protected").is_file());
            if collapse {
                assert!(f.target.join("d/a-removable").is_file());
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn annealing1_target_only_special_socket_refused_by_mirror_and_update_but_preserved_by_scope() {
    use std::os::unix::net::UnixListener;

    // 1. `mirror` refuses target-only Unix socket and leaves it intact.
    let f = Fixture::new_socket("sm");
    let _sock = UnixListener::bind(f.target.join("special")).unwrap();
    let fail = mirror(&f.source, &f.target, CopyPolicy::Copy)
        .expect_err("target-only socket must fail closed in mirror");
    assert!(!fail.policy.satisfied);
    assert!(
        f.target.join("special").exists(),
        "refused target-only socket must remain untouched"
    );

    // 2. `update` also refuses unpruned, non-omitted target-only Unix socket.
    let f_upd = Fixture::new_socket("su");
    let _sock_upd = UnixListener::bind(f_upd.target.join("special")).unwrap();
    let fail_upd = update(&f_upd.source, &f_upd.target, CopyPolicy::Copy)
        .expect_err("target-only socket must fail closed in update");
    assert!(!fail_upd.policy.satisfied);
    assert!(f_upd.target.join("special").exists());

    // 3. `clear` with `Visit::PreserveTree` leaves preserved socket untouched while clearing siblings.
    let f_clr = Fixture::new_socket("sc");
    let _sock_clr = UnixListener::bind(f_clr.target.join("keep-sock")).unwrap();
    file(f_clr.target.join("drop.txt"), b"bye");
    let report = clear(
        &f_clr.target,
        |p: &Path| {
            if p == Path::new("keep-sock") {
                Visit::PreserveTree
            } else {
                Visit::Reconcile
            }
        },
        NoCheck,
    )
    .unwrap();
    assert!(report.policy.satisfied);
    assert!(f_clr.target.join("keep-sock").exists());
    assert!(!f_clr.target.join("drop.txt").exists());
}

#[cfg(unix)]
#[test]
fn d2_facade_reports_donor_path_on_unreadable_source_and_retired_disposition_on_real_nocow_clone() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::process::Command;

    use diff_dirs_transfer_sync::FailureDisposition;

    // 1. Unreadable donor (`chmod 000 S/a`): facade::mirror points to S/a (donor side),
    //    preserves T/a's original inode and bytes, and reports PreRetirement with 0 installs.
    if unsafe { libc::geteuid() } != 0 {
        let f = Fixture::new("d2-facade-unreadable-donor");
        file(f.source.join("a"), b"donor-new-bytes-longer");
        file(f.target.join("a"), b"target-original-bytes");
        let orig_ino = fs::symlink_metadata(f.target.join("a")).unwrap().ino();
        fs::set_permissions(f.source.join("a"), fs::Permissions::from_mode(0o000)).unwrap();

        let fail =
            mirror(&f.source, &f.target, CopyPolicy::Copy).expect_err("unreadable donor must fail");
        fs::set_permissions(f.source.join("a"), fs::Permissions::from_mode(0o644)).unwrap();

        assert_eq!(fail.primary.operation, "open_donor");
        assert_eq!(
            fail.primary.path,
            f.source.join("a"),
            "donor open failure MUST report donor path S/a, not target path T/a"
        );
        assert_eq!(fail.disposition(), Some(FailureDisposition::PreRetirement));
        assert_eq!(
            fail.side(),
            Some(diff_dirs_transfer_sync::FailureSide::Donor)
        );
        assert_eq!(
            fail.primary.io_error().map(std::io::Error::kind),
            Some(std::io::ErrorKind::PermissionDenied)
        );
        assert_eq!(fail.completed.files_copied, 0);
        assert_eq!(fail.completed.files_reflinked, 0);
        assert_eq!(
            fs::symlink_metadata(f.target.join("a")).unwrap().ino(),
            orig_ino
        );
        assert_eq!(
            fs::read(f.target.join("a")).unwrap(),
            b"target-original-bytes"
        );

        // 1b. mirror_checked donor refusal reports S/a; target refusal reports T/a.
        let f_chk = Fixture::new("d2-facade-checked-side");
        file(f_chk.source.join("a"), b"src-only");
        let fail_src = mirror_checked(
            &f_chk.source,
            &f_chk.target,
            CopyPolicy::Copy,
            |entry: Entry<'_>| {
                if entry.side == diff_dirs_tree_inspect::Side::Original && entry.name == "a" {
                    return Err("donor rejected".into());
                }
                Ok(())
            },
        )
        .expect_err("donor refusal must fail");
        assert_eq!(fail_src.primary.path, f_chk.source.join("a"));
        assert_eq!(
            fail_src.disposition(),
            Some(FailureDisposition::PreRetirement)
        );
        assert_eq!(
            fail_src.side(),
            Some(diff_dirs_transfer_sync::FailureSide::Donor)
        );
    }

    // 2. Real incompatible Btrfs `+C` clone under facade::mirror(..., ReflinkRequired):
    //    DirectReplace retires T/a before FICLONE EINVAL, reports target path T/a with
    //    FailureDisposition::RetiredUnfilled, 0 installs, and retains underlying io::Error.
    #[cfg(target_os = "linux")]
    {
        let f = Fixture::new("d2-facade-btrfs-nocow");
        let chattr_ok = Command::new("chattr")
            .arg("+C")
            .arg(&f.target)
            .status()
            .is_ok_and(|st| st.success());
        let donor_bytes = vec![0xA5u8; 32 * 1024];
        file(f.source.join("a"), &donor_bytes);
        if chattr_ok {
            let probe = f.target.join("probe.tmp");
            let probe_incompat = {
                let src_f = fs::File::open(f.source.join("a")).unwrap();
                let dst_f = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(&probe)
                    .unwrap();
                let is_err = rustix::fs::ioctl_ficlone(&dst_f, &src_f).is_err();
                drop(dst_f);
                let _ = fs::remove_file(&probe);
                is_err
            };
            if probe_incompat {
                file(f.target.join("a"), b"old-target-bytes");
                let fail = mirror(&f.source, &f.target, CopyPolicy::ReflinkRequired)
                    .expect_err("ReflinkRequired into +C target must fail");
                assert_eq!(fail.primary.operation, "reflink_file");
                assert_eq!(fail.primary.path, f.target.join("a"));
                assert_eq!(
                    fail.disposition(),
                    Some(FailureDisposition::RetiredUnfilled)
                );
                assert_eq!(
                    fail.side(),
                    Some(diff_dirs_transfer_sync::FailureSide::Target)
                );
                assert_eq!(fail.raw_os_error(), Some(libc::EINVAL));
                assert!(
                    fail.to_string()
                        .contains("old target retired, installation incomplete"),
                    "display must explain target retirement: {fail}"
                );
                let io_cause = fail
                    .primary
                    .cause
                    .source()
                    .and_then(|s| s.downcast_ref::<std::io::Error>())
                    .expect("EffectFailureCause::source must retain underlying io::Error");
                assert_eq!(io_cause.raw_os_error(), Some(libc::EINVAL));
                assert_eq!(fail.completed.files_reflinked, 0);
                assert_eq!(fail.completed.files_copied, 0);
                assert!(!f.target.join("a").exists());
            } else {
                eprintln!(
                    "SKIPPED: host filesystem/chattr does not exhibit Btrfs +C no-CoW FICLONE incompatibility"
                );
            }
        } else {
            eprintln!("SKIPPED: chattr +C unavailable on host filesystem");
        }
    }
}
