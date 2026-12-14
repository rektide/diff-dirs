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
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../.test-agent/facade-{name}"));
        fs::create_dir_all(&scratch).unwrap();
        let temp = tempfile::tempdir_in(fs::canonicalize(&scratch).unwrap()).unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        Self { _temp: temp, source, target }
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
        assert_eq!(fs::metadata(f.target.join("a.txt")).unwrap().ino(), before_ino);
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
    assert_eq!(fs::read_link(f.target.join("file_to_link")).unwrap(), Path::new("../dangling-target"));
    assert_eq!(fs::read(f.target.join("link_to_file")).unwrap(), b"new-file");
    assert_eq!(fs::read(f.target.join("file_to_dir/child")).unwrap(), b"expanded");
    assert_eq!(fs::read(f.target.join("link_to_dir/child")).unwrap(), b"expanded-link");
    assert_eq!(fs::read(f.target.join("dir_to_file")).unwrap(), b"collapsed");
    assert_eq!(fs::read_link(f.target.join("dir_to_link")).unwrap(), Path::new("collapsed-link"));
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
    let src_mtime = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::new(1_700_000_123, 456_789_000);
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
    assert_eq!(fs::read(f.target.join("ro/file")).unwrap(), b"new-content-longer");
    assert_eq!(fs::read(&alias).unwrap(), b"old");
    assert_eq!(fs::metadata(&alias).unwrap().ino(), alias_ino);
    assert_ne!(fs::metadata(f.target.join("ro/file")).unwrap().ino(), alias_ino);
    assert_eq!(fs::metadata(f.target.join("ro/file")).unwrap().permissions().mode() & 0o777, 0o640);
    assert_eq!(fs::metadata(f.target.join("ro/file")).unwrap().modified().unwrap(), src_mtime);
    assert_eq!(fs::metadata(f.target.join("ro")).unwrap().permissions().mode() & 0o777, 0o555);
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
    assert_eq!(fs::read(f.target.join("extra_dir/leaf.txt")).unwrap(), b"keep-extra-dir");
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
    assert_eq!(fs::read(f2.target.join("pkg")).unwrap(), b"old-leaf-must-survive");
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
    assert_eq!(fs::read(f.target.join("mixed/local/keep.txt")).unwrap(), b"keep");
    assert_eq!(fs::read(f.target.join("local/keep2.txt")).unwrap(), b"keep2");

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
    assert!(seed_leaves(&f.source, &f.target, ["listed/deep/file"], CopyPolicy::Copy, NoCheck).is_err());
    // Missing donor refuses.
    assert!(seed_leaves(&f.source, &f.target, ["missing"], CopyPolicy::Copy, NoCheck).is_err());
    // Directory as leaf refuses.
    assert!(seed_leaves(&f.source, &f.target, ["listed"], CopyPolicy::Copy, NoCheck).is_err());
    // Invalid parent-escape path refuses.
    assert!(seed_leaves(&f.source, &f.target, ["../escape"], CopyPolicy::Copy, NoCheck).is_err());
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
                file(f.source.join(format!("dir_{d}/file_{i}.txt")), format!("d{d}-f{i}").as_bytes());
            }
        }
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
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
    assert_eq!(fs::metadata(target.join("sub")).unwrap().permissions().mode() & 0o777, 0o751);
    assert_eq!(fs::metadata(target.join("sub/file")).unwrap().permissions().mode() & 0o777, 0o640);
}
