use std::path::{Path, PathBuf};

use crate::fs::{EarlyHints, ExtentSharing, FileMeta, FsBackend, FsError, Kind, Side};

/// Four-state availability distinguishes present value, known absence,
/// unrequested observation, and failed I/O.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Available<T> {
    Present(T),
    Absent,
    NotRequested,
    Failed(&'static str),
}

impl<T> Available<T> {
    pub fn present(self) -> Option<T> {
        match self {
            Self::Present(v) => Some(v),
            _ => None,
        }
    }

    pub fn is_not_requested(&self) -> bool {
        matches!(self, Self::NotRequested)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed(_))
    }
}

/// Distinguishes a requested source observation from a manifest/declared entry
/// where donor lookup was never requested (`NotRequested` must NEVER convert to `Absent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceObservation<T> {
    Observed(T),
    NotRequested,
}

impl<T> SourceObservation<T> {
    pub fn observed(self) -> Option<T> {
        match self {
            Self::Observed(v) => Some(v),
            Self::NotRequested => None,
        }
    }
}

/// Per-side presence before metadata acquisition (known from directory listing or manifest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidePresence {
    pub source: bool,
    pub target: bool,
    pub source_requested: bool,
}

/// Per-side fact demand for an entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Demand {
    pub attributes: bool,
    pub literal_link: bool,
}

impl Demand {
    pub const NONE: Self = Self {
        attributes: false,
        literal_link: false,
    };

    pub const ATTRIBUTES: Self = Self {
        attributes: true,
        literal_link: false,
    };

    pub fn union(self, other: Self) -> Self {
        Self {
            attributes: self.attributes || other.attributes,
            literal_link: self.literal_link || other.literal_link,
        }
    }
}

/// Combined source and target demands for a single lane's observation of an entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SideDemands {
    pub source: Demand,
    pub target: Demand,
    pub extents: bool,
}

impl SideDemands {
    pub const NONE: Self = Self {
        source: Demand::NONE,
        target: Demand::NONE,
        extents: false,
    };

    pub fn union(self, other: Self) -> Self {
        Self {
            source: self.source.union(other.source),
            target: self.target.union(other.target),
            extents: self.extents || other.extents,
        }
    }
}

/// Comparison recipe chosen by `ObservationPolicy::shape()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComparisonRecipe {
    #[default]
    StatKey,
    StatKeyAndExtents,
}

/// Neutral comparison verdict (never implies a write action).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    Different,
    SourceOnly,
    TargetOnly,
    TypeCollision { source: Kind, target: Kind },
    Unassessed,
}

/// Shared acquisition cell for one physical `(side, coordinate)` within the active group.
///
/// Crucially stores `metadata` and `link` outcomes in completely separate fields so a
/// failed `read_link` for Lane A NEVER poisons Lane B's `kind`/`metadata`/`StatKey`,
/// and a successful late `read_link` for Lane A NEVER leaks into Lane B's masked view.
#[derive(Clone, Debug)]
pub struct AcquisitionCell {
    pub side: Side,
    pub rel: PathBuf,
    pub abs: PathBuf,
    pub early: EarlyHints,
    /// `None` = not yet acquired; `Some(Ok(None))` = known absent; `Some(Ok(Some(m)))` = present.
    metadata: Option<Result<Option<FileMeta>, FsError>>,
    /// Separate outcome slot for `read_link`.
    link: Option<Result<PathBuf, FsError>>,
}

impl AcquisitionCell {
    pub fn new(side: Side, rel: PathBuf, abs: PathBuf, early: EarlyHints) -> Self {
        Self {
            side,
            rel,
            abs,
            early,
            metadata: None,
            link: None,
        }
    }

    /// Resolve kind: uses `early.kind` if available without I/O; otherwise performs `lstat`.
    pub fn resolve_kind(&mut self, fs: &dyn FsBackend) -> Result<Option<Kind>, FsError> {
        if let Some(k) = self.early.kind {
            return Ok(Some(k));
        }
        self.ensure_metadata(fs).map(|opt| opt.map(|m| m.kind))
    }

    pub fn ensure_metadata(&mut self, fs: &dyn FsBackend) -> Result<Option<&FileMeta>, FsError> {
        if self.metadata.is_none() {
            self.metadata = Some(fs.lstat(self.side, &self.rel, &self.abs));
        }
        match self.metadata.as_ref().expect("populated") {
            Ok(opt) => Ok(opt.as_ref()),
            Err(e) => Err(e.clone()),
        }
    }

    pub fn ensure_link(&mut self, fs: &dyn FsBackend) -> Result<&Path, FsError> {
        if self.link.is_none() {
            self.link = Some(fs.read_link(self.side, &self.rel, &self.abs));
        }
        match self.link.as_ref().expect("populated") {
            Ok(p) => Ok(p.as_path()),
            Err(e) => Err(e.clone()),
        }
    }

    pub fn cached_kind(&self) -> Available<Kind> {
        if let Some(res) = &self.metadata {
            match res {
                Ok(Some(m)) => Available::Present(m.kind),
                Ok(None) => Available::Absent,
                Err(_) => Available::Failed("lstat"),
            }
        } else if let Some(k) = self.early.kind {
            Available::Present(k)
        } else {
            Available::NotRequested
        }
    }

    pub fn cached_meta(&self) -> Option<&FileMeta> {
        self.metadata.as_ref().and_then(|r| r.as_ref().ok()).and_then(|o| o.as_ref())
    }

    pub fn cached_link(&self) -> Option<&Path> {
        self.link.as_ref().and_then(|r| r.as_ref().ok()).map(|p| p.as_path())
    }

    pub fn link_error(&self) -> Option<&FsError> {
        self.link.as_ref().and_then(|r| r.as_ref().err())
    }

    pub fn metadata_error(&self) -> Option<&FsError> {
        self.metadata.as_ref().and_then(|r| r.as_ref().err())
    }

    /// Produce a strictly demand-masked borrowed view for a single lane.
    /// Facts acquired by another lane with stronger demand remain `Available::NotRequested`.
    pub fn masked_view(&self, demand: Demand) -> SideView<'_> {
        let kind = self.cached_kind();
        let attributes = if !demand.attributes {
            Available::NotRequested
        } else {
            match &self.metadata {
                None => Available::NotRequested,
                Some(Ok(Some(m))) => Available::Present(m),
                Some(Ok(None)) => Available::Absent,
                Some(Err(_)) => Available::Failed("lstat"),
            }
        };
        let literal_link = if !demand.literal_link {
            Available::NotRequested
        } else {
            match &self.link {
                None => Available::NotRequested,
                Some(Ok(p)) => Available::Present(p.as_path()),
                Some(Err(_)) => Available::Failed("read_link"),
            }
        };

        SideView {
            abs: &self.abs,
            early: self.early,
            kind,
            attributes,
            literal_link,
        }
    }
}

/// Demand-masked borrowed view of one physical side of an entry.
#[derive(Clone, Copy, Debug)]
pub struct SideView<'a> {
    pub abs: &'a Path,
    pub early: EarlyHints,
    pub kind: Available<Kind>,
    pub attributes: Available<&'a FileMeta>,
    pub literal_link: Available<&'a Path>,
}

/// Demand-masked borrowed view of one entry within a lane's live group.
#[derive(Clone, Copy, Debug)]
pub struct EntryView<'a> {
    pub index: usize,
    pub name: &'a std::ffi::OsStr,
    pub rel: &'a Path,
    pub source: SourceObservation<Option<SideView<'a>>>,
    pub target: Option<SideView<'a>>,
    pub comparison: Comparison,
    pub extents: Available<ExtentSharing>,
    pub omitted: bool,
}

impl<'a> EntryView<'a> {
    /// Physical directory sides actually present on disk for this entry.
    pub fn directory_sides(&self) -> crate::policy::Sides {
        let source = matches!(
            self.source,
            SourceObservation::Observed(Some(s)) if s.kind == Available::Present(Kind::Directory)
        );
        let target = matches!(
            self.target,
            Some(t) if t.kind == Available::Present(Kind::Directory)
        );
        crate::policy::Sides { source, target }
    }
}
