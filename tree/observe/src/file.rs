//! Read-only, opened-object observations. These are not snapshots. Callers own
//! ancestor confinement and quiescence throughout a multi-object observation.

use crate::Error;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};

pub const BACKEND_UNAVAILABLE: u32 = 100;
pub const OBSERVED_CHANGE: u32 = 101;
pub const ADDRESS_DOMAIN: u32 = 102;
pub const UNSUPPORTED_MAPPING: u32 = 103;
pub const UNRESOLVED_MAPPING: u32 = 104;
pub const OBSERVATION_LIMIT: u32 = 105;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observed<T> {
    Ready(T),
    Unsupported(u32),
    Unresolved(u32),
}
impl<T> Observed<T> {
    pub fn as_ref(&self) -> Observed<&T> {
        match self {
            Self::Ready(v) => Observed::Ready(v),
            Self::Unsupported(c) => Observed::Unsupported(*c),
            Self::Unresolved(c) => Observed::Unresolved(*c),
        }
    }
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Observed<U> {
        match self {
            Self::Ready(v) => Observed::Ready(f(v)),
            Self::Unsupported(c) => Observed::Unsupported(c),
            Self::Unresolved(c) => Observed::Unresolved(c),
        }
    }
}

/// Fresh object stamp, not a live change counter or an atomic snapshot token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectStamp {
    pub device: u64,
    pub inode: u64,
    pub len: u64,
    pub mtime: (i64, i64),
    pub ctime: (i64, i64),
    pub mode: u32,
    pub links: u64,
}
impl ObjectStamp {
    pub fn from_metadata(m: &Metadata) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Some(Self {
                device: m.dev(),
                inode: m.ino(),
                len: m.len(),
                mtime: (m.mtime(), m.mtime_nsec()),
                ctime: (m.ctime(), m.ctime_nsec()),
                mode: m.mode(),
                links: m.nlink(),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = m;
            None
        }
    }
}

/// A no-follow regular object. No content buffers are retained here.
#[derive(Debug)]
pub struct RegularFile {
    pub(crate) file: File,
    path: PathBuf,
    stamp: ObjectStamp,
}
impl RegularFile {
    pub fn stamp(&self) -> ObjectStamp {
        self.stamp
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Owned path buffer capacity; excludes the kernel descriptor and struct.
    pub fn owned_capacity(&self) -> usize {
        self.path.capacity()
    }
    pub fn open(path: &Path, expected: &Metadata) -> Result<Observed<Self>, Error> {
        #[cfg(all(unix, feature = "file-comparison"))]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let file = match std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
                .open(path)
            {
                Ok(file) => file,
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        || e.raw_os_error() == Some(libc::ELOOP) =>
                {
                    return Ok(Observed::Unresolved(OBSERVED_CHANGE));
                }
                Err(e) => return Err(Error::io(path.to_owned(), "open comparison object", e)),
            };
            let metadata = file
                .metadata()
                .map_err(|e| Error::io(path.to_owned(), "inspect comparison descriptor", e))?;
            let stamp = ObjectStamp::from_metadata(&metadata).expect("Unix stamp");
            if !metadata.is_file() || Some(stamp) != ObjectStamp::from_metadata(expected) {
                return Ok(Observed::Unresolved(OBSERVED_CHANGE));
            }
            Ok(Observed::Ready(Self {
                file,
                path: path.to_owned(),
                stamp,
            }))
        }
        #[cfg(not(all(unix, feature = "file-comparison")))]
        {
            let _ = (path, expected);
            Ok(Observed::Unsupported(BACKEND_UNAVAILABLE))
        }
    }
    /// Recheck the held object and its current final name, without following links.
    pub fn verify(&self) -> Result<Observed<()>, Error> {
        let fd = self
            .file
            .metadata()
            .map_err(|e| Error::io(self.path.clone(), "recheck comparison descriptor", e))?;
        let name = match std::fs::symlink_metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Observed::Unresolved(OBSERVED_CHANGE));
            }
            Err(e) => return Err(Error::io(self.path.clone(), "recheck comparison name", e)),
        };
        Ok(
            if fd.is_file()
                && name.is_file()
                && ObjectStamp::from_metadata(&fd) == Some(self.stamp)
                && ObjectStamp::from_metadata(&name) == Some(self.stamp)
            {
                Observed::Ready(())
            } else {
                Observed::Unresolved(OBSERVED_CHANGE)
            },
        )
    }
    /// Bounded positioned read. The caller chooses buffer size independently of
    /// sample coverage, handles short reads, and verifies the final observation.
    pub fn read_at(&self, buffer: &mut [u8], offset: u64) -> Result<usize, Error> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            loop {
                match self.file.read_at(buffer, offset) {
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    result => {
                        return result
                            .map_err(|e| Error::io(self.path.clone(), "read comparison bytes", e));
                    }
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (buffer, offset);
            Err(Error::io(
                self.path.clone(),
                "read comparison bytes",
                std::io::Error::from(std::io::ErrorKind::Unsupported),
            ))
        }
    }
}
