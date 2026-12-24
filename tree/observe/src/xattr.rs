//! Opt-in, strict no-follow extended attribute (`xattr`) observation.
//!
//! Never called on the default path when extended attributes are not demanded.

use std::path::Path;

use crate::Error;

/// Namespace scope for extended attribute observation and synchronization.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum XattrNamespace {
    /// Ordinary user-namespace attributes only (`user.*` on Linux; non-system
    /// attributes on other Unix platforms).
    #[default]
    UserOnly,
    /// All extended attribute namespaces returned by the operating system.
    All,
}

type XattrEntry = (Box<[u8]>, Box<[u8]>);

/// Canonical, lexicographically sorted immutable set of raw `(name, value)` extended attributes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XattrSet(Box<[XattrEntry]>);

impl XattrSet {
    /// Construct a sorted `XattrSet` from an iterator of `(name, value)` byte pairs.
    ///
    /// Entries are sorted lexicographically by raw attribute name bytes. If duplicate
    /// names are supplied, the last value for that name is retained.
    pub fn new<K, V>(entries: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: Into<Box<[u8]>>,
        V: Into<Box<[u8]>>,
    {
        let mut items: Vec<XattrEntry> = entries
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        if items.is_empty() {
            return Self::empty();
        }
        // Stable sort preserves insertion order among duplicates so the last one wins.
        items.sort_by(|(a, _), (b, _)| a.as_ref().cmp(b.as_ref()));
        let mut deduped: Vec<XattrEntry> = Vec::with_capacity(items.len());
        for (k, v) in items {
            if let Some(last) = deduped.last_mut()
                && last.0.as_ref() == k.as_ref()
            {
                last.1 = v;
                continue;
            }
            deduped.push((k, v));
        }
        Self(deduped.into_boxed_slice())
    }

    /// Construct an empty `XattrSet` without allocating.
    pub fn empty() -> Self {
        Self(Box::new([]))
    }

    /// Returns `true` if the set contains zero attributes.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of attributes in the set.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Look up an attribute's raw value bytes by exact raw attribute name bytes.
    pub fn get(&self, name: &[u8]) -> Option<&[u8]> {
        self.0
            .binary_search_by(|(k, _)| k.as_ref().cmp(name))
            .ok()
            .map(|idx| self.0[idx].1.as_ref())
    }

    /// Iterate over `(name, value)` byte slices in lexicographic name order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&[u8], &[u8])> + '_ {
        self.0.iter().map(|(k, v)| (k.as_ref(), v.as_ref()))
    }

    /// Returns `true` if raw attribute `name` belongs to `ns` on the current platform.
    pub fn matches_namespace(name: &[u8], ns: XattrNamespace) -> bool {
        matches_namespace(name, ns)
    }

    /// Return a new `XattrSet` retaining only entries matching `ns`.
    pub fn filter_namespace(&self, ns: XattrNamespace) -> Self {
        if ns == XattrNamespace::All || self.0.is_empty() {
            return self.clone();
        }
        let filtered: Vec<XattrEntry> = self
            .0
            .iter()
            .filter(|(k, _)| matches_namespace(k, ns))
            .cloned()
            .collect();
        if filtered.is_empty() {
            Self::empty()
        } else {
            Self(filtered.into_boxed_slice())
        }
    }

    /// Returns `true` if every attribute in this set already matches `ns`.
    pub fn all_match_namespace(&self, ns: XattrNamespace) -> bool {
        ns == XattrNamespace::All || self.0.iter().all(|(k, _)| matches_namespace(k, ns))
    }
}

/// Returns `true` if raw extended attribute `name` belongs to `ns`.
pub fn matches_namespace(name: &[u8], ns: XattrNamespace) -> bool {
    match ns {
        XattrNamespace::All => true,
        XattrNamespace::UserOnly => {
            #[cfg(target_os = "linux")]
            {
                name.starts_with(b"user.")
            }
            #[cfg(not(target_os = "linux"))]
            {
                !name.starts_with(b"system.")
                    && !name.starts_with(b"security.")
                    && !name.starts_with(b"trusted.")
                    && !name.starts_with(b"com.apple.system.")
            }
        }
    }
}

/// Physical observation result for extended attributes on one filesystem entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XattrObservation {
    /// Filesystem and platform support extended attributes; carries the observed set.
    Supported(XattrSet),
    /// Filesystem (`ENOTSUP` / `EOPNOTSUPP`) or platform does not support extended attributes.
    Unsupported,
}

impl XattrObservation {
    /// Borrow the observed [`XattrSet`] when supported.
    pub fn as_set(&self) -> Option<&XattrSet> {
        match self {
            Self::Supported(set) => Some(set),
            Self::Unsupported => None,
        }
    }

    /// Returns `true` when extended attributes are supported on this entry.
    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported(_))
    }

    /// Project this observation down to `ns` without performing any I/O.
    pub fn filter_namespace(&self, ns: XattrNamespace) -> Self {
        match self {
            Self::Supported(set) => Self::Supported(set.filter_namespace(ns)),
            Self::Unsupported => Self::Unsupported,
        }
    }
}

/// Read extended attributes on `path` without following its final symlink.
///
/// Maps `ENOTSUP` / `EOPNOTSUPP` (and unsupported platforms) cleanly to
/// `Ok(XattrObservation::Unsupported)`. Retries `ERANGE` up to 4 times on
/// concurrent list/value growth and ignores individual attributes removed
/// concurrently (`ENODATA` / `ENOATTR` / `ENOENT`).
pub fn read_xattrs_nofollow(path: &Path, ns: XattrNamespace) -> Result<XattrObservation, Error> {
    read_xattrs_nofollow_impl(path, ns)
}

#[cfg(target_os = "linux")]
fn read_xattrs_nofollow_impl(path: &Path, ns: XattrNamespace) -> Result<XattrObservation, Error> {
    use std::ffi::CString;
    use std::io;
    use std::os::unix::ffi::OsStrExt;

    const MAX_ERANGE_RETRIES: usize = 4;

    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        Error::io(
            path.to_path_buf(),
            "list xattrs",
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "path contains interior NUL byte",
            ),
        )
    })?;

    // Step 1: query and read the NUL-delimited attribute name list with `llistxattr`.
    let mut size = {
        // SAFETY: `c_path` is a valid NUL-terminated path; null buffer with size 0 queries length.
        let rc = unsafe { libc::llistxattr(c_path.as_ptr(), std::ptr::null_mut(), 0) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if is_xattr_unsupported_errno(err.raw_os_error()) {
                return Ok(XattrObservation::Unsupported);
            }
            return Err(Error::io(path.to_path_buf(), "list xattrs", err));
        }
        if rc == 0 {
            return Ok(XattrObservation::Supported(XattrSet::empty()));
        }
        rc as usize
    };

    let mut list_buf = vec![0u8; size];
    let mut retries = 0usize;
    loop {
        // SAFETY: `c_path` is NUL-terminated and `list_buf` has `size` writable bytes.
        let rc = unsafe {
            libc::llistxattr(
                c_path.as_ptr(),
                list_buf.as_mut_ptr().cast(),
                list_buf.len(),
            )
        };
        if rc >= 0 {
            list_buf.truncate(rc as usize);
            break;
        }
        let err = io::Error::last_os_error();
        if is_xattr_unsupported_errno(err.raw_os_error()) {
            return Ok(XattrObservation::Unsupported);
        }
        if err.raw_os_error() == Some(libc::ERANGE) && retries < MAX_ERANGE_RETRIES {
            retries += 1;
            // SAFETY: re-query current list length before retrying.
            let next = unsafe { libc::llistxattr(c_path.as_ptr(), std::ptr::null_mut(), 0) };
            if next < 0 {
                let err2 = io::Error::last_os_error();
                if is_xattr_unsupported_errno(err2.raw_os_error()) {
                    return Ok(XattrObservation::Unsupported);
                }
                return Err(Error::io(path.to_path_buf(), "list xattrs", err2));
            }
            if next == 0 {
                return Ok(XattrObservation::Supported(XattrSet::empty()));
            }
            size = (next as usize).max(size.saturating_mul(2));
            list_buf.resize(size, 0);
            continue;
        }
        return Err(Error::io(path.to_path_buf(), "list xattrs", err));
    }

    if list_buf.is_empty() {
        return Ok(XattrObservation::Supported(XattrSet::empty()));
    }

    // Step 2: filter by requested namespace and read each value via `lgetxattr`.
    let mut entries: Vec<XattrEntry> = Vec::new();
    let mut name_buf: Vec<u8> = Vec::new();

    for raw_name in list_buf.split(|&b| b == 0) {
        if raw_name.is_empty() || !matches_namespace(raw_name, ns) {
            continue;
        }
        name_buf.clear();
        name_buf.extend_from_slice(raw_name);
        name_buf.push(0);
        let c_name = name_buf.as_ptr().cast::<libc::c_char>();

        // SAFETY: both `c_path` and `c_name` are NUL-terminated; null buffer with size 0 queries length.
        let init_len = unsafe { libc::lgetxattr(c_path.as_ptr(), c_name, std::ptr::null_mut(), 0) };
        if init_len < 0 {
            let err = io::Error::last_os_error();
            if is_xattr_missing_errno(err.raw_os_error()) {
                continue;
            }
            if is_xattr_unsupported_errno(err.raw_os_error()) {
                return Ok(XattrObservation::Unsupported);
            }
            return Err(Error::io(path.to_path_buf(), "get xattr", err));
        }
        if init_len == 0 {
            entries.push((raw_name.into(), Box::new([])));
            continue;
        }

        let mut val_size = init_len as usize;
        let mut val_retries = 0usize;
        let mut val_buf = vec![0u8; val_size];
        loop {
            // SAFETY: `c_path` and `c_name` are NUL-terminated and `val_buf` has `val_size` writable bytes.
            let n = unsafe {
                libc::lgetxattr(
                    c_path.as_ptr(),
                    c_name,
                    val_buf.as_mut_ptr().cast(),
                    val_buf.len(),
                )
            };
            if n >= 0 {
                val_buf.truncate(n as usize);
                entries.push((raw_name.into(), val_buf.into_boxed_slice()));
                break;
            }
            let err = io::Error::last_os_error();
            if is_xattr_missing_errno(err.raw_os_error()) {
                break;
            }
            if is_xattr_unsupported_errno(err.raw_os_error()) {
                return Ok(XattrObservation::Unsupported);
            }
            if err.raw_os_error() == Some(libc::ERANGE) && val_retries < MAX_ERANGE_RETRIES {
                val_retries += 1;
                // SAFETY: re-query current value length.
                let next =
                    unsafe { libc::lgetxattr(c_path.as_ptr(), c_name, std::ptr::null_mut(), 0) };
                if next < 0 {
                    let err2 = io::Error::last_os_error();
                    if is_xattr_missing_errno(err2.raw_os_error()) {
                        break;
                    }
                    if is_xattr_unsupported_errno(err2.raw_os_error()) {
                        return Ok(XattrObservation::Unsupported);
                    }
                    return Err(Error::io(path.to_path_buf(), "get xattr", err2));
                }
                if next == 0 {
                    entries.push((raw_name.into(), Box::new([])));
                    break;
                }
                val_size = (next as usize).max(val_size.saturating_mul(2));
                val_buf.resize(val_size, 0);
                continue;
            }
            return Err(Error::io(path.to_path_buf(), "get xattr", err));
        }
    }

    Ok(XattrObservation::Supported(XattrSet::new(entries)))
}

#[cfg(target_os = "macos")]
fn read_xattrs_nofollow_impl(path: &Path, ns: XattrNamespace) -> Result<XattrObservation, Error> {
    use std::ffi::CString;
    use std::io;
    use std::os::unix::ffi::OsStrExt;

    const MAX_ERANGE_RETRIES: usize = 4;

    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        Error::io(
            path.to_path_buf(),
            "list xattrs",
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "path contains interior NUL byte",
            ),
        )
    })?;

    let mut size = {
        // SAFETY: `c_path` is a valid NUL-terminated path; null buffer with size 0 queries length.
        let rc = unsafe {
            libc::listxattr(
                c_path.as_ptr(),
                std::ptr::null_mut(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if is_xattr_unsupported_errno(err.raw_os_error()) {
                return Ok(XattrObservation::Unsupported);
            }
            return Err(Error::io(path.to_path_buf(), "list xattrs", err));
        }
        if rc == 0 {
            return Ok(XattrObservation::Supported(XattrSet::empty()));
        }
        rc as usize
    };

    let mut list_buf = vec![0u8; size];
    let mut retries = 0usize;
    loop {
        // SAFETY: `c_path` is NUL-terminated and `list_buf` has `size` writable bytes.
        let rc = unsafe {
            libc::listxattr(
                c_path.as_ptr(),
                list_buf.as_mut_ptr().cast(),
                list_buf.len(),
                libc::XATTR_NOFOLLOW,
            )
        };
        if rc >= 0 {
            list_buf.truncate(rc as usize);
            break;
        }
        let err = io::Error::last_os_error();
        if is_xattr_unsupported_errno(err.raw_os_error()) {
            return Ok(XattrObservation::Unsupported);
        }
        if err.raw_os_error() == Some(libc::ERANGE) && retries < MAX_ERANGE_RETRIES {
            retries += 1;
            // SAFETY: re-query current list length.
            let next = unsafe {
                libc::listxattr(
                    c_path.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    libc::XATTR_NOFOLLOW,
                )
            };
            if next < 0 {
                let err2 = io::Error::last_os_error();
                if is_xattr_unsupported_errno(err2.raw_os_error()) {
                    return Ok(XattrObservation::Unsupported);
                }
                return Err(Error::io(path.to_path_buf(), "list xattrs", err2));
            }
            if next == 0 {
                return Ok(XattrObservation::Supported(XattrSet::empty()));
            }
            size = (next as usize).max(size.saturating_mul(2));
            list_buf.resize(size, 0);
            continue;
        }
        return Err(Error::io(path.to_path_buf(), "list xattrs", err));
    }

    if list_buf.is_empty() {
        return Ok(XattrObservation::Supported(XattrSet::empty()));
    }

    let mut entries: Vec<XattrEntry> = Vec::new();
    let mut name_buf: Vec<u8> = Vec::new();

    for raw_name in list_buf.split(|&b| b == 0) {
        if raw_name.is_empty() || !matches_namespace(raw_name, ns) {
            continue;
        }
        name_buf.clear();
        name_buf.extend_from_slice(raw_name);
        name_buf.push(0);
        let c_name = name_buf.as_ptr().cast::<libc::c_char>();

        // SAFETY: `c_path` and `c_name` are NUL-terminated; null buffer with size 0 queries length.
        let init_len = unsafe {
            libc::getxattr(
                c_path.as_ptr(),
                c_name,
                std::ptr::null_mut(),
                0,
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        if init_len < 0 {
            let err = io::Error::last_os_error();
            if is_xattr_missing_errno(err.raw_os_error()) {
                continue;
            }
            if is_xattr_unsupported_errno(err.raw_os_error()) {
                return Ok(XattrObservation::Unsupported);
            }
            return Err(Error::io(path.to_path_buf(), "get xattr", err));
        }
        if init_len == 0 {
            entries.push((raw_name.into(), Box::new([])));
            continue;
        }

        let mut val_size = init_len as usize;
        let mut val_retries = 0usize;
        let mut val_buf = vec![0u8; val_size];
        loop {
            // SAFETY: `c_path` and `c_name` are NUL-terminated and `val_buf` has `val_size` writable bytes.
            let n = unsafe {
                libc::getxattr(
                    c_path.as_ptr(),
                    c_name,
                    val_buf.as_mut_ptr().cast(),
                    val_buf.len(),
                    0,
                    libc::XATTR_NOFOLLOW,
                )
            };
            if n >= 0 {
                val_buf.truncate(n as usize);
                entries.push((raw_name.into(), val_buf.into_boxed_slice()));
                break;
            }
            let err = io::Error::last_os_error();
            if is_xattr_missing_errno(err.raw_os_error()) {
                break;
            }
            if is_xattr_unsupported_errno(err.raw_os_error()) {
                return Ok(XattrObservation::Unsupported);
            }
            if err.raw_os_error() == Some(libc::ERANGE) && val_retries < MAX_ERANGE_RETRIES {
                val_retries += 1;
                // SAFETY: re-query current value length.
                let next = unsafe {
                    libc::getxattr(
                        c_path.as_ptr(),
                        c_name,
                        std::ptr::null_mut(),
                        0,
                        0,
                        libc::XATTR_NOFOLLOW,
                    )
                };
                if next < 0 {
                    let err2 = io::Error::last_os_error();
                    if is_xattr_missing_errno(err2.raw_os_error()) {
                        break;
                    }
                    if is_xattr_unsupported_errno(err2.raw_os_error()) {
                        return Ok(XattrObservation::Unsupported);
                    }
                    return Err(Error::io(path.to_path_buf(), "get xattr", err2));
                }
                if next == 0 {
                    entries.push((raw_name.into(), Box::new([])));
                    break;
                }
                val_size = (next as usize).max(val_size.saturating_mul(2));
                val_buf.resize(val_size, 0);
                continue;
            }
            return Err(Error::io(path.to_path_buf(), "get xattr", err));
        }
    }

    Ok(XattrObservation::Supported(XattrSet::new(entries)))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read_xattrs_nofollow_impl(_path: &Path, _ns: XattrNamespace) -> Result<XattrObservation, Error> {
    Ok(XattrObservation::Unsupported)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[inline]
fn is_xattr_unsupported_errno(raw: Option<i32>) -> bool {
    raw == Some(libc::ENOTSUP) || raw == Some(libc::EOPNOTSUPP)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xattr_set_sorts_deduplicates_and_filters_namespaces() {
        let set = XattrSet::new([
            (b"user.z".as_slice(), b"last".as_slice()),
            (b"user.a".as_slice(), b"first".as_slice()),
            (b"security.selinux".as_slice(), b"ctx".as_slice()),
            (b"user.a".as_slice(), b"updated".as_slice()),
            (b"user.empty".as_slice(), b"".as_slice()),
        ]);

        assert_eq!(set.len(), 4);
        assert!(!set.is_empty());
        assert_eq!(set.get(b"user.a"), Some(b"updated".as_slice()));
        assert_eq!(set.get(b"user.z"), Some(b"last".as_slice()));
        assert_eq!(set.get(b"user.empty"), Some(b"".as_slice()));
        assert_eq!(set.get(b"user.missing"), None);

        let keys: Vec<&[u8]> = set.iter().map(|(k, _)| k).collect();
        assert_eq!(
            keys,
            vec![
                b"security.selinux".as_slice(),
                b"user.a".as_slice(),
                b"user.empty".as_slice(),
                b"user.z".as_slice(),
            ]
        );

        assert!(XattrSet::matches_namespace(
            b"user.a",
            XattrNamespace::UserOnly
        ));
        assert!(!XattrSet::matches_namespace(
            b"security.selinux",
            XattrNamespace::UserOnly
        ));
        assert!(XattrSet::matches_namespace(
            b"security.selinux",
            XattrNamespace::All
        ));

        let user_only = set.filter_namespace(XattrNamespace::UserOnly);
        assert_eq!(user_only.len(), 3);
        assert_eq!(user_only.get(b"security.selinux"), None);
        assert_eq!(user_only.get(b"user.a"), Some(b"updated".as_slice()));
        assert!(user_only.all_match_namespace(XattrNamespace::UserOnly));
        assert!(!set.all_match_namespace(XattrNamespace::UserOnly));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_live_btrfs_xattr_read_and_symlink_nofollow() {
        use std::ffi::CString;
        use std::fs;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;
        use std::path::PathBuf;

        // Use a repo-local directory (Btrfs) rather than /tmp (tmpfs often lacks user.* xattrs).
        let base =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/xattr-observe-test");
        fs::create_dir_all(&base).unwrap();
        let unique = base.join(format!("run-{}", std::process::id()));
        if unique.exists() {
            let _ = fs::remove_dir_all(&unique);
        }
        fs::create_dir_all(&unique).unwrap();

        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Cleanup(unique.clone());

        let set_xattr = |path: &Path, name: &[u8], val: &[u8]| {
            let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
            let c_name = CString::new(name).unwrap();
            // SAFETY: valid NUL-terminated path & name, valid value pointer & length.
            let rc = unsafe {
                libc::lsetxattr(
                    c_path.as_ptr(),
                    c_name.as_ptr(),
                    val.as_ptr().cast(),
                    val.len(),
                    0,
                )
            };
            assert_eq!(
                rc,
                0,
                "lsetxattr({path:?}, {:?}) failed on repo Btrfs: {}",
                String::from_utf8_lossy(name),
                std::io::Error::last_os_error()
            );
        };

        let file_path = unique.join("regular.txt");
        fs::write(&file_path, b"hello").unwrap();
        set_xattr(&file_path, b"user.mime", b"text/plain");
        set_xattr(&file_path, b"user.alpha", b"1");
        set_xattr(&file_path, b"user.empty", b"");

        let dir_path = unique.join("subdir");
        fs::create_dir(&dir_path).unwrap();
        set_xattr(&dir_path, b"user.dir_tag", b"tagged");

        let ref_file = unique.join("referent.txt");
        fs::write(&ref_file, b"secret").unwrap();
        set_xattr(&ref_file, b"user.ref", b"do-not-follow");

        let link_path = unique.join("symlink_to_ref");
        symlink(&ref_file, &link_path).unwrap();

        // Regular file read
        let file_obs = read_xattrs_nofollow(&file_path, XattrNamespace::UserOnly).unwrap();
        let file_set = file_obs.as_set().expect("Btrfs must support user.* xattrs");
        assert_eq!(file_set.len(), 3);
        assert_eq!(file_set.get(b"user.alpha"), Some(b"1".as_slice()));
        assert_eq!(file_set.get(b"user.empty"), Some(b"".as_slice()));
        assert_eq!(file_set.get(b"user.mime"), Some(b"text/plain".as_slice()));
        let ordered: Vec<&[u8]> = file_set.iter().map(|(k, _)| k).collect();
        assert_eq!(
            ordered,
            vec![
                b"user.alpha".as_slice(),
                b"user.empty".as_slice(),
                b"user.mime".as_slice()
            ]
        );

        // Directory read
        let dir_obs = read_xattrs_nofollow(&dir_path, XattrNamespace::UserOnly).unwrap();
        let dir_set = dir_obs
            .as_set()
            .expect("Btrfs dir must support user.* xattrs");
        assert_eq!(dir_set.len(), 1);
        assert_eq!(dir_set.get(b"user.dir_tag"), Some(b"tagged".as_slice()));

        // Strict no-follow symlink read MUST NOT return referent's `user.ref`!
        let link_obs = read_xattrs_nofollow(&link_path, XattrNamespace::UserOnly).unwrap();
        let link_set = link_obs
            .as_set()
            .expect("llistxattr on symlink should return empty Supported set");
        assert!(
            link_set.get(b"user.ref").is_none(),
            "read_xattrs_nofollow followed symlink and returned referent's user.ref!"
        );
        assert!(link_set.is_empty());

        // Plain file with no xattrs returns Supported(empty)
        let plain = unique.join("plain.txt");
        fs::write(&plain, b"plain").unwrap();
        let plain_obs = read_xattrs_nofollow(&plain, XattrNamespace::UserOnly).unwrap();
        assert_eq!(plain_obs, XattrObservation::Supported(XattrSet::empty()));
    }
}
