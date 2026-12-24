//! Independent raw FIEMAP evidence and a reference interval relation.
//! No production observer, normalizer, comparator or digest is used.
pub mod inventory;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux;
mod reference;
#[cfg(test)]
mod tests;

pub use reference::{Difference, Relation, relation};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PROFILE: &str = "diff-dirs.reference-layout/btrfs-linear-sync/v1";
pub const OBSERVATION_SCHEMA: &str = "diff-dirs.raw-layout-observation/v1";
pub const SYNC: u32 = 1;
pub const LAST: u32 = 1;
pub const UNKNOWN: u32 = 2;
pub const DELALLOC: u32 = 4;
pub const ENCODED: u32 = 8;
pub const SHARED: u32 = 0x2000;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub page_extents: u32,
    pub max_pages: u32,
    pub max_extents: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            page_extents: 256,
            max_pages: 4096,
            max_extents: 65536,
        }
    }
}
impl Limits {
    pub fn validate(self) -> crate::Result<()> {
        if self.page_extents == 0
            || self.page_extents > 256
            || self.max_pages == 0
            || self.max_pages > 4096
            || self.max_extents == 0
            || self.max_extents > 1_048_576
        {
            return Err("layout limits require page_extents=1..256, max_pages=1..4096, max_extents=1..1048576".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Scope {
    Full,
    Prefix { end: u64 },
}
impl Scope {
    pub fn end(self, eof: u64) -> u64 {
        match self {
            Self::Full => eof,
            Self::Prefix { end } => end.min(eof),
        }
    }
}

/// A live filesystem address domain, not an object identity. `st_dev` and the
/// subvolume ID deliberately do not participate. Boot binding prevents reuse of
/// persisted unique-mount numbers across boots.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Domain {
    pub boot_id: String,
    pub unique_mount_id: u64,
    pub filesystem_id: [u8; 16],
    pub sector_size: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ObjectBinding {
    pub domain: Domain,
    pub subvolume_id: u64,
    pub subvolume_uuid: [u8; 16],
    pub inode: u64,
    pub device: u64,
    pub size: u64,
    pub mode: u32,
    pub mtime_seconds: i64,
    pub mtime_nanoseconds: i64,
    pub ctime_seconds: i64,
    pub ctime_nanoseconds: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Unsupported,
    Unresolved,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Platform,
    Filesystem,
    UniqueMountId,
    FilesystemIdentity,
    SubvolumeIdentity,
    BootIdentity,
    NotRegular,
    ObservedChange,
    FiemapUnavailable,
    SyncRejected,
    MalformedPage,
    InvalidExtent,
    NoProgress,
    PageLimit,
    ExtentLimit,
    IncompleteCoverage,
    UnsupportedFlags,
    PendingAllocation,
    UnalignedExtent,
    AddressOverflow,
    DomainMismatch,
    ProfileMismatch,
    MissingBinding,
}
impl Reason {
    /// Global admission/object/domain/name proof failures invalidate every logical
    /// interval. Mapping stops instead retain their ordered prefix meaning. Keep
    /// this exhaustive so a new backend failure cannot silently become a map stop.
    /// This classification applies to existing saved reasons; no inferred or
    /// fabricated successful final-name proof is added to historical observations.
    pub fn invalidates_binding(self) -> bool {
        match self {
            Self::Platform
            | Self::Filesystem
            | Self::UniqueMountId
            | Self::FilesystemIdentity
            | Self::SubvolumeIdentity
            | Self::BootIdentity
            | Self::NotRegular
            | Self::ObservedChange
            | Self::DomainMismatch
            | Self::ProfileMismatch
            | Self::MissingBinding => true,
            Self::FiemapUnavailable
            | Self::SyncRejected
            | Self::MalformedPage
            | Self::InvalidExtent
            | Self::NoProgress
            | Self::PageLimit
            | Self::ExtentLimit
            | Self::IncompleteCoverage
            | Self::UnsupportedFlags
            | Self::PendingAllocation
            | Self::UnalignedExtent
            | Self::AddressOverflow => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub category: Category,
    pub reason: Reason,
    pub offset: u64,
    pub flags: Option<u32>,
    pub detail: String,
}
impl Issue {
    pub(crate) fn unsupported(reason: Reason, detail: impl Into<String>) -> Self {
        Self {
            category: Category::Unsupported,
            reason,
            offset: 0,
            flags: None,
            detail: detail.into(),
        }
    }
    pub(crate) fn unresolved(reason: Reason, offset: u64, detail: impl Into<String>) -> Self {
        Self {
            category: Category::Unresolved,
            reason,
            offset,
            flags: None,
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RawExtent {
    pub logical: u64,
    pub physical: u64,
    pub length: u64,
    pub flags: u32,
}
impl RawExtent {
    pub fn end(self) -> Option<u64> {
        self.logical.checked_add(self.length)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RawPage {
    pub start: u64,
    pub length: u64,
    pub input_flags: u32,
    pub output_flags: u32,
    pub capacity: u32,
    pub reported_extents: u32,
    pub extents: Vec<RawExtent>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub schema: String,
    pub profile: String,
    pub path: PathBuf,
    pub scope: Scope,
    pub limits: Limits,
    pub filesystem_type: Option<i64>,
    pub size: Option<u64>,
    pub before: Option<ObjectBinding>,
    pub after: Option<ObjectBinding>,
    /// Proved raw logical coverage, not a claim that all flags are supported.
    pub coverage_end: u64,
    pub pages: Vec<RawPage>,
    pub terminal: Option<Issue>,
}
impl Observation {
    fn new(path: &Path, scope: Scope, limits: Limits) -> Self {
        Self {
            schema: OBSERVATION_SCHEMA.into(),
            profile: PROFILE.into(),
            path: path.into(),
            scope,
            limits,
            filesystem_type: None,
            size: None,
            before: None,
            after: None,
            coverage_end: 0,
            pages: Vec::new(),
            terminal: None,
        }
    }
    pub fn raw_extents(&self) -> usize {
        self.pages.iter().map(|p| p.extents.len()).sum()
    }
}

/// Real I/O errors retain the actual operation/path, original std::io::Error and
/// partial raw pages. Recognized capability absence is instead an explicit Issue.
#[derive(Debug)]
pub struct AcquireError {
    pub operation: &'static str,
    pub path: PathBuf,
    pub source: std::io::Error,
    pub partial: Box<Observation>,
}
impl std::fmt::Display for AcquireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} at {}: {}",
            self.operation,
            self.path.display(),
            self.source
        )
    }
}
impl std::error::Error for AcquireError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}
impl AcquireError {
    pub(crate) fn new(
        operation: &'static str,
        path: &Path,
        source: std::io::Error,
        partial: &Observation,
    ) -> Self {
        Self {
            operation,
            path: path.into(),
            source,
            partial: Box::new(partial.clone()),
        }
    }
}

pub fn acquire(path: &Path, scope: Scope, limits: Limits) -> Result<Observation, AcquireError> {
    let observation = Observation::new(path, scope, limits);
    limits.validate().map_err(|e| {
        AcquireError::new(
            "validate layout limits",
            path,
            std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()),
            &observation,
        )
    })?;
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    {
        linux::acquire(observation)
    }
    #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
    {
        let mut observation = observation;
        observation.terminal = Some(Issue::unsupported(
            Reason::Platform,
            "reference FIEMAP backend requires a native 64-bit Linux UAPI",
        ));
        Ok(observation)
    }
}
