//! Core physical-kind, manifest-identity, and shape primitives.

use std::ffi::OsStr;
use std::fs::Metadata;
use std::path::{Component, Path};

use diff_dirs_tree_observe::FileKind;

use crate::observation::{Available, SourceObservation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Directory,
    File,
    Symlink,
    Other,
}

impl Kind {
    pub fn from_metadata(metadata: &Metadata) -> Self {
        if metadata.is_dir() {
            Self::Directory
        } else if metadata.is_file() {
            Self::File
        } else if metadata.is_symlink() {
            Self::Symlink
        } else {
            Self::Other
        }
    }

    pub fn from_hint(kind: FileKind) -> Option<Self> {
        Some(match kind {
            FileKind::Unknown => return None,
            FileKind::Directory => Self::Directory,
            FileKind::RegularFile => Self::File,
            FileKind::Symlink => Self::Symlink,
            _ => Self::Other,
        })
    }

    pub fn is_leaf(self) -> bool {
        matches!(self, Self::File | Self::Symlink)
    }
}

/// Declared-data digest, not a content hash or native ownership certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ManifestId {
    pub version: u32,
    pub platform: NativePlatform,
    pub digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativePlatform {
    Unix,
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LeafId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub source: SourceObservation<Available<Kind>>,
    pub target: Option<Kind>,
}

impl Shape {
    pub fn source_kind(self) -> Option<Kind> {
        self.source.observed().and_then(Available::present)
    }

    pub fn supported(self) -> bool {
        self.source_kind() != Some(Kind::Other) && self.target != Some(Kind::Other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafKind {
    RegularFile,
    Symlink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafExpectation {
    SupportedLeaf,
    /// Unix executable means at least one of mode bits 0o111. Other platforms
    /// refuse an executable requirement; symlinks cannot carry one.
    Exact {
        kind: LeafKind,
        executable: Option<bool>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesiredInput {
    Leaf {
        leaf: LeafId,
        expected: LeafExpectation,
    },
    Directory {
        node: NodeId,
    },
}

pub(crate) fn native_name(name: &OsStr) -> bool {
    let mut parts = Path::new(name).components();
    !name.is_empty()
        && !name.as_encoded_bytes().contains(&0)
        && matches!(parts.next(), Some(Component::Normal(c)) if c == name)
        && parts.next().is_none()
}

pub(crate) fn normal_relative(path: &Path) -> bool {
    !path.as_os_str().as_encoded_bytes().contains(&0)
        && path.components().all(|c| matches!(c, Component::Normal(_)))
        && path
            .components()
            .collect::<std::path::PathBuf>()
            .as_os_str()
            == path.as_os_str()
}
