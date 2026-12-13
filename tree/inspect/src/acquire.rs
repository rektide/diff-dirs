//! Retained acquisition cells and demand-masked, independently available facts.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diff_dirs_tree_observe as observe;

use crate::{EarlyFacts, Error, FactOrigin, Facts, Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Available<T> {
    NotRequested,
    Known(T),
}
impl<T> Available<T> {
    pub fn known(self) -> Option<T> {
        match self {
            Self::Known(v) => Some(v),
            Self::NotRequested => None,
        }
    }
}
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
    pub const FULL: Self = Self {
        attributes: true,
        literal_link: true,
    };
    pub fn union(self, other: Self) -> Self {
        Self {
            attributes: self.attributes || other.attributes,
            literal_link: self.literal_link || other.literal_link,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SideDemands {
    pub source: Demand,
    pub target: Demand,
}
impl SideDemands {
    pub fn union(self, other: Self) -> Self {
        Self {
            source: self.source.union(other.source),
            target: self.target.union(other.target),
        }
    }
}

/// Present side; absence surrounds this value. Cached stronger facts are masked.
#[derive(Clone, Copy, Debug)]
pub struct SideFacts<'a> {
    pub comparison: Available<&'a crate::FileComparisonFacts>,
    /// Original no-follow observation, independent of resolved kind and demand.
    /// This may be a listing, root binding, or direct lookup; access does no I/O.
    pub early: EarlyFacts,
    pub kind: Kind,
    pub origin: FactOrigin,
    pub attributes: Available<&'a Metadata>,
    pub literal_link: Available<&'a Path>,
}
#[derive(Clone, Copy, Debug)]
pub struct EntryFacts<'a> {
    /// Own reached recipe failure, including cases without opened-object facts.
    /// Policy-only masks hide it; comparison views retain the exact recipe/reason.
    pub terminal_comparison: Available<&'a crate::RecipeTerminal>,
    pub paired_comparison: Available<&'a crate::PairComparisonFacts>,
    pub source: Option<SideFacts<'a>>,
    pub target: Option<SideFacts<'a>>,
}

#[derive(Clone, Debug)]
pub(crate) struct LiveFacts {
    pub comparison: Option<Arc<crate::FileComparisonFacts>>,
    pub early: EarlyFacts,
    pub kind: Kind,
    pub origin: FactOrigin,
    pub attributes: Option<Arc<Metadata>>,
    pub literal_link: Option<Arc<PathBuf>>,
    pub legacy: Option<Arc<Facts>>,
}
impl LiveFacts {
    pub fn view(&self, demand: Demand) -> SideFacts<'_> {
        SideFacts {
            comparison: Available::NotRequested,
            early: self.early,
            kind: self.kind,
            origin: self.origin,
            attributes: if demand.attributes {
                self.attributes.as_deref().map_or(Available::NotRequested, Available::Known)
            } else {
                Available::NotRequested
            },
            literal_link: if demand.literal_link {
                self.literal_link
                    .as_deref()
                    .map(|p| p.as_path())
                    .map_or(Available::NotRequested, Available::Known)
            } else {
                Available::NotRequested
            },
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct EntryRuntime {
    pub terminal_comparison: Option<Arc<crate::RecipeTerminal>>,
    pub paired_comparison: Option<Arc<crate::PairComparisonFacts>>,
    pub source: Option<LiveFacts>,
    pub target: Option<LiveFacts>,
    pub demand: SideDemands,
}
impl EntryRuntime {
    pub fn view(&self) -> EntryFacts<'_> {
        self.comparison_view(self.demand)
    }
    pub fn comparison_view(&self, demand: SideDemands) -> EntryFacts<'_> {
        let mut view = self.masked(demand);
        if let (Some(v), Some(f)) = (&mut view.source, &self.source) {
            v.comparison = f.comparison.as_deref().map_or(Available::NotRequested, Available::Known);
        }
        if let (Some(v), Some(f)) = (&mut view.target, &self.target) {
            v.comparison = f.comparison.as_deref().map_or(Available::NotRequested, Available::Known);
        }
        view.paired_comparison = self.paired_comparison.as_deref().map_or(Available::NotRequested, Available::Known);
        view.terminal_comparison = self.terminal_comparison.as_deref().map_or(Available::NotRequested, Available::Known);
        view
    }
    pub fn retain_comparison(&mut self, old: &Self) {
        if let (Some(new), Some(old)) = (&mut self.source, &old.source) {
            new.comparison = old.comparison.clone();
        }
        if let (Some(new), Some(old)) = (&mut self.target, &old.target) {
            new.comparison = old.comparison.clone();
        }
        self.paired_comparison = old.paired_comparison.clone();
        self.terminal_comparison = old.terminal_comparison.clone();
    }
    pub fn masked(&self, demand: SideDemands) -> EntryFacts<'_> {
        EntryFacts {
            terminal_comparison: Available::NotRequested,
            paired_comparison: Available::NotRequested,
            source: self.source.as_ref().map(|f| f.view(demand.source)),
            target: self.target.as_ref().map(|f| f.view(demand.target)),
        }
    }
}

// Test-only substitution remains private: no public invented-facts constructor.
pub(crate) trait Acquire: Sync {
    #[cfg(feature = "file-comparison")]
    fn open_regular(&self, path: &Path, expected: &Metadata) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        observe::file::RegularFile::open(path, expected).map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(&self, file: &observe::file::RegularFile) -> Result<observe::file::Observed<()>, Error> {
        file.verify().map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(&self, file: &observe::file::RegularFile, buffer: &mut [u8], offset: u64) -> Result<usize, Error> {
        file.read_at(buffer, offset).map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(&self, file: &observe::file::RegularFile) -> Result<observe::file::Observed<observe::layout::LayoutBinding>, Error> {
        file.layout_binding().map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(&self, file: &observe::file::RegularFile, start: u64, end: u64) -> Result<observe::file::Observed<observe::layout::LayoutPage>, Error> {
        file.fiemap_page(start, end).map_err(Error::from)
    }
    #[cfg(feature = "phase-diagnostics")]
    fn phases(&self) -> Option<&diff_dirs_measure_phases::PhaseContext> {
        None
    }
    fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error>;
    fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error>;
    fn root_metadata(&self, path: &Path) -> Result<Metadata, Error>;
    fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        observe::symlink_metadata(path).map_err(Error::from)
    }
    fn link(&self, path: &Path) -> Result<PathBuf, Error>;
    #[cfg(test)]
    fn before_compare(&self, _: &Path) -> Result<(), Error> {
        Ok(())
    }
    #[cfg(test)]
    fn source_acquired(&self, _: &Arc<Facts>) {}
}
/// Physical acquisition decorator. With phase diagnostics compiled in it
/// carries the run's explicit context and records each *actual* backend
/// invocation — after every cache decision above it — as one `observe.*`
/// event. Without the feature it is exactly the resource reference.
pub(crate) struct Physical<'a> {
    pub(crate) resources: &'a observe::ObservationResources,
    #[cfg(feature = "phase-diagnostics")]
    pub(crate) phases: Option<diff_dirs_measure_phases::PhaseContext>,
}
impl<'a> Physical<'a> {
    pub(crate) fn new(resources: &'a observe::ObservationResources) -> Self {
        Self {
            resources,
            #[cfg(feature = "phase-diagnostics")]
            phases: None,
        }
    }
    #[cfg(feature = "phase-diagnostics")]
    pub(crate) fn with_phases(resources: &'a observe::ObservationResources, phases: Option<&diff_dirs_measure_phases::PhaseContext>) -> Self {
        Self {
            resources,
            phases: phases.cloned(),
        }
    }
}
impl Acquire for Physical<'_> {
    #[cfg(feature = "phase-diagnostics")]
    fn phases(&self) -> Option<&diff_dirs_measure_phases::PhaseContext> {
        self.phases.as_ref()
    }
    #[cfg(feature = "file-comparison")]
    fn open_regular(&self, path: &Path, expected: &Metadata) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        let read = || observe::file::RegularFile::open(path, expected).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            return p.operation(diff_dirs_measure_phases::Class::OBSERVE_COMPARISON_OPEN, read);
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(&self, file: &observe::file::RegularFile) -> Result<observe::file::Observed<()>, Error> {
        let read = || file.verify().map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            return p.operation(diff_dirs_measure_phases::Class::OBSERVE_COMPARISON_VERIFY, read);
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(&self, file: &observe::file::RegularFile, buffer: &mut [u8], offset: u64) -> Result<usize, Error> {
        let mut read = || file.read_at(buffer, offset).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            p.work(diff_dirs_measure_phases::WorkCounter::ContentReads, 1);
            let result = p.operation(diff_dirs_measure_phases::Class::OBSERVE_COMPARISON_READ, read);
            if let Ok(n) = result {
                p.work(diff_dirs_measure_phases::WorkCounter::ContentBytes, n as u64);
            }
            return result;
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(&self, file: &observe::file::RegularFile) -> Result<observe::file::Observed<observe::layout::LayoutBinding>, Error> {
        let read = || file.layout_binding().map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            return p.operation(diff_dirs_measure_phases::Class::OBSERVE_LAYOUT_BINDING, read);
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(&self, file: &observe::file::RegularFile, start: u64, end: u64) -> Result<observe::file::Observed<observe::layout::LayoutPage>, Error> {
        let read = || file.fiemap_page(start, end).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            if start < end {
                p.work(diff_dirs_measure_phases::WorkCounter::FiemapPages, 1);
                p.work(diff_dirs_measure_phases::WorkCounter::FiemapSyncs, 1);
            }
            return p.operation(diff_dirs_measure_phases::Class::OBSERVE_FIEMAP, read);
        }
        read()
    }
    fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
        let read = || observe::read_directory_with(path, self.resources).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(phases) = &self.phases {
            return phases.operation(diff_dirs_measure_phases::Class::OBSERVE_LIST, read);
        }
        read()
    }
    fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
        let read = move || entry.metadata().map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(phases) = &self.phases {
            return phases.operation(diff_dirs_measure_phases::Class::OBSERVE_METADATA, read);
        }
        read()
    }
    fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        let read = || observe::symlink_metadata(path).map_err(Error::root_observation);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(phases) = &self.phases {
            return phases.operation(diff_dirs_measure_phases::Class::OBSERVE_METADATA, read);
        }
        read()
    }
    fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        let read = || observe::symlink_metadata(path).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(phases) = &self.phases {
            return phases.operation(diff_dirs_measure_phases::Class::OBSERVE_METADATA, read);
        }
        read()
    }
    fn link(&self, path: &Path) -> Result<PathBuf, Error> {
        let read = || observe::read_link(path).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(phases) = &self.phases {
            return phases.operation(diff_dirs_measure_phases::Class::OBSERVE_READLINK, read);
        }
        read()
    }
}
type Outcome<T> = Result<Arc<T>, Arc<Error>>;
struct CellState {
    listed: Option<observe::Entry>,
    metadata: Option<Outcome<Metadata>>,
    link: Option<Outcome<PathBuf>>,
    plain: Option<Arc<Facts>>,
    linked: Option<Arc<Facts>>,
}
#[derive(Default)]
struct SuccessState {
    listed: Option<observe::Entry>,
    metadata: Option<Arc<Metadata>>,
    link: Option<Arc<PathBuf>>,
}
/// Cross-call cells contain successes only. Errors and full compatibility views
/// belong to one joined inspection's AcquisitionCell, never the retained batch.
pub(crate) struct SuccessfulCell {
    path: PathBuf,
    state: Mutex<SuccessState>,
}
impl SuccessfulCell {
    pub(crate) fn lookup_hints(&self) -> EarlyFacts {
        let state = self.state.lock().expect("successful source cell poisoned");
        EarlyFacts::from_acquired_metadata(state.metadata.as_ref().expect("sparse positive lookup has metadata"))
    }
    pub(crate) fn lookup(path: PathBuf, metadata: Arc<Metadata>) -> Self {
        Self {
            path,
            state: Mutex::new(SuccessState {
                metadata: Some(metadata),
                ..SuccessState::default()
            }),
        }
    }
    pub(crate) fn listed(entry: observe::Entry) -> Self {
        Self {
            path: entry.path(),
            state: Mutex::new(SuccessState {
                listed: Some(entry),
                ..SuccessState::default()
            }),
        }
    }
    pub(crate) fn attach_listing(&self, entry: observe::Entry) {
        let mut state = self.state.lock().expect("successful source cell poisoned");
        if state.metadata.is_none() {
            state.listed = Some(entry);
        }
    }
    pub(crate) fn close_listing(&self) {
        self.state.lock().expect("successful source cell poisoned").listed = None;
    }
    pub(crate) fn charge(&self) -> usize {
        use std::mem::size_of;
        let state = self.state.lock().expect("successful source cell poisoned");
        // Arc headers are charged explicitly; Metadata has no owned external
        // buffer on the supported std backends. This is a capacity model, not RSS.
        size_of::<Self>()
            + 2 * size_of::<usize>()
            + self.path.capacity()
            + state.metadata.as_ref().map_or(0, |_| size_of::<Metadata>() + 2 * size_of::<usize>())
            + state.link.as_ref().map_or(0, |p| size_of::<PathBuf>() + 2 * size_of::<usize>() + p.capacity())
    }
}
/// One present entry's retained outcomes. A failed optional fact does not poison kind.
pub(crate) struct AcquisitionCell {
    #[cfg(feature = "file-comparison")]
    pub(crate) comparison: Mutex<crate::recipe_acquire::Memo>,
    path: PathBuf,
    hints: EarlyFacts,
    state: Mutex<CellState>,
    successful: Option<(Arc<SuccessfulCell>, crate::source::SourceCounter)>,
}
impl AcquisitionCell {
    pub(crate) fn lookup(path: PathBuf, metadata: Arc<Metadata>) -> Self {
        Self {
            #[cfg(feature = "file-comparison")]
            comparison: Mutex::default(),
            hints: EarlyFacts::from_acquired_metadata(&metadata),
            path,
            state: Mutex::new(CellState {
                listed: None,
                metadata: Some(Ok(metadata)),
                link: None,
                plain: None,
                linked: None,
            }),
            successful: None,
        }
    }
    pub fn listed(entry: observe::Entry) -> Self {
        Self {
            #[cfg(feature = "file-comparison")]
            comparison: Mutex::default(),
            path: entry.path(),
            hints: entry.hints(),
            state: Mutex::new(CellState {
                listed: Some(entry),
                metadata: None,
                link: None,
                plain: None,
                linked: None,
            }),
            successful: None,
        }
    }
    pub fn bound(path: PathBuf, metadata: Metadata) -> Self {
        Self {
            #[cfg(feature = "file-comparison")]
            comparison: Mutex::default(),
            hints: EarlyFacts::from_root_metadata(&metadata),
            path,
            state: Mutex::new(CellState {
                listed: None,
                metadata: Some(Ok(Arc::new(metadata))),
                link: None,
                plain: None,
                linked: None,
            }),
            successful: None,
        }
    }
    pub(crate) fn source(cell: Arc<SuccessfulCell>, hints: EarlyFacts, counter: crate::source::SourceCounter) -> Self {
        Self {
            #[cfg(feature = "file-comparison")]
            comparison: Mutex::default(),
            path: cell.path.clone(),
            hints,
            state: Mutex::new(CellState {
                listed: None,
                metadata: None,
                link: None,
                plain: None,
                linked: None,
            }),
            successful: Some((cell, counter)),
        }
    }
    pub fn hints(&self) -> EarlyFacts {
        self.hints
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    fn metadata_locked(&self, state: &mut CellState, acquire: &impl Acquire) -> Outcome<Metadata> {
        state
            .metadata
            .get_or_insert_with(|| {
                if let Some((cell, counter)) = &self.successful {
                    let mut shared = cell.state.lock().expect("successful source cell poisoned");
                    if let Some(metadata) = &shared.metadata {
                        counter.hit();
                        return Ok(metadata.clone());
                    }
                    counter.metadata();
                    let metadata = shared
                        .listed
                        .take()
                        .map_or_else(|| acquire.path_metadata(&cell.path), |entry| acquire.metadata(entry))
                        .map(Arc::new)
                        .map_err(Arc::new)?;
                    shared.metadata = Some(metadata.clone());
                    return Ok(metadata);
                }
                state
                    .listed
                    .take()
                    .map_or_else(|| acquire.path_metadata(&self.path), |entry| acquire.metadata(entry))
                    .map(Arc::new)
                    .map_err(Arc::new)
            })
            .clone()
    }
    fn link_locked(&self, state: &mut CellState, acquire: &impl Acquire) -> Outcome<PathBuf> {
        state
            .link
            .get_or_insert_with(|| {
                if let Some((cell, counter)) = &self.successful {
                    let mut shared = cell.state.lock().expect("successful source cell poisoned");
                    if let Some(link) = &shared.link {
                        counter.hit();
                        return Ok(link.clone());
                    }
                    counter.link();
                    let link = acquire.link(&cell.path).map(Arc::new).map_err(Arc::new)?;
                    shared.link = Some(link.clone());
                    return Ok(link);
                }
                acquire.link(&self.path).map(Arc::new).map_err(Arc::new)
            })
            .clone()
    }
    pub fn kind(&self, acquire: &impl Acquire) -> Result<(Kind, FactOrigin), Arc<Error>> {
        if let Some(kind) = Kind::from_hint(self.hints.kind()) {
            return Ok((kind, self.hints.origin()));
        }
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        self.metadata_locked(&mut state, acquire)
            .map(|m| (Kind::from_metadata(&m), FactOrigin::AcquiredMetadata))
    }
    pub(crate) fn acquire_metadata(&self, acquire: &impl Acquire) -> Outcome<Metadata> {
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        self.metadata_locked(&mut state, acquire)
    }
    pub(crate) fn acquire_link(&self, acquire: &impl Acquire) -> Outcome<PathBuf> {
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        self.link_locked(&mut state, acquire)
    }
    pub fn acquire(&self, demand: Demand, acquire: &impl Acquire) -> Result<LiveFacts, Arc<Error>> {
        let (kind, origin) = self.kind(acquire)?;
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        let attributes = demand.attributes.then(|| self.metadata_locked(&mut state, acquire)).transpose()?;
        let literal_link = (demand.literal_link && kind == Kind::Symlink)
            .then(|| self.link_locked(&mut state, acquire))
            .transpose()?;
        Ok(LiveFacts {
            comparison: None,
            early: self.hints,
            kind,
            origin,
            attributes,
            literal_link,
            legacy: None,
        })
    }
    /// The explicit full schedule acquires attributes before readlink even when
    /// listing already knows kind, matching the old per-name observation order.
    pub fn full(&self, read_link: bool, source: bool, acquire: &impl Acquire) -> Result<LiveFacts, Arc<Error>> {
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        let metadata = self.metadata_locked(&mut state, acquire)?;
        let kind = Kind::from_metadata(&metadata);
        let link = (read_link && kind == Kind::Symlink)
            .then(|| self.link_locked(&mut state, acquire))
            .transpose()?;
        let cached = if read_link { &mut state.linked } else { &mut state.plain };
        let legacy = cached
            .get_or_insert_with(|| {
                let facts = Arc::new(Facts {
                    metadata: metadata.clone(),
                    link: link.clone(),
                });
                #[cfg(test)]
                if source {
                    acquire.source_acquired(&facts);
                }
                let _ = source;
                facts
            })
            .clone();
        Ok(LiveFacts {
            comparison: None,
            early: self.hints,
            kind,
            origin: if self.hints.origin() == FactOrigin::RootMetadata {
                FactOrigin::RootMetadata
            } else {
                FactOrigin::AcquiredMetadata
            },
            attributes: Some(metadata),
            literal_link: link,
            legacy: Some(legacy),
        })
    }
}
