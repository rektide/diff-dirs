use std::fs::{self, Metadata, Permissions};
use std::io;
use std::path::Path;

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
    let c_from = CString::new(from.as_os_str().as_bytes())
        .map_err(|_| AtomicRenameError::Io(io::Error::new(io::ErrorKind::InvalidInput, "interior NUL in source path")))?;
    let c_to = CString::new(to.as_os_str().as_bytes())
        .map_err(|_| AtomicRenameError::Io(io::Error::new(io::ErrorKind::InvalidInput, "interior NUL in destination path")))?;
    // SAFETY: both pointers are NUL-terminated C strings valid for the duration of the syscall.
    let rc = unsafe { libc::renameatx_np(libc::AT_FDCWD, c_from.as_ptr(), libc::AT_FDCWD, c_to.as_ptr(), libc::RENAME_EXCL) };
    if rc == 0 {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EEXIST) => Err(AtomicRenameError::AlreadyExists(err)),
        Some(libc::ENOSYS | libc::EINVAL | libc::ENOTSUP | libc::EOPNOTSUPP) => Err(AtomicRenameError::Unsupported(err)),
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
    if metadata.expect("platform execution inputs checked").file_type().is_symlink_dir() {
        symlink_dir(link, to)
    } else {
        symlink_file(link, to)
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn symlink(_link: &Path, _to: &Path, _metadata: Option<&Metadata>) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "symlink creation unsupported on this platform"))
}

pub(crate) fn remove_leaf(path: &Path, kind: diff_dirs_tree_inspect::Kind, metadata: Option<&Metadata>) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if kind == diff_dirs_tree_inspect::Kind::Symlink && metadata.expect("platform execution inputs checked").file_type().is_symlink_dir() {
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
        assert!(matches!(err, AtomicRenameError::AlreadyExists(_)), "expected AlreadyExists, got {err:?}");
        assert!(src2.exists(), "failed noreplace rename must leave source intact");
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"from-stage");

        // Verify errno classification for unsupported kernel/filesystem codes.
        assert!(matches!(classify_linux_noreplace_errno(rustix::io::Errno::EXIST), AtomicRenameError::AlreadyExists(_)));
        assert!(matches!(classify_linux_noreplace_errno(rustix::io::Errno::NOSYS), AtomicRenameError::Unsupported(_)));
        assert!(matches!(classify_linux_noreplace_errno(rustix::io::Errno::INVAL), AtomicRenameError::Unsupported(_)));
        assert!(matches!(classify_linux_noreplace_errno(rustix::io::Errno::OPNOTSUPP), AtomicRenameError::Unsupported(_)));
        assert!(matches!(classify_linux_noreplace_errno(rustix::io::Errno::ACCESS), AtomicRenameError::Io(_)));
    }
}
