use std::fs::{self, Metadata, Permissions};
use std::io;
use std::path::Path;

use diff_dirs_tree_inspect::{XattrNamespace, XattrObservation, XattrSet, read_xattrs_nofollow};

/// Result of attempting to apply extended attributes to a destination path without following symlinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum XattrApplyOutcome {
    /// Extended attributes were applied (`set` updated/created, `removed` stale attributes deleted).
    Applied { set: usize, removed: usize },
    /// Destination filesystem or entry kind (e.g., Linux `user.*` on symlink) does not support xattrs.
    Unsupported,
}

/// Apply `desired` extended attributes within `ns` to `dst` without following symlinks.
///
/// - When `remove_stale` is `true`, reads existing xattrs on `dst` via `read_xattrs_nofollow`,
///   deletes stale attributes in `ns` not present in `desired`, and skips unchanged attributes.
/// - Maps `ENOTSUP` / `EOPNOTSUPP` (and Linux `EPERM` when setting/removing `user.*` on a
///   symlink) cleanly to `Ok(XattrApplyOutcome::Unsupported)`.
pub(crate) fn apply_xattrs_nofollow(
    dst: &Path,
    desired: &XattrSet,
    ns: XattrNamespace,
    remove_stale: bool,
) -> Result<XattrApplyOutcome, io::Error> {
    apply_xattrs_nofollow_impl(dst, desired, ns, remove_stale)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn apply_xattrs_nofollow_impl(
    dst: &Path,
    desired: &XattrSet,
    ns: XattrNamespace,
    remove_stale: bool,
) -> Result<XattrApplyOutcome, io::Error> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    if !remove_stale && desired.is_empty() {
        return Ok(XattrApplyOutcome::Applied { set: 0, removed: 0 });
    }

    let existing: Option<XattrSet> = if remove_stale {
        match read_xattrs_nofollow(dst, ns) {
            Ok(XattrObservation::Supported(set)) => Some(set),
            Ok(XattrObservation::Unsupported) => return Ok(XattrApplyOutcome::Unsupported),
            Err(err) => return Err(err.into_parts().2),
        }
    } else {
        None
    };

    let c_path = CString::new(dst.as_os_str().as_bytes()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "destination path contains interior NUL byte",
        )
    })?;

    let mut set_count = 0usize;
    let mut removed_count = 0usize;
    let mut name_buf: Vec<u8> = Vec::new();

    if let Some(existing_set) = &existing {
        for (name, _) in existing_set.iter() {
            if !XattrSet::matches_namespace(name, ns) || desired.get(name).is_some() {
                continue;
            }
            if name.contains(&0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "xattr name contains interior NUL byte",
                ));
            }
            name_buf.clear();
            name_buf.extend_from_slice(name);
            name_buf.push(0);
            let c_name = name_buf.as_ptr().cast::<libc::c_char>();
            #[cfg(target_os = "linux")]
            // SAFETY: `c_path` and `c_name` are valid NUL-terminated strings.
            let rc = unsafe { libc::lremovexattr(c_path.as_ptr(), c_name) };
            #[cfg(target_os = "macos")]
            // SAFETY: `c_path` and `c_name` are valid NUL-terminated strings.
            let rc = unsafe { libc::removexattr(c_path.as_ptr(), c_name, libc::XATTR_NOFOLLOW) };

            if rc == 0 {
                removed_count += 1;
            } else {
                let err = io::Error::last_os_error();
                if is_xattr_missing_errno(err.raw_os_error()) {
                    continue;
                }
                if is_xattr_apply_unsupported(dst, name, err.raw_os_error()) {
                    return Ok(XattrApplyOutcome::Unsupported);
                }
                return Err(err);
            }
        }
    }

    for (name, val) in desired.iter() {
        if !XattrSet::matches_namespace(name, ns) {
            continue;
        }
        if let Some(existing_set) = &existing
            && existing_set.get(name) == Some(val)
        {
            continue;
        }
        if name.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "xattr name contains interior NUL byte",
            ));
        }
        name_buf.clear();
        name_buf.extend_from_slice(name);
        name_buf.push(0);
        let c_name = name_buf.as_ptr().cast::<libc::c_char>();
        let val_ptr = if val.is_empty() {
            std::ptr::null()
        } else {
            val.as_ptr().cast::<libc::c_void>()
        };
        #[cfg(target_os = "linux")]
        // SAFETY: `c_path` and `c_name` are NUL-terminated and `val_ptr` is valid for `val.len()` bytes.
        let rc = unsafe { libc::lsetxattr(c_path.as_ptr(), c_name, val_ptr, val.len(), 0) };
        #[cfg(target_os = "macos")]
        // SAFETY: `c_path` and `c_name` are NUL-terminated and `val_ptr` is valid for `val.len()` bytes.
        let rc = unsafe {
            libc::setxattr(
                c_path.as_ptr(),
                c_name,
                val_ptr,
                val.len(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };

        if rc == 0 {
            set_count += 1;
        } else {
            let err = io::Error::last_os_error();
            if is_xattr_apply_unsupported(dst, name, err.raw_os_error()) {
                return Ok(XattrApplyOutcome::Unsupported);
            }
            return Err(err);
        }
    }

    Ok(XattrApplyOutcome::Applied {
        set: set_count,
        removed: removed_count,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn apply_xattrs_nofollow_impl(
    _dst: &Path,
    _desired: &XattrSet,
    _ns: XattrNamespace,
    _remove_stale: bool,
) -> Result<XattrApplyOutcome, io::Error> {
    Ok(XattrApplyOutcome::Unsupported)
}

#[cfg(target_os = "linux")]
#[inline]
fn is_xattr_missing_errno(raw: Option<i32>) -> bool {
    matches!(raw, Some(libc::ENODATA) | Some(libc::ENOENT))
}

#[cfg(target_os = "macos")]
#[inline]
fn is_xattr_missing_errno(raw: Option<i32>) -> bool {
    matches!(raw, Some(libc::ENOATTR) | Some(libc::ENOENT))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn is_xattr_apply_unsupported(dst: &Path, name: &[u8], raw: Option<i32>) -> bool {
    if raw == Some(libc::ENOTSUP) || raw == Some(libc::EOPNOTSUPP) {
        return true;
    }
    #[cfg(target_os = "linux")]
    if raw == Some(libc::EPERM)
        && name.starts_with(b"user.")
        && fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink())
    {
        return true;
    }
    let _ = (dst, name);
    false
}

/// Outcome of a verified non-overwriting atomic rename (`atomic_noreplace_rename`).
#[derive(Debug)]
pub(crate) enum AtomicRenameError {
    /// Destination already exists (`EEXIST`); pre-existing collider is preserved untouched.
    AlreadyExists(io::Error),
    /// Platform or filesystem lacks a verified no-replace atomic rename primitive
    /// (`ENOSYS`, `EINVAL`, `EOPNOTSUPP`, or unsupported OS). Never emulated via `exists()`.
    Unsupported(io::Error),
    /// Ordinary filesystem I/O error.
    Io(io::Error),
}

/// Returns `true` when this target OS provides a verified kernel no-replace atomic rename
/// primitive (Linux `renameat2(RENAME_NOREPLACE)` or macOS `renameatx_np(RENAME_EXCL)`).
#[inline]
pub(crate) const fn supports_atomic_noreplace_rename() -> bool {
    cfg!(any(target_os = "linux", target_os = "macos"))
}

/// Return the effective user ID on Unix.
#[cfg(target_os = "linux")]
#[inline]
pub(crate) fn effective_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Return the effective user ID on non-Linux Unix.
#[cfg(all(unix, not(target_os = "linux")))]
#[inline]
pub(crate) fn effective_uid() -> u32 {
    // SAFETY: `geteuid` is thread-safe and has no preconditions.
    unsafe { libc::geteuid() as u32 }
}

/// Atomically rename `from` to `to` ONLY if `to` does not already exist.
///
/// Uses a verified OS primitive:
/// - Linux: `renameat2(AT_FDCWD, from, AT_FDCWD, to, RENAME_NOREPLACE)` via `rustix`.
/// - macOS: `renameatx_np(AT_FDCWD, from, AT_FDCWD, to, RENAME_EXCL)` via `libc`.
/// - Elsewhere: returns `Err(AtomicRenameError::Unsupported)` — NEVER emulates via
///   `exists()` + overwriting `fs::rename`.
#[cfg(target_os = "linux")]
pub(crate) fn atomic_noreplace_rename(from: &Path, to: &Path) -> Result<(), AtomicRenameError> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(errno) => Err(classify_linux_noreplace_errno(errno)),
    }
}

#[cfg(target_os = "linux")]
fn classify_linux_noreplace_errno(errno: rustix::io::Errno) -> AtomicRenameError {
    use rustix::io::Errno;
    let err = io::Error::from(errno);
    match errno {
        Errno::EXIST => AtomicRenameError::AlreadyExists(err),
        Errno::NOSYS | Errno::INVAL | Errno::OPNOTSUPP => AtomicRenameError::Unsupported(err),
        _ => AtomicRenameError::Io(err),
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn atomic_noreplace_rename(from: &Path, to: &Path) -> Result<(), AtomicRenameError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_from = CString::new(from.as_os_str().as_bytes()).map_err(|_| {
        AtomicRenameError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "interior NUL in source path",
        ))
    })?;
    let c_to = CString::new(to.as_os_str().as_bytes()).map_err(|_| {
        AtomicRenameError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "interior NUL in destination path",
        ))
    })?;
    // SAFETY: both pointers are NUL-terminated C strings valid for the duration of the syscall.
    let rc = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            c_from.as_ptr(),
            libc::AT_FDCWD,
            c_to.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EEXIST) => Err(AtomicRenameError::AlreadyExists(err)),
        Some(libc::ENOSYS | libc::EINVAL | libc::ENOTSUP | libc::EOPNOTSUPP) => {
            Err(AtomicRenameError::Unsupported(err))
        }
        _ => Err(AtomicRenameError::Io(err)),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn atomic_noreplace_rename(_from: &Path, _to: &Path) -> Result<(), AtomicRenameError> {
    Err(AtomicRenameError::Unsupported(io::Error::new(
        io::ErrorKind::Unsupported,
        "verified atomic no-replace rename is unsupported on this platform",
    )))
}

#[cfg(unix)]
pub(crate) fn writable(mut permissions: Permissions, directory: bool) -> Permissions {
    use std::os::unix::fs::PermissionsExt;
    permissions.set_mode(permissions.mode() | if directory { 0o700 } else { 0o600 });
    permissions
}

#[cfg(not(unix))]
pub(crate) fn writable(mut permissions: Permissions, _directory: bool) -> Permissions {
    permissions.set_readonly(false);
    permissions
}

pub(crate) fn same_permissions(a: &Permissions, b: &Permissions) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        a.mode() == b.mode()
    }
    #[cfg(not(unix))]
    {
        a.readonly() == b.readonly()
    }
}

#[cfg(unix)]
pub(crate) fn symlink(link: &Path, to: &Path, _metadata: Option<&Metadata>) -> io::Result<()> {
    std::os::unix::fs::symlink(link, to)
}

#[cfg(windows)]
pub(crate) fn symlink(link: &Path, to: &Path, metadata: Option<&Metadata>) -> io::Result<()> {
    use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
    if metadata
        .expect("platform execution inputs checked")
        .file_type()
        .is_symlink_dir()
    {
        symlink_dir(link, to)
    } else {
        symlink_file(link, to)
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn symlink(_link: &Path, _to: &Path, _metadata: Option<&Metadata>) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symlink creation unsupported on this platform",
    ))
}

pub(crate) fn remove_leaf(
    path: &Path,
    kind: diff_dirs_tree_inspect::Kind,
    metadata: Option<&Metadata>,
) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if kind == diff_dirs_tree_inspect::Kind::Symlink
            && metadata
                .expect("platform execution inputs checked")
                .file_type()
                .is_symlink_dir()
        {
            return fs::remove_dir(path);
        }
    }
    let _ = (kind, metadata);
    // Never chmod a leaf to make this succeed: it may have hardlink aliases.
    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_atomic_noreplace_rename_moves_and_preserves_collider() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("stage");
        let dst = dir.path().join("final");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("a.txt"), b"from-stage").unwrap();

        atomic_noreplace_rename(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"from-stage");

        // Second rename into existing `dst` MUST return AlreadyExists and preserve `dst`!
        let src2 = dir.path().join("stage2");
        fs::create_dir(&src2).unwrap();
        fs::write(src2.join("a.txt"), b"from-stage-2").unwrap();
        let err = atomic_noreplace_rename(&src2, &dst).unwrap_err();
        assert!(
            matches!(err, AtomicRenameError::AlreadyExists(_)),
            "expected AlreadyExists, got {err:?}"
        );
        assert!(
            src2.exists(),
            "failed noreplace rename must leave source intact"
        );
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"from-stage");

        // Verify errno classification for unsupported kernel/filesystem codes.
        assert!(matches!(
            classify_linux_noreplace_errno(rustix::io::Errno::EXIST),
            AtomicRenameError::AlreadyExists(_)
        ));
        assert!(matches!(
            classify_linux_noreplace_errno(rustix::io::Errno::NOSYS),
            AtomicRenameError::Unsupported(_)
        ));
        assert!(matches!(
            classify_linux_noreplace_errno(rustix::io::Errno::INVAL),
            AtomicRenameError::Unsupported(_)
        ));
        assert!(matches!(
            classify_linux_noreplace_errno(rustix::io::Errno::OPNOTSUPP),
            AtomicRenameError::Unsupported(_)
        ));
        assert!(matches!(
            classify_linux_noreplace_errno(rustix::io::Errno::ACCESS),
            AtomicRenameError::Io(_)
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_apply_xattrs_nofollow_updates_removes_stale_and_handles_symlink_eperm() {
        use std::os::unix::fs::symlink;
        use std::path::PathBuf;

        let base =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/platform-xattr-test");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(fs::canonicalize(&base).unwrap()).unwrap();

        let file = dir.path().join("f.txt");
        fs::write(&file, b"hello").unwrap();

        // 1. Apply initial xattrs (remove_stale = false)
        let init = XattrSet::new([
            (b"user.keep".as_slice(), b"v1".as_slice()),
            (b"user.change".as_slice(), b"old".as_slice()),
            (b"user.stale".as_slice(), b"drop-me".as_slice()),
        ]);
        let out = apply_xattrs_nofollow(&file, &init, XattrNamespace::UserOnly, false).unwrap();
        assert_eq!(out, XattrApplyOutcome::Applied { set: 3, removed: 0 });

        // 2. Conform xattrs (remove_stale = true): skips unchanged `user.keep`, updates `user.change`,
        //    adds `user.new`, removes `user.stale`.
        let desired = XattrSet::new([
            (b"user.keep".as_slice(), b"v1".as_slice()),
            (b"user.change".as_slice(), b"new".as_slice()),
            (b"user.new".as_slice(), b"added".as_slice()),
        ]);
        let out2 = apply_xattrs_nofollow(&file, &desired, XattrNamespace::UserOnly, true).unwrap();
        assert_eq!(out2, XattrApplyOutcome::Applied { set: 2, removed: 1 });
        assert_eq!(
            read_xattrs_nofollow(&file, XattrNamespace::UserOnly).unwrap(),
            XattrObservation::Supported(desired.clone())
        );

        // 3. Re-applying identical set with remove_stale = true performs 0 writes & 0 removals.
        let out3 = apply_xattrs_nofollow(&file, &desired, XattrNamespace::UserOnly, true).unwrap();
        assert_eq!(out3, XattrApplyOutcome::Applied { set: 0, removed: 0 });

        // 4. Symlink: applying non-empty `user.*` xattrs maps Linux EPERM on symlink to Unsupported
        //    WITHOUT touching the referent's xattrs!
        let link = dir.path().join("sym");
        symlink(&file, &link).unwrap();
        let sym_xattrs = XattrSet::new([(b"user.from_sym".as_slice(), b"nope".as_slice())]);
        let sym_out =
            apply_xattrs_nofollow(&link, &sym_xattrs, XattrNamespace::UserOnly, false).unwrap();
        assert_eq!(sym_out, XattrApplyOutcome::Unsupported);
        assert_eq!(
            read_xattrs_nofollow(&file, XattrNamespace::UserOnly).unwrap(),
            XattrObservation::Supported(desired),
            "symlink apply_xattrs_nofollow must NEVER modify referent's xattrs"
        );
    }
}
