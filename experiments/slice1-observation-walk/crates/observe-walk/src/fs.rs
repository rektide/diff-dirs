use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Which physical side of a comparison is being observed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Donor,
    Target(usize),
}

/// Physical entry kind observed without following symlinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    Other,
}

impl Kind {
    pub fn from_file_type(ft: fs::FileType) -> Self {
        if ft.is_dir() {
            Self::Directory
        } else if ft.is_file() {
            Self::File
        } else if ft.is_symlink() {
            Self::Symlink
        } else {
            Self::Other
        }
    }
}

/// Lightweight early hints available from directory enumeration (`d_type` / `d_ino`)
/// without an extra `lstat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EarlyHints {
    pub kind: Option<Kind>,
    pub ino: Option<u64>,
}

/// Extracted file/directory attributes needed for observation and comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMeta {
    pub kind: Kind,
    pub len: u64,
    pub mode: u32,
    pub mtime: Option<SystemTime>,
    pub dev: u64,
    pub ino: u64,
}

impl FileMeta {
    pub fn from_std(meta: &Metadata) -> Self {
        Self {
            kind: Kind::from_file_type(meta.file_type()),
            len: meta.len(),
            mode: meta.mode() & 0o7777,
            mtime: meta.modified().ok(),
            dev: meta.dev(),
            ino: meta.ino(),
        }
    }

    pub fn stat_key(&self) -> StatKey {
        StatKey {
            kind: self.kind,
            len: self.len,
            mode: self.mode,
            mtime: self.mtime,
        }
    }
}

/// Baseline metadata comparison key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatKey {
    pub kind: Kind,
    pub len: u64,
    pub mode: u32,
    pub mtime: Option<SystemTime>,
}

/// Simulated or probed extent-sharing relation for a file pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtentSharing {
    Shared,
    NotShared,
    Unsupported,
}

/// Structured filesystem observation error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsError {
    pub op: &'static str,
    pub path: PathBuf,
    pub kind: String,
    pub message: String,
}

impl FsError {
    pub fn from_io(op: &'static str, path: impl Into<PathBuf>, err: &io::Error) -> Self {
        Self {
            op,
            path: path.into(),
            kind: format!("{:?}", err.kind()),
            message: err.to_string(),
        }
    }

    pub fn injected(op: &'static str, path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            op,
            path: path.into(),
            kind: "Injected".to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for FsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on {}: {} ({})", self.op, self.path.display(), self.message, self.kind)
    }
}

impl std::error::Error for FsError {}

/// Single enumerated entry from `readdir`.
#[derive(Clone, Debug)]
pub struct DirEntryItem {
    pub name: OsString,
    pub early: EarlyHints,
}

/// Snapshot of real filesystem syscall counts recorded by `InstrumentedFs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FsCounters {
    pub donor_readdir: usize,
    pub target_readdir: usize,
    pub donor_lstat: usize,
    pub target_lstat: usize,
    pub donor_read_link: usize,
    pub target_read_link: usize,
    pub extent_probes: usize,
}

/// Observable read-only filesystem backend. Contains zero mutation methods.
pub trait FsBackend {
    fn read_dir(&self, side: Side, rel: &Path, abs: &Path) -> Result<Vec<DirEntryItem>, FsError>;
    fn lstat(&self, side: Side, rel: &Path, abs: &Path) -> Result<Option<FileMeta>, FsError>;
    fn read_link(&self, side: Side, rel: &Path, abs: &Path) -> Result<PathBuf, FsError>;
    fn probe_extents(&self, rel: &Path, donor_abs: &Path, target_abs: &Path) -> Result<ExtentSharing, FsError>;
    fn counters(&self) -> FsCounters;
}

/// Real `std::fs` backend with atomic syscall counters and deterministic fault/extent hooks.
#[derive(Clone, Debug, Default)]
pub struct InstrumentedFs {
    inner: Arc<InstrumentedInner>,
}

#[derive(Debug, Default)]
struct InstrumentedInner {
    donor_readdir: AtomicUsize,
    target_readdir: AtomicUsize,
    donor_lstat: AtomicUsize,
    target_lstat: AtomicUsize,
    donor_read_link: AtomicUsize,
    target_read_link: AtomicUsize,
    extent_probes: AtomicUsize,
    /// Paths (by Side + relative path) whose `lstat` fails with an injected error.
    fail_lstat: Mutex<BTreeMap<(Side, PathBuf), String>>,
    /// Paths (by Side + relative path) whose `read_link` fails with an injected error.
    fail_read_link: Mutex<BTreeMap<(Side, PathBuf), String>>,
    /// Paths (by Side + relative path) whose `read_dir` fails with an injected error.
    fail_read_dir: Mutex<BTreeMap<(Side, PathBuf), String>>,
    /// Relative paths reported as `ExtentSharing::NotShared` (all others default to `Shared`).
    non_shared_extents: Mutex<BTreeSet<PathBuf>>,
    /// Recorded lstat relative paths per side for strict zero-stat assertions.
    lstat_log: Mutex<Vec<(Side, PathBuf)>>,
}

impl InstrumentedFs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject_read_link_error(&self, side: Side, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.inner
            .fail_read_link
            .lock()
            .expect("lock")
            .insert((side, rel.into()), msg.into());
    }

    pub fn inject_lstat_error(&self, side: Side, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.inner
            .fail_lstat
            .lock()
            .expect("lock")
            .insert((side, rel.into()), msg.into());
    }

    pub fn inject_read_dir_error(&self, side: Side, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.inner
            .fail_read_dir
            .lock()
            .expect("lock")
            .insert((side, rel.into()), msg.into());
    }

    pub fn mark_non_shared_extent(&self, rel: impl Into<PathBuf>) {
        self.inner
            .non_shared_extents
            .lock()
            .expect("lock")
            .insert(rel.into());
    }

    pub fn lstat_paths(&self) -> Vec<(Side, PathBuf)> {
        self.inner.lstat_log.lock().expect("lock").clone()
    }
}

impl FsBackend for InstrumentedFs {
    fn read_dir(&self, side: Side, rel: &Path, abs: &Path) -> Result<Vec<DirEntryItem>, FsError> {
        match side {
            Side::Donor => {
                self.inner.donor_readdir.fetch_add(1, Ordering::Relaxed);
            }
            Side::Target(_) => {
                self.inner.target_readdir.fetch_add(1, Ordering::Relaxed);
            }
        }
        if let Some(msg) = self
            .inner
            .fail_read_dir
            .lock()
            .expect("lock")
            .get(&(side, rel.to_path_buf()))
            .cloned()
        {
            return Err(FsError::injected("read_dir", abs, msg));
        }

        let mut items = Vec::new();
        let rd = fs::read_dir(abs).map_err(|e| FsError::from_io("read_dir", abs, &e))?;
        for entry in rd {
            let entry = entry.map_err(|e| FsError::from_io("read_dir_entry", abs, &e))?;
            let early = EarlyHints {
                kind: entry.file_type().ok().map(Kind::from_file_type),
                ino: Some(std::os::unix::fs::DirEntryExt::ino(&entry)),
            };
            items.push(DirEntryItem {
                name: entry.file_name(),
                early,
            });
        }
        // Deterministic native OsString ordering.
        items.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(items)
    }

    fn lstat(&self, side: Side, rel: &Path, abs: &Path) -> Result<Option<FileMeta>, FsError> {
        match side {
            Side::Donor => {
                self.inner.donor_lstat.fetch_add(1, Ordering::Relaxed);
            }
            Side::Target(_) => {
                self.inner.target_lstat.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.inner
            .lstat_log
            .lock()
            .expect("lock")
            .push((side, rel.to_path_buf()));

        if let Some(msg) = self
            .inner
            .fail_lstat
            .lock()
            .expect("lock")
            .get(&(side, rel.to_path_buf()))
            .cloned()
        {
            return Err(FsError::injected("lstat", abs, msg));
        }

        match fs::symlink_metadata(abs) {
            Ok(meta) => Ok(Some(FileMeta::from_std(&meta))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(FsError::from_io("lstat", abs, &e)),
        }
    }

    fn read_link(&self, side: Side, rel: &Path, abs: &Path) -> Result<PathBuf, FsError> {
        match side {
            Side::Donor => {
                self.inner.donor_read_link.fetch_add(1, Ordering::Relaxed);
            }
            Side::Target(_) => {
                self.inner.target_read_link.fetch_add(1, Ordering::Relaxed);
            }
        }
        if let Some(msg) = self
            .inner
            .fail_read_link
            .lock()
            .expect("lock")
            .get(&(side, rel.to_path_buf()))
            .cloned()
        {
            return Err(FsError::injected("read_link", abs, msg));
        }

        fs::read_link(abs).map_err(|e| FsError::from_io("read_link", abs, &e))
    }

    fn probe_extents(&self, rel: &Path, _donor_abs: &Path, _target_abs: &Path) -> Result<ExtentSharing, FsError> {
        self.inner.extent_probes.fetch_add(1, Ordering::Relaxed);
        if self
            .inner
            .non_shared_extents
            .lock()
            .expect("lock")
            .contains(rel)
        {
            Ok(ExtentSharing::NotShared)
        } else {
            Ok(ExtentSharing::Shared)
        }
    }

    fn counters(&self) -> FsCounters {
        FsCounters {
            donor_readdir: self.inner.donor_readdir.load(Ordering::Relaxed),
            target_readdir: self.inner.target_readdir.load(Ordering::Relaxed),
            donor_lstat: self.inner.donor_lstat.load(Ordering::Relaxed),
            target_lstat: self.inner.target_lstat.load(Ordering::Relaxed),
            donor_read_link: self.inner.donor_read_link.load(Ordering::Relaxed),
            target_read_link: self.inner.target_read_link.load(Ordering::Relaxed),
            extent_probes: self.inner.extent_probes.load(Ordering::Relaxed),
        }
    }
}
