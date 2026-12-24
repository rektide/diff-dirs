//! Retained acquisition cells and demand-masked, independently available facts.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diff_dirs_tree_observe as observe;

use crate::{Available, EarlyFacts, Error, FactOrigin, Kind};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Demand {
    pub attributes: bool,
    pub literal_link: bool,
    pub xattrs: Option<observe::XattrNamespace>,
}
impl Demand {
    pub const NONE: Self = Self {
        attributes: false,
        literal_link: false,
        xattrs: None,
    };
    pub const FULL: Self = Self {
        attributes: true,
        literal_link: true,
        xattrs: None,
    };
    pub const fn with_attributes(mut self, attributes: bool) -> Self {
        self.attributes = attributes;
        self
    }
    pub const fn with_literal_link(mut self, literal_link: bool) -> Self {
        self.literal_link = literal_link;
        self
    }
    pub const fn with_xattrs(mut self, ns: observe::XattrNamespace) -> Self {
        self.xattrs = Some(ns);
        self
    }
    pub fn union(self, other: Self) -> Self {
        Self {
            attributes: self.attributes || other.attributes,
            literal_link: self.literal_link || other.literal_link,
            xattrs: union_xattr_namespace(self.xattrs, other.xattrs),
        }
    }
}

#[inline]
pub(crate) fn union_xattr_namespace(
    a: Option<observe::XattrNamespace>,
    b: Option<observe::XattrNamespace>,
) -> Option<observe::XattrNamespace> {
    match (a, b) {
        (Some(observe::XattrNamespace::All), _) | (_, Some(observe::XattrNamespace::All)) => {
            Some(observe::XattrNamespace::All)
        }
        (Some(observe::XattrNamespace::UserOnly), _)
        | (_, Some(observe::XattrNamespace::UserOnly)) => Some(observe::XattrNamespace::UserOnly),
        (None, None) => None,
    }
}

/// Compare two extended-attribute observations for equality.
///
/// Returns `Some(true)` when both sides are `Supported` with identical sorted
/// `(name, value)` pairs, `Some(false)` when both sides are `Supported` and differ,
/// and `None` when either side is `Unsupported`.
pub fn xattrs_equal(
    source: &observe::XattrObservation,
    target: &observe::XattrObservation,
) -> Option<bool> {
    match (source, target) {
        (observe::XattrObservation::Supported(a), observe::XattrObservation::Supported(b)) => {
            Some(a == b)
        }
        _ => None,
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
}
impl LiveFacts {
    pub fn view(&self, demand: Demand) -> SideFacts<'_> {
        SideFacts {
            comparison: Available::NotRequested,
            early: self.early,
            kind: self.kind,
            origin: self.origin,
            attributes: if demand.attributes {
                self.attributes
                    .as_deref()
                    .map_or(Available::NotRequested, Available::Present)
            } else {
                Available::NotRequested
            },
            literal_link: if demand.literal_link {
                self.literal_link
                    .as_deref()
                    .map(|p| p.as_path())
                    .map_or(Available::NotRequested, Available::Present)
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
            v.comparison = f
                .comparison
                .as_deref()
                .map_or(Available::NotRequested, Available::Present);
        }
        if let (Some(v), Some(f)) = (&mut view.target, &self.target) {
            v.comparison = f
                .comparison
                .as_deref()
                .map_or(Available::NotRequested, Available::Present);
        }
        view.paired_comparison = self
            .paired_comparison
            .as_deref()
            .map_or(Available::NotRequested, Available::Present);
        view.terminal_comparison = self
            .terminal_comparison
            .as_deref()
            .map_or(Available::NotRequested, Available::Present);
        view
    }
    #[allow(dead_code)]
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
    fn open_regular(
        &self,
        path: &Path,
        expected: &Metadata,
    ) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        observe::file::RegularFile::open(path, expected).map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(
        &self,
        file: &observe::file::RegularFile,
    ) -> Result<observe::file::Observed<()>, Error> {
        file.verify().map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(
        &self,
        file: &observe::file::RegularFile,
        buffer: &mut [u8],
        offset: u64,
    ) -> Result<usize, Error> {
        file.read_at(buffer, offset).map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(
        &self,
        file: &observe::file::RegularFile,
    ) -> Result<observe::file::Observed<observe::layout::LayoutBinding>, Error> {
        file.layout_binding().map_err(Error::from)
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(
        &self,
        file: &observe::file::RegularFile,
        start: u64,
        end: u64,
    ) -> Result<observe::file::Observed<observe::layout::LayoutPage>, Error> {
        file.fiemap_page(start, end).map_err(Error::from)
    }
    #[cfg(feature = "phase-diagnostics")]
    fn phases(&self) -> Option<&diff_dirs_measure_phases::PhaseContext> {
        None
    }
    fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error>;
    fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error>;
    #[allow(dead_code)]
    fn root_metadata(&self, path: &Path) -> Result<Metadata, Error>;
    fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        observe::symlink_metadata(path).map_err(Error::from)
    }
    fn link(&self, path: &Path) -> Result<PathBuf, Error>;
    fn xattrs(
        &self,
        path: &Path,
        ns: observe::XattrNamespace,
    ) -> Result<observe::XattrObservation, Error> {
        observe::read_xattrs_nofollow(path, ns).map_err(Error::from)
    }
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
    pub(crate) fn with_phases(
        resources: &'a observe::ObservationResources,
        phases: Option<&diff_dirs_measure_phases::PhaseContext>,
    ) -> Self {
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
    fn open_regular(
        &self,
        path: &Path,
        expected: &Metadata,
    ) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        let read = || observe::file::RegularFile::open(path, expected).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            return p.operation(
                diff_dirs_measure_phases::Class::OBSERVE_COMPARISON_OPEN,
                read,
            );
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(
        &self,
        file: &observe::file::RegularFile,
    ) -> Result<observe::file::Observed<()>, Error> {
        let read = || file.verify().map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            return p.operation(
                diff_dirs_measure_phases::Class::OBSERVE_COMPARISON_VERIFY,
                read,
            );
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(
        &self,
        file: &observe::file::RegularFile,
        buffer: &mut [u8],
        offset: u64,
    ) -> Result<usize, Error> {
        let mut read = || file.read_at(buffer, offset).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            p.work(diff_dirs_measure_phases::WorkCounter::ContentReads, 1);
            let result = p.operation(
                diff_dirs_measure_phases::Class::OBSERVE_COMPARISON_READ,
                read,
            );
            if let Ok(n) = result {
                p.work(
                    diff_dirs_measure_phases::WorkCounter::ContentBytes,
                    n as u64,
                );
            }
            return result;
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(
        &self,
        file: &observe::file::RegularFile,
    ) -> Result<observe::file::Observed<observe::layout::LayoutBinding>, Error> {
        let read = || self.resources.layout_binding(file).map_err(Error::from);
        #[cfg(feature = "phase-diagnostics")]
        if let Some(p) = &self.phases {
            return p.operation(
                diff_dirs_measure_phases::Class::OBSERVE_LAYOUT_BINDING,
                read,
            );
        }
        read()
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(
        &self,
        file: &observe::file::RegularFile,
        start: u64,
        end: u64,
    ) -> Result<observe::file::Observed<observe::layout::LayoutPage>, Error> {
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
    fn xattrs(
        &self,
        path: &Path,
        ns: observe::XattrNamespace,
    ) -> Result<observe::XattrObservation, Error> {
        observe::read_xattrs_nofollow(path, ns).map_err(Error::from)
    }
}
type Outcome<T> = Result<Arc<T>, Arc<Error>>;
struct CellState {
    listed: Option<observe::Entry>,
    metadata: Option<Outcome<Metadata>>,
    link: Option<Outcome<PathBuf>>,
    xattrs: Option<Box<(observe::XattrNamespace, Outcome<observe::XattrObservation>)>>,
    #[cfg(feature = "file-comparison")]
    comparison: Option<Arc<Mutex<crate::recipe_acquire::Memo>>>,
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
#[allow(dead_code)]
impl SuccessfulCell {
    pub(crate) fn lookup_hints(&self) -> EarlyFacts {
        let state = self.state.lock().expect("successful source cell poisoned");
        EarlyFacts::from_acquired_metadata(
            state
                .metadata
                .as_ref()
                .expect("sparse positive lookup has metadata"),
        )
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
        self.state
            .lock()
            .expect("successful source cell poisoned")
            .listed = None;
    }
    pub(crate) fn charge(&self) -> usize {
        use std::mem::size_of;
        let state = self.state.lock().expect("successful source cell poisoned");
        // Arc headers are charged explicitly; Metadata has no owned external
        // buffer on the supported std backends. This is a capacity model, not RSS.
        size_of::<Self>()
            + 2 * size_of::<usize>()
            + self.path.capacity()
            + state
                .metadata
                .as_ref()
                .map_or(0, |_| size_of::<Metadata>() + 2 * size_of::<usize>())
            + state.link.as_ref().map_or(0, |p| {
                size_of::<PathBuf>() + 2 * size_of::<usize>() + p.capacity()
            })
    }
}
/// One present entry's retained outcomes. A failed optional fact does not poison kind.
pub(crate) struct AcquisitionCell {
    path: PathBuf,
    hints: EarlyFacts,
    state: Mutex<CellState>,
    successful: Option<(Arc<SuccessfulCell>, crate::source::SourceCounter)>,
}
impl AcquisitionCell {
    pub(crate) fn lookup(path: PathBuf, metadata: Arc<Metadata>) -> Self {
        Self {
            hints: EarlyFacts::from_acquired_metadata(&metadata),
            path,
            state: Mutex::new(CellState {
                listed: None,
                metadata: Some(Ok(metadata)),
                link: None,
                xattrs: None,
                #[cfg(feature = "file-comparison")]
                comparison: None,
            }),
            successful: None,
        }
    }
    pub fn listed(entry: observe::Entry) -> Self {
        Self {
            path: entry.path(),
            hints: entry.hints(),
            state: Mutex::new(CellState {
                listed: Some(entry),
                metadata: None,
                link: None,
                xattrs: None,
                #[cfg(feature = "file-comparison")]
                comparison: None,
            }),
            successful: None,
        }
    }
    #[allow(dead_code)]
    pub fn bound(path: PathBuf, metadata: Metadata) -> Self {
        Self {
            hints: EarlyFacts::from_root_metadata(&metadata),
            path,
            state: Mutex::new(CellState {
                listed: None,
                metadata: Some(Ok(Arc::new(metadata))),
                link: None,
                xattrs: None,
                #[cfg(feature = "file-comparison")]
                comparison: None,
            }),
            successful: None,
        }
    }
    #[allow(dead_code)]
    pub(crate) fn source(
        cell: Arc<SuccessfulCell>,
        hints: EarlyFacts,
        counter: crate::source::SourceCounter,
    ) -> Self {
        Self {
            path: cell.path.clone(),
            hints,
            state: Mutex::new(CellState {
                listed: None,
                metadata: None,
                link: None,
                xattrs: None,
                #[cfg(feature = "file-comparison")]
                comparison: None,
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
                        .map_or_else(
                            || acquire.path_metadata(&cell.path),
                            |entry| acquire.metadata(entry),
                        )
                        .map(Arc::new)
                        .map_err(Arc::new)?;
                    shared.metadata = Some(metadata.clone());
                    return Ok(metadata);
                }
                state
                    .listed
                    .take()
                    .map_or_else(
                        || acquire.path_metadata(&self.path),
                        |entry| acquire.metadata(entry),
                    )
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
    pub(crate) fn acquire_xattrs(
        &self,
        ns: observe::XattrNamespace,
        acquire: &impl Acquire,
    ) -> Outcome<observe::XattrObservation> {
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        if let Some(cached) = &state.xattrs {
            let (cached_ns, outcome) = cached.as_ref();
            if *cached_ns == ns {
                return outcome.clone();
            }
            if *cached_ns == observe::XattrNamespace::All && ns == observe::XattrNamespace::UserOnly
            {
                return match outcome {
                    Ok(obs) => match obs.as_ref() {
                        observe::XattrObservation::Unsupported => Ok(Arc::clone(obs)),
                        observe::XattrObservation::Supported(set)
                            if set.all_match_namespace(ns) =>
                        {
                            Ok(Arc::clone(obs))
                        }
                        observe::XattrObservation::Supported(_) => {
                            Ok(Arc::new(obs.filter_namespace(ns)))
                        }
                    },
                    Err(e) => Err(Arc::clone(e)),
                };
            }
            // Otherwise `cached_ns == UserOnly && ns == All`: upgrade cleanly via fresh read.
        }
        let outcome = acquire
            .xattrs(&self.path, ns)
            .map(Arc::new)
            .map_err(Arc::new);
        state.xattrs = Some(Box::new((ns, outcome.clone())));
        outcome
    }
    #[cfg(feature = "file-comparison")]
    pub(crate) fn comparison_memo(&self) -> Arc<Mutex<crate::recipe_acquire::Memo>> {
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        state
            .comparison
            .get_or_insert_with(|| Arc::new(Mutex::new(crate::recipe_acquire::Memo::default())))
            .clone()
    }
    #[allow(dead_code)]
    pub fn acquire(&self, demand: Demand, acquire: &impl Acquire) -> Result<LiveFacts, Arc<Error>> {
        let (kind, origin) = self.kind(acquire)?;
        let mut state = self.state.lock().expect("acquisition lock poisoned");
        let attributes = demand
            .attributes
            .then(|| self.metadata_locked(&mut state, acquire))
            .transpose()?;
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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::AcquisitionCell;

    #[test]
    fn acquisition_cell_stays_compact_and_align_8() {
        let size = std::mem::size_of::<AcquisitionCell>();
        let align = std::mem::align_of::<AcquisitionCell>();
        assert_eq!(align, 8, "AcquisitionCell alignment regressed to {align}");
        assert!(
            size <= 224,
            "AcquisitionCell size regressed to {size} bytes (expected <= 224)"
        );
        #[cfg(not(feature = "file-comparison"))]
        assert_eq!(
            size, 208,
            "AcquisitionCell without file-comparison should stay 208 bytes"
        );
        #[cfg(feature = "file-comparison")]
        assert!(
            size <= 216,
            "AcquisitionCell with file-comparison should stay <= 216 bytes (got {size})"
        );
    }
}
