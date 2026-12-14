//! Neutral, sync-free observation policy and live shared-cell observation group.
//!
//! Compile-time isolation guarantee: this module has ZERO dependency on `transfer/sync`,
//! `Action`, `InstallAuthority`, `RemovalAuthority`, or filesystem mutation types.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Debug;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use diff_dirs_tree_observe as observe;

use crate::acquire::{Acquire, AcquisitionCell, EntryRuntime, LiveFacts, Physical};
use crate::epoch::AdmittedRoute;
use crate::selection::{native_name, normal_relative};
use crate::{
    Comparison, ComparisonRecipe, Demand, EarlyFacts, Error, Execution, FactOrigin, FileComparisonFacts, Kind, ObservationResources, PairComparisonFacts,
    RecipeTerminal, Shape, SideDemands,
};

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

    pub fn is_present(&self) -> bool {
        matches!(self, Self::Present(_))
    }

    pub fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }

    pub fn is_not_requested(&self) -> bool {
        matches!(self, Self::NotRequested)
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed(_))
    }
}

/// Distinguishes a requested source observation from a manifest/declared or
/// target-census entry where donor lookup was never requested.
///
/// `NotRequested` MUST NEVER convert into `Absent`.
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

    pub fn is_not_requested(&self) -> bool {
        matches!(self, Self::NotRequested)
    }
}

/// Which physical sides exist and should be observed when descending a directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub source: bool,
    pub target: bool,
}

impl Sides {
    pub const BOTH: Self = Self { source: true, target: true };
    pub const SOURCE_ONLY: Self = Self { source: true, target: false };
    pub const TARGET_ONLY: Self = Self { source: false, target: true };
    pub const NONE: Self = Self {
        source: false,
        target: false,
    };

    pub fn any(self) -> bool {
        self.source || self.target
    }
}

/// Early pre-lookup presence state for one side before `lstat` resolution.
///
/// Distinctly separates physically listed presence/absence from declared-exact
/// unlooked-up (`Requested`) and unrequested (`NotRequested`) entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarlySidePresence {
    /// Physically observed in the directory listing.
    Present,
    /// Physically absent from the directory listing (or side not active on this lane).
    Absent,
    /// Declared exact name requested for lookup; physical presence is not yet known.
    Requested,
    /// Explicitly NOT requested (0 syscalls will be issued; never masquerades as `Absent`).
    NotRequested,
}

/// Per-side presence before metadata acquisition (known from directory listing or manifest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidePresence {
    pub source: bool,
    pub target: bool,
    pub source_requested: bool,
    pub target_requested: bool,
    pub source_state: EarlySidePresence,
    pub target_state: EarlySidePresence,
}

/// Already-available enumeration hints for both sides, passed by value (`Copy`, zero allocations).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EarlyHints {
    pub source: Option<EarlyFacts>,
    pub target: Option<EarlyFacts>,
}

impl EarlyHints {
    /// Cached no-follow kind hint on the source side, if known without `lstat`.
    pub fn source_kind(self) -> Option<Kind> {
        self.source.and_then(|f| Kind::from_hint(f.kind()))
    }

    /// Cached no-follow kind hint on the target side, if known without `lstat`.
    pub fn target_kind(self) -> Option<Kind> {
        self.target.and_then(|f| Kind::from_hint(f.kind()))
    }
}

/// Policy-level refusal or validation error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyError(pub String);

impl PolicyError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl From<String> for PolicyError {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for PolicyError {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PolicyError {}

/// Information handed to [`ObservationPolicy::bind_root`] before any directory listing.
#[derive(Clone, Copy, Debug)]
pub struct RootBinding<'a> {
    pub lane: usize,
    pub source_root: &'a Path,
    pub target_root: &'a Path,
    pub source_kind: Option<Kind>,
    pub target_kind: Option<Kind>,
    pub source_metadata: Option<&'a Metadata>,
    pub target_metadata: Option<&'a Metadata>,
}

/// Result of explicit root binding (replaces synthetic 1-slot `RootGated`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootAdmission<C> {
    /// Enter the root with the given initial context and physical sides.
    Enter { context: C, sides: Sides },
    /// Prune this lane at the root before listing any directory (zero `readdir`).
    Prune,
}

/// Pre-stat name admission returned by [`ObservationPolicy::names`].
/// Strictly an observation boundary — never a write action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameAdmission {
    Observe,
    Prune,
}

/// Post-kind assessment choice returned by [`ObservationPolicy::shape`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assessment {
    Compare(ComparisonRecipe),
    Omit,
}

/// Optional policy-suggested child descent.
///
/// The policy computes default child context and physical sides; consumers may
/// accept or override this choice when committing a `GroupVisit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildDescent<C> {
    pub sides: Sides,
    pub context: C,
}

/// Input to [`ObservationPolicy::shape`] after kind resolution, before demanded
/// metadata or comparison reads.
#[derive(Clone, Copy, Debug)]
pub struct ShapeInput<'a> {
    pub lane: usize,
    pub parent_rel: &'a Path,
    pub name: &'a OsStr,
    pub source_kind: SourceObservation<Available<Kind>>,
    pub target_kind: Available<Kind>,
    pub early: EarlyHints,
}

/// Output of [`ObservationPolicy::shape`]. Contains ZERO sync/effect `Action` types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapeDecision<C> {
    pub assessment: Assessment,
    pub demands: SideDemands,
    pub default_descent: Option<ChildDescent<C>>,
}

impl<C> ShapeDecision<C> {
    pub fn compare(recipe: ComparisonRecipe, demands: SideDemands) -> Self {
        Self {
            assessment: Assessment::Compare(recipe),
            demands,
            default_descent: None,
        }
    }

    pub fn omit() -> Self {
        Self {
            assessment: Assessment::Omit,
            demands: SideDemands::default(),
            default_descent: None,
        }
    }

    pub fn with_descent(mut self, sides: Sides, context: C) -> Self {
        self.default_descent = Some(ChildDescent { sides, context });
        self
    }
}

/// Pure, read-only observation policy.
///
/// Compile-time guarantee: this trait has ZERO dependency on `transfer/sync`,
/// `Action`, `InstallAuthority`, or filesystem mutation types.
pub trait ObservationPolicy: Sync {
    type Context: Clone + Eq + Debug + Send + Sync;

    /// Explicit root binding per lane before the first directory listing.
    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError>;

    /// Stage 1: pre-stat name admission on strictly borrowed `&Path` and `&OsStr`
    /// (zero allocations on pruned subtrees).
    fn names(&self, _ctx: &Self::Context, _parent: &Path, _name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
        NameAdmission::Observe
    }

    /// Stage 2: post-kind comparison recipe, fact demands, and optional default descent
    /// before demanded metadata/comparison I/O.
    fn shape(&self, ctx: &Self::Context, input: ShapeInput<'_>) -> Result<ShapeDecision<Self::Context>, PolicyError>;

    /// Optional post-observation per-lane validation hook executed inside `observe_group`
    /// (allowing parallel prefetch workers to run read-only entry checks outside the prefetch lock).
    fn validate_lane(&self, _lane: &ObservedLane<'_, Self::Context>) -> Result<(), Error> {
        Ok(())
    }
}

impl<P: ObservationPolicy + ?Sized> ObservationPolicy for &P {
    type Context = P::Context;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError> {
        (**self).bind_root(root)
    }

    fn names(&self, ctx: &Self::Context, parent: &Path, name: &OsStr, presence: SidePresence, early: EarlyHints) -> NameAdmission {
        (**self).names(ctx, parent, name, presence, early)
    }

    fn shape(&self, ctx: &Self::Context, input: ShapeInput<'_>) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        (**self).shape(ctx, input)
    }

    fn validate_lane(&self, lane: &ObservedLane<'_, Self::Context>) -> Result<(), Error> {
        (**self).validate_lane(lane)
    }
}

/// Default zero-boilerplate observation policy: observes everything using a
/// [`ComparisonRecipe`] (defaulting to [`ComparisonRecipe::stat_key()`]), descending
/// into paired directories (and optionally one-sided directories).
#[derive(Clone, Copy, Debug)]
pub struct ObserveAll {
    pub descend_one_sided: bool,
    pub recipe: ComparisonRecipe,
}

impl Default for ObserveAll {
    fn default() -> Self {
        Self {
            descend_one_sided: false,
            recipe: ComparisonRecipe::stat_key(),
        }
    }
}

impl ObserveAll {
    pub fn paired_only() -> Self {
        Self::default()
    }

    pub fn including_one_sided() -> Self {
        Self {
            descend_one_sided: true,
            recipe: ComparisonRecipe::stat_key(),
        }
    }

    pub fn with_recipe(mut self, recipe: ComparisonRecipe) -> Self {
        self.recipe = recipe;
        self
    }
}

impl ObservationPolicy for ObserveAll {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        let sides = Sides {
            source: root.source_kind == Some(Kind::Directory),
            target: root.target_kind == Some(Kind::Directory),
        };
        if sides.any() {
            Ok(RootAdmission::Enter { context: (), sides })
        } else {
            Ok(RootAdmission::Prune)
        }
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let src_dir = matches!(input.source_kind, SourceObservation::Observed(Available::Present(Kind::Directory)));
        let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
        let src_present = matches!(input.source_kind, SourceObservation::Observed(Available::Present(_)));
        let tgt_present = matches!(input.target_kind, Available::Present(_));

        let demands = SideDemands {
            source: Demand {
                attributes: src_present,
                literal_link: false,
            },
            target: Demand {
                attributes: tgt_present,
                literal_link: false,
            },
        };

        let mut decision = ShapeDecision::compare(self.recipe, demands);
        if (src_dir && tgt_dir) || (self.descend_one_sided && (src_dir || tgt_dir)) {
            decision = decision.with_descent(
                Sides {
                    source: src_dir,
                    target: tgt_dir,
                },
                (),
            );
        }
        Ok(decision)
    }
}

/// One entry in a declared/manifest input directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredEntry {
    pub name: OsString,
    /// When `false` (e.g. an owned-obsolete target leaf), the engine MUST NOT touch
    /// the donor filesystem at all and exposes [`SourceObservation::NotRequested`].
    pub source_requested: bool,
    pub target_requested: bool,
}

/// Per-directory input mode inside a [`DirectoryInput::Manifest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeclaredDirectory {
    /// Exact declared names (no `readdir` on unlisted names).
    Exact(Vec<DeclaredEntry>),
    /// Complete target-only census (`readdir` on target only, 0 donor syscalls).
    TargetCensus,
}

/// How a directory's child names are discovered: physical union `readdir`,
/// exact declared manifest, target-only census, or mixed per-directory manifest.
#[derive(Clone, Debug, Default)]
pub enum DirectoryInput {
    #[default]
    Physical,
    DeclaredExact(BTreeMap<PathBuf, Vec<DeclaredEntry>>),
    TargetCensus,
    Manifest(BTreeMap<PathBuf, DeclaredDirectory>),
}

impl DirectoryInput {
    pub(crate) fn for_directory<'a>(&'a self, rel: &Path) -> ResolvedDirectoryInput<'a> {
        match self {
            Self::Physical => ResolvedDirectoryInput::Physical,
            Self::DeclaredExact(map) => ResolvedDirectoryInput::Exact(map.get(rel).map(Vec::as_slice).unwrap_or(&[])),
            Self::TargetCensus => ResolvedDirectoryInput::TargetCensus,
            Self::Manifest(map) => match map.get(rel) {
                Some(DeclaredDirectory::Exact(entries)) => ResolvedDirectoryInput::Exact(entries.as_slice()),
                Some(DeclaredDirectory::TargetCensus) => ResolvedDirectoryInput::TargetCensus,
                None => ResolvedDirectoryInput::Exact(&[]),
            },
        }
    }
}

pub(crate) enum ResolvedDirectoryInput<'a> {
    Physical,
    Exact(&'a [DeclaredEntry]),
    TargetCensus,
}

/// Exact physical observation counters (total and per-lane).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaneCountersSnapshot {
    pub target_listings: u64,
    pub target_metadata_acquisitions: u64,
    pub target_link_acquisitions: u64,
    pub comparisons_evaluated: u64,
}

#[derive(Debug, Default)]
struct LaneAtomics {
    target_listings: AtomicU64,
    target_metadata: AtomicU64,
    target_links: AtomicU64,
    comparisons: AtomicU64,
}

impl LaneAtomics {
    fn snapshot(&self) -> LaneCountersSnapshot {
        LaneCountersSnapshot {
            target_listings: self.target_listings.load(Ordering::Relaxed),
            target_metadata_acquisitions: self.target_metadata.load(Ordering::Relaxed),
            target_link_acquisitions: self.target_links.load(Ordering::Relaxed),
            comparisons_evaluated: self.comparisons.load(Ordering::Relaxed),
        }
    }
}

/// Shared atomic counters for exact physical I/O accounting across a traversal.
#[derive(Debug)]
pub struct ObservationCounters {
    donor_listings: AtomicU64,
    donor_paired_listings: AtomicU64,
    donor_opaque_listings: AtomicU64,
    target_listings: AtomicU64,
    donor_metadata: AtomicU64,
    target_metadata: AtomicU64,
    donor_links: AtomicU64,
    target_links: AtomicU64,
    comparisons: AtomicU64,
    lanes: Vec<LaneAtomics>,
}

/// Point-in-time snapshot of [`ObservationCounters`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservationCountersSnapshot {
    pub donor_listings: u64,
    pub donor_paired_listings: u64,
    pub donor_opaque_listings: u64,
    pub target_listings: u64,
    pub donor_metadata_acquisitions: u64,
    pub target_metadata_acquisitions: u64,
    pub donor_link_acquisitions: u64,
    pub target_link_acquisitions: u64,
    pub comparisons_evaluated: u64,
    pub lanes: Vec<LaneCountersSnapshot>,
}

impl ObservationCounters {
    pub fn new(lane_count: usize) -> Self {
        let mut lanes = Vec::with_capacity(lane_count);
        for _ in 0..lane_count {
            lanes.push(LaneAtomics::default());
        }
        Self {
            donor_listings: AtomicU64::new(0),
            donor_paired_listings: AtomicU64::new(0),
            donor_opaque_listings: AtomicU64::new(0),
            target_listings: AtomicU64::new(0),
            donor_metadata: AtomicU64::new(0),
            target_metadata: AtomicU64::new(0),
            donor_links: AtomicU64::new(0),
            target_links: AtomicU64::new(0),
            comparisons: AtomicU64::new(0),
            lanes,
        }
    }

    pub fn snapshot(&self) -> ObservationCountersSnapshot {
        ObservationCountersSnapshot {
            donor_listings: self.donor_listings.load(Ordering::Relaxed),
            donor_paired_listings: self.donor_paired_listings.load(Ordering::Relaxed),
            donor_opaque_listings: self.donor_opaque_listings.load(Ordering::Relaxed),
            target_listings: self.target_listings.load(Ordering::Relaxed),
            donor_metadata_acquisitions: self.donor_metadata.load(Ordering::Relaxed),
            target_metadata_acquisitions: self.target_metadata.load(Ordering::Relaxed),
            donor_link_acquisitions: self.donor_links.load(Ordering::Relaxed),
            target_link_acquisitions: self.target_links.load(Ordering::Relaxed),
            comparisons_evaluated: self.comparisons.load(Ordering::Relaxed),
            lanes: self.lanes.iter().map(LaneAtomics::snapshot).collect(),
        }
    }

    fn record_donor_paired_listing(&self) {
        self.donor_paired_listings.fetch_add(1, Ordering::Relaxed);
    }

    fn record_donor_opaque_listing(&self) {
        self.donor_opaque_listings.fetch_add(1, Ordering::Relaxed);
    }

    fn record_list(&self, side: CountSide) {
        match side {
            CountSide::Donor => {
                self.donor_listings.fetch_add(1, Ordering::Relaxed);
            }
            CountSide::Target(lane) => {
                self.target_listings.fetch_add(1, Ordering::Relaxed);
                if let Some(l) = self.lanes.get(lane) {
                    l.target_listings.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    fn record_metadata(&self, side: CountSide) {
        match side {
            CountSide::Donor => {
                self.donor_metadata.fetch_add(1, Ordering::Relaxed);
            }
            CountSide::Target(lane) => {
                self.target_metadata.fetch_add(1, Ordering::Relaxed);
                if let Some(l) = self.lanes.get(lane) {
                    l.target_metadata.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    fn record_link(&self, side: CountSide) {
        match side {
            CountSide::Donor => {
                self.donor_links.fetch_add(1, Ordering::Relaxed);
            }
            CountSide::Target(lane) => {
                self.target_links.fetch_add(1, Ordering::Relaxed);
                if let Some(l) = self.lanes.get(lane) {
                    l.target_links.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    fn record_comparison(&self, lane: usize) {
        self.comparisons.fetch_add(1, Ordering::Relaxed);
        if let Some(l) = self.lanes.get(lane) {
            l.comparisons.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Copy)]
enum CountSide {
    Donor,
    Target(usize),
}

struct CountingAcquire<'a, A: Acquire> {
    inner: &'a A,
    counters: &'a ObservationCounters,
    side: CountSide,
}

impl<A: Acquire> Acquire for CountingAcquire<'_, A> {
    #[cfg(feature = "file-comparison")]
    fn open_regular(&self, path: &Path, expected: &Metadata) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        self.inner.open_regular(path, expected)
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(&self, file: &observe::file::RegularFile) -> Result<observe::file::Observed<()>, Error> {
        self.inner.verify_regular(file)
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(&self, file: &observe::file::RegularFile, buffer: &mut [u8], offset: u64) -> Result<usize, Error> {
        self.inner.read_at(file, buffer, offset)
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(&self, file: &observe::file::RegularFile) -> Result<observe::file::Observed<observe::layout::LayoutBinding>, Error> {
        self.inner.layout_binding(file)
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(&self, file: &observe::file::RegularFile, start: u64, end: u64) -> Result<observe::file::Observed<observe::layout::LayoutPage>, Error> {
        self.inner.fiemap_page(file, start, end)
    }
    #[cfg(feature = "phase-diagnostics")]
    fn phases(&self) -> Option<&diff_dirs_measure_phases::PhaseContext> {
        self.inner.phases()
    }
    fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
        self.counters.record_list(self.side);
        self.inner.list(path)
    }
    fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
        self.counters.record_metadata(self.side);
        self.inner.metadata(entry)
    }
    fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        self.counters.record_metadata(self.side);
        self.inner.root_metadata(path)
    }
    fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        self.counters.record_metadata(self.side);
        self.inner.path_metadata(path)
    }
    fn link(&self, path: &Path) -> Result<PathBuf, Error> {
        self.counters.record_link(self.side);
        self.inner.link(path)
    }
}

/// Demand-masked borrowed view of one physical side of an observed entry.
#[derive(Clone, Copy, Debug)]
pub struct SideView<'a> {
    pub abs: &'a Path,
    pub early: Option<EarlyFacts>,
    pub kind: Available<Kind>,
    pub attributes: Available<&'a Metadata>,
    pub literal_link: Available<&'a Path>,
    pub comparison: Available<&'a FileComparisonFacts>,
}

/// Demand-masked borrowed view of one entry within a lane's live group.
#[derive(Clone, Copy, Debug)]
pub struct EntryView<'a> {
    pub index: usize,
    pub name: &'a OsStr,
    pub rel: &'a Path,
    pub source: SourceObservation<Option<SideView<'a>>>,
    pub target: Option<SideView<'a>>,
    pub target_requested: bool,
    pub comparison: Comparison,
    pub paired_comparison: Available<&'a PairComparisonFacts>,
    pub terminal_comparison: Available<&'a RecipeTerminal>,
    pub omitted: bool,
}

impl EntryView<'_> {
    /// Physical directory sides actually present on disk for this entry.
    pub fn directory_sides(&self) -> Sides {
        let source = matches!(
            self.source,
            SourceObservation::Observed(Some(s)) if s.kind == Available::Present(Kind::Directory)
        );
        let target = matches!(self.target, Some(t) if t.kind == Available::Present(Kind::Directory));
        Sides { source, target }
    }

    pub fn source_kind(&self) -> SourceObservation<Available<Kind>> {
        match self.source {
            SourceObservation::NotRequested => SourceObservation::NotRequested,
            SourceObservation::Observed(None) => SourceObservation::Observed(Available::Absent),
            SourceObservation::Observed(Some(s)) => SourceObservation::Observed(s.kind),
        }
    }

    pub fn target_kind(&self) -> Available<Kind> {
        if !self.target_requested {
            return Available::NotRequested;
        }
        match self.target {
            Some(t) => t.kind,
            None => Available::Absent,
        }
    }
}

/// Copyable non-borrowing summary of an entry inside [`EnrichableLane`].
///
/// Allows callers (such as `EffectPolicy::prepare`) to inspect kinds and comparison
/// verdicts without holding an immutable borrow across `enrich_*` calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntrySummary {
    pub index: usize,
    pub source_kind: SourceObservation<Available<Kind>>,
    pub target_kind: Available<Kind>,
    pub comparison: Comparison,
    pub omitted: bool,
}

impl EntrySummary {
    pub fn directory_sides(self) -> Sides {
        Sides {
            source: matches!(self.source_kind, SourceObservation::Observed(Available::Present(Kind::Directory))),
            target: self.target_kind == Available::Present(Kind::Directory),
        }
    }
}

/// Per-lane failure discovered during group observation (never poisons peer lanes).
#[derive(Clone, Debug)]
pub struct GroupLaneFailure {
    pub lane: usize,
    pub stage: &'static str,
    pub relative: PathBuf,
    pub error: Arc<Error>,
}

/// Request parameters for one participating lane in [`observe_group`].
pub struct GroupLaneRequest<'a, C> {
    pub lane: usize,
    pub sides: Sides,
    pub context: C,
    pub target_root: &'a Path,
    pub target_route: Option<Arc<AdmittedRoute>>,
}

/// Result of observing one directory across participating lanes.
pub struct GroupObservation<C> {
    pub group: ObservedGroup<C>,
    pub failed_lanes: Vec<GroupLaneFailure>,
}

/// Shared cell state for a declared donor slot whose lookup may be lazy/absent/failed.
enum DonorSlot {
    NotRequested,
    Absent,
    Cell(Arc<AcquisitionCell>),
    Deferred(Option<Result<Option<Arc<AcquisitionCell>>, Arc<Error>>>),
}

enum TargetSlot {
    Cell(Arc<AcquisitionCell>),
    Deferred(Option<Result<Option<Arc<AcquisitionCell>>, Arc<Error>>>),
}

struct LiveEntrySlot {
    name: OsString,
    /// Lazily materialized only for entries admitted by at least one lane's `policy.names()`.
    rel: PathBuf,
    donor: DonorSlot,
    /// Inline compact target list (zero heap allocation on source-only lanes; avoids per-entry BTreeMap).
    targets: Vec<(usize, TargetSlot)>,
}

impl LiveEntrySlot {
    #[inline]
    fn target(&self, lane: usize) -> Option<&TargetSlot> {
        self.targets.iter().find_map(|(id, slot)| (*id == lane).then_some(slot))
    }
}

struct LiveLaneEntry<C> {
    slot_idx: usize,
    demand: SideDemands,
    source_kind: SourceObservation<Available<Kind>>,
    target_kind: Available<Kind>,
    source_meta: Option<Result<Arc<Metadata>, Arc<Error>>>,
    source_link: Option<Result<Arc<PathBuf>, Arc<Error>>>,
    target_meta: Option<Result<Arc<Metadata>, Arc<Error>>>,
    target_link: Option<Result<Arc<PathBuf>, Arc<Error>>>,
    source_comparison: Option<Arc<FileComparisonFacts>>,
    target_comparison: Option<Arc<FileComparisonFacts>>,
    paired_comparison: Option<Arc<PairComparisonFacts>>,
    terminal_comparison: Option<Arc<RecipeTerminal>>,
    comparison: Comparison,
    omitted: bool,
    default_descent: Option<ChildDescent<C>>,
}

struct LiveLaneData<C> {
    lane: usize,
    sides: Sides,
    context: C,
    target_route: Option<Arc<AdmittedRoute>>,
    entries: Vec<LiveLaneEntry<C>>,
    pruned_names: usize,
}

/// Live neutral observation group holding shared [`AcquisitionCell`]s for the
/// currently active directory across participating lanes.
///
/// Dropped immediately on `GroupVisit::commit()` or uncommitted drop so live
/// metadata never accumulates across directories.
pub struct ObservedGroup<C> {
    relative: PathBuf,
    source_route: Option<Arc<AdmittedRoute>>,
    slots: Vec<LiveEntrySlot>,
    lanes: Vec<LiveLaneData<C>>,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
}

impl<C> ObservedGroup<C> {
    pub fn relative(&self) -> &Path {
        &self.relative
    }

    pub fn source_route(&self) -> Option<&Arc<AdmittedRoute>> {
        self.source_route.as_ref()
    }

    pub fn lane_count(&self) -> usize {
        self.lanes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty()
    }

    pub fn participating_lanes(&self) -> Vec<usize> {
        self.lanes.iter().map(|l| l.lane).collect()
    }

    pub fn lane(&self, lane: usize) -> Option<ObservedLane<'_, C>> {
        let pos = self.lanes.iter().position(|l| l.lane == lane)?;
        Some(ObservedLane { group: self, lane_pos: pos })
    }

    pub fn lane_mut(&mut self, lane: usize) -> Option<EnrichableLane<'_, C>> {
        let pos = self.lanes.iter().position(|l| l.lane == lane)?;
        Some(EnrichableLane { group: self, lane_pos: pos })
    }

    pub fn pruned_names_by_lane(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.lanes.iter().map(|l| (l.lane, l.pruned_names))
    }

    pub fn counters(&self) -> &Arc<ObservationCounters> {
        &self.counters
    }
}

/// Immutable, demand-masked view of one participating lane inside [`ObservedGroup`].
pub struct ObservedLane<'a, C> {
    group: &'a ObservedGroup<C>,
    lane_pos: usize,
}

impl<'a, C> ObservedLane<'a, C> {
    pub fn lane(&self) -> usize {
        self.group.lanes[self.lane_pos].lane
    }

    pub fn relative(&self) -> &'a Path {
        &self.group.relative
    }

    pub fn sides(&self) -> Sides {
        self.group.lanes[self.lane_pos].sides
    }

    pub fn context(&self) -> &'a C {
        &self.group.lanes[self.lane_pos].context
    }

    pub fn source_route(&self) -> Option<&'a Arc<AdmittedRoute>> {
        self.group.source_route.as_ref()
    }

    pub fn target_route(&self) -> Option<&'a Arc<AdmittedRoute>> {
        self.group.lanes[self.lane_pos].target_route.as_ref()
    }

    pub fn pruned_names(&self) -> usize {
        self.group.lanes[self.lane_pos].pruned_names
    }

    pub fn len(&self) -> usize {
        self.group.lanes[self.lane_pos].entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn entry_summary(&self, idx: usize) -> EntrySummary {
        let le = &self.group.lanes[self.lane_pos].entries[idx];
        EntrySummary {
            index: idx,
            source_kind: le.source_kind,
            target_kind: le.target_kind,
            comparison: le.comparison,
            omitted: le.omitted,
        }
    }

    pub fn entry(&self, idx: usize) -> EntryView<'a> {
        let lane_data = &self.group.lanes[self.lane_pos];
        let le = &lane_data.entries[idx];
        let slot = &self.group.slots[le.slot_idx];

        let source = match le.source_kind {
            SourceObservation::NotRequested => SourceObservation::NotRequested,
            SourceObservation::Observed(Available::Absent) => SourceObservation::Observed(None),
            SourceObservation::Observed(kind) => {
                let cell = match &slot.donor {
                    DonorSlot::Cell(c) => Some(c),
                    DonorSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
                    _ => None,
                };
                match cell {
                    Some(c) => {
                        let attributes = if !le.demand.source.attributes {
                            Available::NotRequested
                        } else {
                            match &le.source_meta {
                                Some(Ok(m)) => Available::Present(m.as_ref()),
                                Some(Err(_)) => Available::Failed("lstat"),
                                None => Available::NotRequested,
                            }
                        };
                        let literal_link = if !le.demand.source.literal_link {
                            Available::NotRequested
                        } else {
                            match &le.source_link {
                                Some(Ok(p)) => Available::Present(p.as_path()),
                                Some(Err(_)) => Available::Failed("read_link"),
                                None => Available::NotRequested,
                            }
                        };
                        let comparison = le
                            .source_comparison
                            .as_deref()
                            .map_or(Available::NotRequested, Available::Present);
                        SourceObservation::Observed(Some(SideView {
                            abs: c.path(),
                            early: Some(c.hints()),
                            kind,
                            attributes,
                            literal_link,
                            comparison,
                        }))
                    }
                    None => SourceObservation::Observed(None),
                }
            }
        };

        let target = match le.target_kind {
            Available::Absent | Available::NotRequested => None,
            kind => {
                let cell = slot.target(lane_data.lane).and_then(|t| match t {
                    TargetSlot::Cell(c) => Some(c),
                    TargetSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
                    _ => None,
                });
                cell.map(|c| {
                    let attributes = if !le.demand.target.attributes {
                        Available::NotRequested
                    } else {
                        match &le.target_meta {
                            Some(Ok(m)) => Available::Present(m.as_ref()),
                            Some(Err(_)) => Available::Failed("lstat"),
                            None => Available::NotRequested,
                        }
                    };
                    let literal_link = if !le.demand.target.literal_link {
                        Available::NotRequested
                    } else {
                        match &le.target_link {
                            Some(Ok(p)) => Available::Present(p.as_path()),
                            Some(Err(_)) => Available::Failed("read_link"),
                            None => Available::NotRequested,
                        }
                    };
                    let comparison = le
                        .target_comparison
                        .as_deref()
                        .map_or(Available::NotRequested, Available::Present);
                    SideView {
                        abs: c.path(),
                        early: Some(c.hints()),
                        kind,
                        attributes,
                        literal_link,
                        comparison,
                    }
                })
            }
        };

        EntryView {
            index: idx,
            name: &slot.name,
            rel: &slot.rel,
            source,
            target,
            target_requested: le.target_kind != Available::NotRequested,
            comparison: le.comparison,
            paired_comparison: le
                .paired_comparison
                .as_deref()
                .map_or(Available::NotRequested, Available::Present),
            terminal_comparison: le
                .terminal_comparison
                .as_deref()
                .map_or(Available::NotRequested, Available::Present),
            omitted: le.omitted,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = EntryView<'a>> {
        (0..self.len()).map(move |i| self.entry(i))
    }

    pub fn default_descent(&self, idx: usize) -> Option<&'a ChildDescent<C>> {
        self.group.lanes[self.lane_pos].entries[idx].default_descent.as_ref()
    }
}

/// Mutable, demand-enrichable view of one participating lane inside [`ObservedGroup`].
///
/// Allows downstream sync layers (`EffectPolicy`) to enrich execution-only demands
/// (`literal_link`, `attributes`) on the SAME live [`AcquisitionCell`]s without
/// poisoning or leaking facts into any peer lane's masked view.
pub struct EnrichableLane<'a, C> {
    group: &'a mut ObservedGroup<C>,
    lane_pos: usize,
}

impl<C> EnrichableLane<'_, C> {
    pub fn lane(&self) -> usize {
        self.group.lanes[self.lane_pos].lane
    }

    pub fn relative(&self) -> &Path {
        &self.group.relative
    }

    pub fn sides(&self) -> Sides {
        self.group.lanes[self.lane_pos].sides
    }

    pub fn context(&self) -> &C {
        &self.group.lanes[self.lane_pos].context
    }

    pub fn source_route(&self) -> Option<&Arc<AdmittedRoute>> {
        self.group.source_route.as_ref()
    }

    pub fn target_route(&self) -> Option<&Arc<AdmittedRoute>> {
        self.group.lanes[self.lane_pos].target_route.as_ref()
    }

    pub fn len(&self) -> usize {
        self.group.lanes[self.lane_pos].entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn as_observed(&self) -> ObservedLane<'_, C> {
        ObservedLane {
            group: self.group,
            lane_pos: self.lane_pos,
        }
    }

    /// Copyable non-borrowing summary of an entry (avoids borrow conflicts across `enrich_*`).
    pub fn entry_summary(&self, idx: usize) -> EntrySummary {
        self.as_observed().entry_summary(idx)
    }

    pub fn entry(&self, idx: usize) -> EntryView<'_> {
        self.as_observed().entry(idx)
    }

    pub fn default_descent(&self, idx: usize) -> Option<&ChildDescent<C>> {
        self.group.lanes[self.lane_pos].entries[idx].default_descent.as_ref()
    }

    /// Enrich `literal_link` on the shared donor `AcquisitionCell` strictly for this lane.
    ///
    /// Cross-lane isolation contract:
    /// - Updates ONLY this lane's demand mask and link outcome slot.
    /// - A failed `read_link` never poisons this or any peer lane's `kind`/`attributes`.
    /// - A successful `read_link` stays `Available::NotRequested` in peer lanes.
    pub fn enrich_donor_link(&mut self, entry_idx: usize) -> Result<PathBuf, Arc<Error>> {
        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let counting = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Donor,
        };
        self.enrich_donor_link_using(entry_idx, &counting)
    }

    pub(crate) fn enrich_donor_link_using(&mut self, entry_idx: usize, acquire: &impl Acquire) -> Result<PathBuf, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.source.literal_link = true;
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match &slot.donor {
            DonorSlot::Cell(c) => Some(c),
            DonorSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
            DonorSlot::NotRequested => {
                let err = Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read symlink",
                    source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "donor observation was NotRequested"),
                });
                entry.source_link = Some(Err(err.clone()));
                return Err(err);
            }
            _ => None,
        };
        let Some(cell) = cell else {
            let err = Arc::new(Error::Io {
                path: slot.rel.clone(),
                operation: "read symlink",
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "donor entry absent"),
            });
            entry.source_link = Some(Err(err.clone()));
            return Err(err);
        };
        let outcome = cell.acquire_link(acquire);
        entry.source_link = Some(outcome.clone());
        outcome.map(|p| (*p).clone())
    }

    /// Enrich `attributes` on the shared donor `AcquisitionCell` strictly for this lane.
    ///
    /// TODO(bucket-c): Harmonize `NotRequested` return consistency across `EnrichableLane`:
    /// `enrich_donor_link` currently returns `Err(InvalidInput)` on `DonorSlot::NotRequested`,
    /// whereas `enrich_donor_attributes` returns `Ok(None)`. Consider making both return an
    /// explicit `NotRequested` error or unified result type once all callers migrate.
    pub fn enrich_donor_attributes(&mut self, entry_idx: usize) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let counting = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Donor,
        };
        self.enrich_donor_attributes_using(entry_idx, &counting)
    }

    pub(crate) fn enrich_donor_attributes_using(&mut self, entry_idx: usize, acquire: &impl Acquire) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.source.attributes = true;
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match &slot.donor {
            DonorSlot::Cell(c) => Some(c),
            DonorSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
            _ => None,
        };
        let Some(cell) = cell else {
            return Ok(None);
        };
        let outcome = cell.acquire_metadata(acquire);
        entry.source_meta = Some(outcome.clone());
        outcome.map(Some)
    }

    /// Enrich `literal_link` on this lane's target `AcquisitionCell`.
    pub fn enrich_target_link(&mut self, entry_idx: usize) -> Result<PathBuf, Arc<Error>> {
        let lane_id = self.group.lanes[self.lane_pos].lane;
        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let counting = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Target(lane_id),
        };
        self.enrich_target_link_using(entry_idx, &counting)
    }

    pub(crate) fn enrich_target_link_using(&mut self, entry_idx: usize, acquire: &impl Acquire) -> Result<PathBuf, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let lane_id = lane_data.lane;
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.target.literal_link = true;
        let slot = &self.group.slots[entry.slot_idx];
        let cell = slot.target(lane_id).and_then(|t| match t {
            TargetSlot::Cell(c) => Some(c),
            TargetSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
            _ => None,
        });
        let Some(cell) = cell else {
            let err = Arc::new(Error::Io {
                path: slot.rel.clone(),
                operation: "read symlink",
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "target entry absent"),
            });
            entry.target_link = Some(Err(err.clone()));
            return Err(err);
        };
        let outcome = cell.acquire_link(acquire);
        entry.target_link = Some(outcome.clone());
        outcome.map(|p| (*p).clone())
    }

    /// Enrich `attributes` on this lane's target `AcquisitionCell`.
    pub fn enrich_target_attributes(&mut self, entry_idx: usize) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        let lane_id = self.group.lanes[self.lane_pos].lane;
        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let counting = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Target(lane_id),
        };
        self.enrich_target_attributes_using(entry_idx, &counting)
    }

    pub(crate) fn enrich_target_attributes_using(&mut self, entry_idx: usize, acquire: &impl Acquire) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let lane_id = lane_data.lane;
        let entry = &mut lane_data.entries[entry_idx];
        entry.demand.target.attributes = true;
        let slot = &self.group.slots[entry.slot_idx];
        let cell = slot.target(lane_id).and_then(|t| match t {
            TargetSlot::Cell(c) => Some(c),
            TargetSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
            _ => None,
        });
        let Some(cell) = cell else {
            return Ok(None);
        };
        let outcome = cell.acquire_metadata(acquire);
        entry.target_meta = Some(outcome.clone());
        outcome.map(Some)
    }
}

/// Observe one directory across all participating lanes using a neutral [`ObservationPolicy`].
///
/// - Lists the donor directory at most once across all lanes with `sides.source == true`.
/// - Performs ZERO target `readdir`, ZERO target `lstat`, and ZERO leaf comparisons on
///   lanes with `sides.target == false`.
/// - Performs ZERO `lstat`s on entries pruned by borrowed `ObservationPolicy::names()`.
/// - Performs ZERO donor syscalls on declared entries with `source_requested == false`
///   or on `DirectoryInput::TargetCensus`.
/// - Isolates per-lane observation failures without poisoning healthy peers.
#[allow(clippy::too_many_arguments)]
pub fn observe_group<P: ObservationPolicy>(
    policy: &P,
    source_root: &Path,
    relative: &Path,
    source_route: Option<Arc<AdmittedRoute>>,
    lanes: Vec<GroupLaneRequest<'_, P::Context>>,
    input: &DirectoryInput,
    execution: Execution,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
) -> GroupObservation<P::Context> {
    let res_ref = Arc::clone(&resources);
    let physical = Physical::new(&res_ref);
    observe_group_using(
        policy,
        source_root,
        relative,
        source_route,
        lanes,
        input,
        execution,
        resources,
        counters,
        &physical,
    )
}

/// Observe one directory group with optional explicit phase-diagnostics attribution.
#[cfg(feature = "phase-diagnostics")]
#[allow(clippy::too_many_arguments)]
pub fn observe_group_with_phases<P: ObservationPolicy>(
    policy: &P,
    source_root: &Path,
    relative: &Path,
    source_route: Option<Arc<AdmittedRoute>>,
    lanes: Vec<GroupLaneRequest<'_, P::Context>>,
    input: &DirectoryInput,
    execution: Execution,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
    phases: Option<&diff_dirs_measure_phases::PhaseContext>,
) -> GroupObservation<P::Context> {
    let res_ref = Arc::clone(&resources);
    let worker_phases = crate::phase::worker(phases);
    let physical = Physical::with_phases(&res_ref, worker_phases.as_ref());
    observe_group_using(
        policy,
        source_root,
        relative,
        source_route,
        lanes,
        input,
        execution,
        resources,
        counters,
        &physical,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn observe_group_using<P: ObservationPolicy, A: Acquire>(
    policy: &P,
    source_root: &Path,
    relative: &Path,
    source_route: Option<Arc<AdmittedRoute>>,
    lanes: Vec<GroupLaneRequest<'_, P::Context>>,
    input: &DirectoryInput,
    execution: Execution,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
    acquire: &A,
) -> GroupObservation<P::Context> {
    let mut failed_lanes = Vec::new();
    if !normal_relative(relative) {
        let err = Arc::new(Error::Io {
            path: relative.to_owned(),
            operation: "validate directory",
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid relative directory path"),
        });
        for lane in lanes {
            failed_lanes.push(GroupLaneFailure {
                lane: lane.lane,
                stage: "validate_dir",
                relative: relative.to_owned(),
                error: err.clone(),
            });
        }
        return GroupObservation {
            group: ObservedGroup {
                relative: relative.to_owned(),
                source_route,
                slots: Vec::new(),
                lanes: Vec::new(),
                resources,
                counters,
            },
            failed_lanes,
        };
    }

    #[derive(Eq, PartialEq)]
    struct NativeName(OsString);

    impl Ord for NativeName {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            self.0.as_encoded_bytes().cmp(other.0.as_encoded_bytes())
        }
    }

    impl PartialOrd for NativeName {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    const SLOT_SOURCE_PRESENT: u8 = 0b0001;
    const SLOT_SOURCE_REQUESTED: u8 = 0b0010;
    const SLOT_TARGET_REQUESTED: u8 = 0b0100;
    const SLOT_IS_DECLARED_EXACT: u8 = 0b1000;

    let mut slots: Vec<LiveEntrySlot> = Vec::new();
    let mut slot_flags: Vec<u8> = Vec::new();
    let mut healthy_lanes: Vec<GroupLaneRequest<'_, P::Context>> = Vec::with_capacity(lanes.len());

    match input.for_directory(relative) {
        ResolvedDirectoryInput::Physical => {
            let any_source = lanes.iter().any(|l| l.sides.source);
            let any_target = lanes.iter().any(|l| l.sides.target);

            if !any_target {
                // Source-only fast path (e.g. `jw add` / `CreateDir` / `Expand`):
                // bypass `union_map: BTreeMap` completely — `listed_cells` is already sorted
                // by `as_encoded_bytes()`! Zero per-entry target vectors and zero pre-prune `PathBuf`s.
                let mut donor_items = Vec::new();
                let mut donor_err: Option<Arc<Error>> = None;
                if any_source {
                    let donor_dir = join_rel(source_root, relative);
                    let donor_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Donor,
                    };
                    match listed_cells(&donor_dir, &donor_acq) {
                        Ok(items) => donor_items = items,
                        Err(e) => donor_err = Some(Arc::new(e)),
                    }
                }
                for lane in lanes {
                    if lane.sides.source
                        && let Some(err) = &donor_err
                    {
                        failed_lanes.push(GroupLaneFailure {
                            lane: lane.lane,
                            stage: "read_dir(donor)",
                            relative: relative.to_owned(),
                            error: err.clone(),
                        });
                    } else {
                        // Source-only lane: ZERO target readdir!
                        healthy_lanes.push(lane);
                    }
                }
                slots.reserve(donor_items.len());
                slot_flags.reserve(donor_items.len());
                for (name, cell) in donor_items {
                    slots.push(LiveEntrySlot {
                        name,
                        rel: PathBuf::new(),
                        donor: DonorSlot::Cell(cell),
                        targets: Vec::new(),
                    });
                    slot_flags.push(SLOT_SOURCE_PRESENT | SLOT_SOURCE_REQUESTED | SLOT_TARGET_REQUESTED);
                }
            } else {
                struct PhysicalBuild {
                    donor: Option<Arc<AcquisitionCell>>,
                    targets: Vec<(usize, Arc<AcquisitionCell>)>,
                }

                let mut union_map: BTreeMap<NativeName, PhysicalBuild> = BTreeMap::new();
                let mut donor_err: Option<Arc<Error>> = None;
                if any_source {
                    let donor_dir = join_rel(source_root, relative);
                    let donor_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Donor,
                    };
                    match listed_cells(&donor_dir, &donor_acq) {
                        Ok(items) => {
                            for (name, cell) in items {
                                union_map.insert(
                                    NativeName(name),
                                    PhysicalBuild {
                                        donor: Some(cell),
                                        targets: Vec::new(),
                                    },
                                );
                            }
                        }
                        Err(e) => {
                            donor_err = Some(Arc::new(e));
                        }
                    }
                }

                for lane in lanes {
                    if lane.sides.source
                        && let Some(err) = &donor_err
                    {
                        failed_lanes.push(GroupLaneFailure {
                            lane: lane.lane,
                            stage: "read_dir(donor)",
                            relative: relative.to_owned(),
                            error: err.clone(),
                        });
                        continue;
                    }
                    if lane.sides.target {
                        let target_dir = join_rel(lane.target_root, relative);
                        let target_acq = CountingAcquire {
                            inner: acquire,
                            counters: &counters,
                            side: CountSide::Target(lane.lane),
                        };
                        match listed_cells(&target_dir, &target_acq) {
                            Ok(items) => {
                                for (name, cell) in items {
                                    match union_map.entry(NativeName(name)) {
                                        std::collections::btree_map::Entry::Vacant(v) => {
                                            v.insert(PhysicalBuild {
                                                donor: None,
                                                targets: vec![(lane.lane, cell)],
                                            });
                                        }
                                        std::collections::btree_map::Entry::Occupied(mut o) => {
                                            o.get_mut().targets.push((lane.lane, cell));
                                        }
                                    }
                                }
                                healthy_lanes.push(lane);
                            }
                            Err(e) => {
                                failed_lanes.push(GroupLaneFailure {
                                    lane: lane.lane,
                                    stage: "read_dir(target)",
                                    relative: relative.to_owned(),
                                    error: Arc::new(e),
                                });
                            }
                        }
                    } else {
                        // Source-only lane: ZERO target readdir!
                        healthy_lanes.push(lane);
                    }
                }

                slots.reserve(union_map.len());
                slot_flags.reserve(union_map.len());
                for (NativeName(name), build) in union_map {
                    let flags = SLOT_SOURCE_REQUESTED
                        | SLOT_TARGET_REQUESTED
                        | if build.donor.is_some() { SLOT_SOURCE_PRESENT } else { 0 };
                    let targets = build
                        .targets
                        .into_iter()
                        .map(|(lane_id, cell)| (lane_id, TargetSlot::Cell(cell)))
                        .collect();
                    slot_flags.push(flags);
                    slots.push(LiveEntrySlot {
                        name,
                        rel: PathBuf::new(),
                        donor: build.donor.map_or(DonorSlot::Absent, DonorSlot::Cell),
                        targets,
                    });
                }
            }
            if any_source {
                if healthy_lanes.iter().any(|l| l.sides.target) {
                    counters.record_donor_paired_listing();
                } else {
                    counters.record_donor_opaque_listing();
                }
            }
        }
        ResolvedDirectoryInput::Exact(declared_entries) => {
            let mut union_map: BTreeMap<NativeName, (bool, bool)> = BTreeMap::new();
            for decl in declared_entries {
                if !native_name(&decl.name) {
                    let err = Arc::new(Error::Io {
                        path: join_rel(relative, Path::new(&decl.name)),
                        operation: "validate declared entry",
                        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "declared name must be a single normal basename"),
                    });
                    for lane in lanes {
                        failed_lanes.push(GroupLaneFailure {
                            lane: lane.lane,
                            stage: "declared",
                            relative: relative.to_owned(),
                            error: err.clone(),
                        });
                    }
                    return GroupObservation {
                        group: ObservedGroup {
                            relative: relative.to_owned(),
                            source_route,
                            slots: Vec::new(),
                            lanes: Vec::new(),
                            resources,
                            counters,
                        },
                        failed_lanes,
                    };
                }
                union_map.insert(NativeName(decl.name.clone()), (decl.source_requested, decl.target_requested));
            }
            healthy_lanes = lanes;
            let target_lane_ids: Vec<usize> = healthy_lanes
                .iter()
                .filter(|l| l.sides.target)
                .map(|l| l.lane)
                .collect();

            slots.reserve(union_map.len());
            slot_flags.reserve(union_map.len());
            for (NativeName(name), (source_requested, target_requested)) in union_map {
                let donor = if source_requested {
                    DonorSlot::Deferred(None)
                } else {
                    // CRITICAL: `NotRequested` never performs any donor syscall!
                    DonorSlot::NotRequested
                };
                let targets = if target_requested {
                    target_lane_ids.iter().map(|&id| (id, TargetSlot::Deferred(None))).collect()
                } else {
                    Vec::new()
                };
                let mut flags = SLOT_IS_DECLARED_EXACT;
                if source_requested {
                    flags |= SLOT_SOURCE_REQUESTED;
                }
                if target_requested {
                    flags |= SLOT_TARGET_REQUESTED;
                }
                slot_flags.push(flags);
                slots.push(LiveEntrySlot {
                    name,
                    rel: PathBuf::new(),
                    donor,
                    targets,
                });
            }
        }
        ResolvedDirectoryInput::TargetCensus => {
            // Complete target-only census: ZERO donor readdir and ZERO donor lstat!
            let mut union_map: BTreeMap<NativeName, Vec<(usize, Arc<AcquisitionCell>)>> = BTreeMap::new();
            let single_target_fast_path = lanes.len() == 1 && lanes[0].sides.target;
            if single_target_fast_path {
                let lane = lanes.into_iter().next().expect("single lane");
                let target_dir = join_rel(lane.target_root, relative);
                let target_acq = CountingAcquire {
                    inner: acquire,
                    counters: &counters,
                    side: CountSide::Target(lane.lane),
                };
                match listed_cells(&target_dir, &target_acq) {
                    Ok(items) => {
                        let lane_id = lane.lane;
                        healthy_lanes.push(lane);
                        slots.reserve(items.len());
                        slot_flags.reserve(items.len());
                        for (name, cell) in items {
                            slot_flags.push(SLOT_TARGET_REQUESTED);
                            slots.push(LiveEntrySlot {
                                name,
                                rel: PathBuf::new(),
                                donor: DonorSlot::NotRequested,
                                targets: vec![(lane_id, TargetSlot::Cell(cell))],
                            });
                        }
                    }
                    Err(e) => {
                        failed_lanes.push(GroupLaneFailure {
                            lane: lane.lane,
                            stage: "read_dir(target)",
                            relative: relative.to_owned(),
                            error: Arc::new(e),
                        });
                    }
                }
            } else {
                for lane in lanes {
                    if !lane.sides.target {
                        failed_lanes.push(GroupLaneFailure {
                            lane: lane.lane,
                            stage: "target_census",
                            relative: relative.to_owned(),
                            error: Arc::new(Error::Io {
                                path: join_rel(lane.target_root, relative),
                                operation: "target census",
                                source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "target census requires a real target route"),
                            }),
                        });
                        continue;
                    }
                    let target_dir = join_rel(lane.target_root, relative);
                    let target_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Target(lane.lane),
                    };
                    match listed_cells(&target_dir, &target_acq) {
                        Ok(items) => {
                            for (name, cell) in items {
                                union_map.entry(NativeName(name)).or_default().push((lane.lane, cell));
                            }
                            healthy_lanes.push(lane);
                        }
                        Err(e) => {
                            failed_lanes.push(GroupLaneFailure {
                                lane: lane.lane,
                                stage: "read_dir(target)",
                                relative: relative.to_owned(),
                                error: Arc::new(e),
                            });
                        }
                    }
                }
                slots.reserve(union_map.len());
                slot_flags.reserve(union_map.len());
                for (NativeName(name), targets_vec) in union_map {
                    let targets = targets_vec
                        .into_iter()
                        .map(|(lane_id, cell)| (lane_id, TargetSlot::Cell(cell)))
                        .collect();
                    slot_flags.push(SLOT_TARGET_REQUESTED);
                    slots.push(LiveEntrySlot {
                        name,
                        rel: PathBuf::new(),
                        donor: DonorSlot::NotRequested,
                        targets,
                    });
                }
            }
        }
    }

    let donor_acq = CountingAcquire {
        inner: acquire,
        counters: &counters,
        side: CountSide::Donor,
    };
    let scratch = crate::recipe_acquire::Scratch::default();
    let mut live_lanes = Vec::with_capacity(healthy_lanes.len());

    for lane_req in healthy_lanes {
        let lane = lane_req.lane;
        let sides = lane_req.sides;
        let ctx = lane_req.context;
        let target_root = lane_req.target_root;
        let target_acq = CountingAcquire {
            inner: acquire,
            counters: &counters,
            side: CountSide::Target(lane),
        };

        // Stage 1: pre-stat borrowed `&OsStr` admission (ZERO stats & ZERO PathBuf allocations on pruned names!).
        let mut admitted_slots: Vec<usize> = Vec::new();
        let mut pruned_names = 0usize;

        for (slot_idx, slot) in slots.iter().enumerate() {
            let flags = slot_flags[slot_idx];
            let is_declared = (flags & SLOT_IS_DECLARED_EXACT) != 0;
            let src_req = sides.source && (flags & SLOT_SOURCE_REQUESTED) != 0;
            let tgt_req = sides.target && (flags & SLOT_TARGET_REQUESTED) != 0;
            let src_present = sides.source && (flags & SLOT_SOURCE_PRESENT) != 0;
            let target_slot = if sides.target { slot.target(lane) } else { None };
            let tgt_present = !is_declared && target_slot.is_some();

            if is_declared {
                if !src_req && !tgt_req {
                    continue;
                }
            } else if !src_present && !tgt_present {
                continue;
            }

            let source_state = if is_declared {
                if src_req {
                    EarlySidePresence::Requested
                } else {
                    EarlySidePresence::NotRequested
                }
            } else if (flags & SLOT_SOURCE_REQUESTED) == 0 {
                EarlySidePresence::NotRequested
            } else if src_present {
                EarlySidePresence::Present
            } else {
                EarlySidePresence::Absent
            };

            let target_state = if is_declared {
                if tgt_req {
                    EarlySidePresence::Requested
                } else {
                    EarlySidePresence::NotRequested
                }
            } else if tgt_present {
                EarlySidePresence::Present
            } else {
                EarlySidePresence::Absent
            };

            let presence = SidePresence {
                source: src_present,
                target: tgt_present,
                source_requested: src_req,
                target_requested: tgt_req,
                source_state,
                target_state,
            };
            let early = EarlyHints {
                source: if sides.source {
                    match &slot.donor {
                        DonorSlot::Cell(c) => Some(c.hints()),
                        _ => None,
                    }
                } else {
                    None
                },
                target: target_slot.and_then(|t| match t {
                    TargetSlot::Cell(c) => Some(c.hints()),
                    _ => None,
                }),
            };

            if policy.names(&ctx, relative, &slot.name, presence, early) == NameAdmission::Prune {
                pruned_names += 1;
                continue;
            }
            admitted_slots.push(slot_idx);
        }

        // Materialize `slot.rel` ONLY for entries admitted by `policy.names()`, and resolve any
        // deferred declared slots ONCE before parallel/sequential evaluation.
        let mut deferred_failure: Option<GroupLaneFailure> = None;
        for &slot_idx in &admitted_slots {
            let slot = &mut slots[slot_idx];
            if slot.rel.as_os_str().is_empty() {
                slot.rel = if relative.as_os_str().is_empty() {
                    PathBuf::from(&slot.name)
                } else {
                    relative.join(&slot.name)
                };
            }
            if sides.source
                && let DonorSlot::Deferred(resolved) = &mut slot.donor
            {
                let res = resolved.get_or_insert_with(|| lookup_optional(&join_rel(source_root, &slot.rel), &donor_acq));
                if let Err(err) = res {
                    deferred_failure = Some(GroupLaneFailure {
                        lane,
                        stage: "lstat(donor)",
                        relative: slot.rel.clone(),
                        error: err.clone(),
                    });
                    break;
                }
            }
            if sides.target
                && let Some((_, TargetSlot::Deferred(resolved))) = slot.targets.iter_mut().find(|(id, _)| *id == lane)
            {
                let rel = &slot.rel;
                let res = resolved.get_or_insert_with(|| lookup_optional(&join_rel(target_root, rel), &target_acq));
                if let Err(err) = res {
                    deferred_failure = Some(GroupLaneFailure {
                        lane,
                        stage: "lstat(target)",
                        relative: rel.clone(),
                        error: err.clone(),
                    });
                    break;
                }
            }
        }
        if let Some(fail) = deferred_failure {
            failed_lanes.push(fail);
            continue;
        }

        // Stage 2 & 3: kind resolution, `shape()`, demanded acquisition, and recipe comparison.
        // Because `ObservationPolicy` is `Sync` and `AcquisitionCell` is thread-safe,
        // within-group evaluation can run in parallel when `execution == Execution::Parallel`.
        let results: Vec<Result<LiveLaneEntry<P::Context>, GroupLaneFailure>> =
            indexed_map(&admitted_slots, execution, |&slot_idx| {
                let slot = &slots[slot_idx];
                let flags = slot_flags[slot_idx];
                let target_not_requested = (flags & SLOT_IS_DECLARED_EXACT) != 0 && (flags & SLOT_TARGET_REQUESTED) == 0;
                evaluate_lane_slot(
                    policy,
                    &ctx,
                    lane,
                    sides,
                    relative,
                    slot_idx,
                    slot,
                    target_not_requested,
                    &donor_acq,
                    &target_acq,
                    &counters,
                    &scratch,
                )
            });

        let mut lane_entries = Vec::with_capacity(results.len());
        let mut lane_err = None;
        for res in results {
            match res {
                Ok(entry) => lane_entries.push(entry),
                Err(fail) => {
                    lane_err = Some(fail);
                    break;
                }
            }
        }

        if let Some(fail) = lane_err {
            failed_lanes.push(fail);
        } else {
            live_lanes.push(LiveLaneData {
                lane,
                sides,
                context: ctx,
                target_route: lane_req.target_route,
                entries: lane_entries,
                pruned_names,
            });
        }
    }

    let mut group = ObservedGroup {
        relative: relative.to_owned(),
        source_route,
        slots,
        lanes: live_lanes,
        resources,
        counters,
    };

    let mut invalid_lanes: Vec<(usize, Error)> = Vec::new();
    for lane_idx in 0..group.lanes.len() {
        let lane_id = group.lanes[lane_idx].lane;
        if let Some(view) = group.lane(lane_id)
            && let Err(err) = policy.validate_lane(&view)
        {
            invalid_lanes.push((lane_id, err));
        }
    }
    if !invalid_lanes.is_empty() {
        for (lane_id, err) in invalid_lanes {
            group.lanes.retain(|l| l.lane != lane_id);
            failed_lanes.push(GroupLaneFailure {
                lane: lane_id,
                stage: "validate",
                relative: relative.to_owned(),
                error: Arc::new(err),
            });
        }
    }

    GroupObservation { group, failed_lanes }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_lane_slot<P: ObservationPolicy, A: Acquire>(
    policy: &P,
    ctx: &P::Context,
    lane: usize,
    sides: Sides,
    relative: &Path,
    slot_idx: usize,
    slot: &LiveEntrySlot,
    target_not_requested: bool,
    donor_acq: &CountingAcquire<'_, A>,
    target_acq: &CountingAcquire<'_, A>,
    counters: &ObservationCounters,
    scratch: &crate::recipe_acquire::Scratch,
) -> Result<LiveLaneEntry<P::Context>, GroupLaneFailure> {
    let donor_cell: Option<&Arc<AcquisitionCell>> = if sides.source {
        match &slot.donor {
            DonorSlot::Cell(c) => Some(c),
            DonorSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
            _ => None,
        }
    } else {
        None
    };

    let target_cell: Option<&Arc<AcquisitionCell>> = if sides.target {
        slot.target(lane).and_then(|t| match t {
            TargetSlot::Cell(c) => Some(c),
            TargetSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
            _ => None,
        })
    } else {
        None
    };

    let early = EarlyHints {
        source: donor_cell.map(|c| c.hints()),
        target: target_cell.map(|c| c.hints()),
    };

    let source_kind: SourceObservation<Available<Kind>> = if !sides.source {
        match &slot.donor {
            DonorSlot::NotRequested => SourceObservation::NotRequested,
            _ => SourceObservation::Observed(Available::Absent),
        }
    } else {
        match &slot.donor {
            DonorSlot::NotRequested => SourceObservation::NotRequested,
            DonorSlot::Absent | DonorSlot::Deferred(Some(Ok(None))) => SourceObservation::Observed(Available::Absent),
            _ => match donor_cell {
                Some(cell) => match cell.kind(donor_acq) {
                    Ok((k, _)) => SourceObservation::Observed(Available::Present(k)),
                    Err(e) => {
                        return Err(GroupLaneFailure {
                            lane,
                            stage: "lstat(donor)",
                            relative: slot.rel.clone(),
                            error: e,
                        });
                    }
                },
                None => SourceObservation::Observed(Available::Absent),
            },
        }
    };

    let target_kind: Available<Kind> = if target_not_requested {
        Available::NotRequested
    } else if !sides.target {
        Available::Absent
    } else {
        match target_cell {
            Some(cell) => match cell.kind(target_acq) {
                Ok((k, _)) => Available::Present(k),
                Err(e) => {
                    return Err(GroupLaneFailure {
                        lane,
                        stage: "lstat(target)",
                        relative: slot.rel.clone(),
                        error: e,
                    });
                }
            },
            None => Available::Absent,
        }
    };

    // Stage 2: post-kind `shape()`.
    let shape_decision = policy
        .shape(
            ctx,
            ShapeInput {
                lane,
                parent_rel: relative,
                name: &slot.name,
                source_kind,
                target_kind,
                early,
            },
        )
        .map_err(|e| GroupLaneFailure {
            lane,
            stage: "shape",
            relative: slot.rel.clone(),
            error: Arc::new(Error::Refused {
                path: slot.rel.clone(),
                source: Box::new(e),
            }),
        })?;

    let mut demand = shape_decision.demands;
    let src_k = match source_kind {
        SourceObservation::Observed(Available::Present(k)) => Some(k),
        _ => None,
    };
    let tgt_k = target_kind.present();

    let recipe_opt = match shape_decision.assessment {
        Assessment::Omit => None,
        Assessment::Compare(recipe) => Some(recipe),
    };

    // Determine whether a compatible leaf comparison is required.
    let compatible_leaves = recipe_opt.is_some()
        && matches!((src_k, tgt_k), (Some(Kind::File), Some(Kind::File)) | (Some(Kind::Symlink), Some(Kind::Symlink)));

    let mut effective_demand = demand;
    if let Some(recipe) = recipe_opt
        && compatible_leaves
    {
        let prod_shape = Shape {
            source: match src_k {
                Some(k) => SourceObservation::Observed(Available::Present(k)),
                None => SourceObservation::Observed(Available::Absent),
            },
            target: tgt_k,
        };
        let recipe_demand = recipe.demand(prod_shape);
        effective_demand = effective_demand.union(recipe_demand);
        demand = effective_demand;
    }

    // Stage 3: acquire demanded metadata and links (sharing donor cells!).
    let mut source_meta = None;
    let mut source_link = None;
    let mut target_meta = None;
    let mut target_link = None;

    if effective_demand.source.attributes
        && let Some(cell) = donor_cell
    {
        let meta = cell.acquire_metadata(donor_acq).map_err(|e| GroupLaneFailure {
            lane,
            stage: "lstat(donor)",
            relative: slot.rel.clone(),
            error: e,
        })?;
        source_meta = Some(Ok(meta));
    }

    if effective_demand.target.attributes
        && let Some(cell) = target_cell
    {
        let meta = cell.acquire_metadata(target_acq).map_err(|e| GroupLaneFailure {
            lane,
            stage: "lstat(target)",
            relative: slot.rel.clone(),
            error: e,
        })?;
        target_meta = Some(Ok(meta));
    }

    if effective_demand.source.literal_link
        && src_k == Some(Kind::Symlink)
        && let Some(cell) = donor_cell
    {
        let link = cell.acquire_link(donor_acq).map_err(|e| GroupLaneFailure {
            lane,
            stage: "read_link(donor)",
            relative: slot.rel.clone(),
            error: e,
        })?;
        source_link = Some(Ok(link));
    }

    if effective_demand.target.literal_link
        && tgt_k == Some(Kind::Symlink)
        && let Some(cell) = target_cell
    {
        let link = cell.acquire_link(target_acq).map_err(|e| GroupLaneFailure {
            lane,
            stage: "read_link(target)",
            relative: slot.rel.clone(),
            error: e,
        })?;
        target_link = Some(Ok(link));
    }

    // Evaluate comparison recipe ONLY for compatible leaves when Assessment::Compare.
    let mut source_comparison = None;
    let mut target_comparison = None;
    let mut paired_comparison = None;
    let mut terminal_comparison = None;

    let (omitted, comparison) = match recipe_opt {
        None => (true, Comparison::NotAssessed),
        Some(recipe) => {
            if matches!(source_kind, SourceObservation::NotRequested) {
                (false, Comparison::NotAssessed)
            } else if src_k == Some(Kind::Other) || tgt_k == Some(Kind::Other) {
                (
                    false,
                    Comparison::Unsupported {
                        code: crate::comparison::UNSUPPORTED_PHYSICAL_KIND,
                    },
                )
            } else if src_k == Some(Kind::Directory) && tgt_k == Some(Kind::Directory) {
                (false, Comparison::Equal)
            } else if compatible_leaves {
                counters.record_comparison(lane);
                let scell = donor_cell.expect("compatible leaf has donor cell");
                let tcell = target_cell.expect("compatible leaf has target cell");
                let prod_shape = Shape {
                    source: SourceObservation::Observed(Available::Present(src_k.expect("present"))),
                    target: tgt_k,
                };
                let mut runtime = EntryRuntime {
                    terminal_comparison: None,
                    paired_comparison: None,
                    source: Some(LiveFacts {
                        comparison: None,
                        early: scell.hints(),
                        kind: src_k.expect("present"),
                        origin: FactOrigin::AcquiredMetadata,
                        attributes: source_meta.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
                        literal_link: source_link.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
                    }),
                    target: Some(LiveFacts {
                        comparison: None,
                        early: tcell.hints(),
                        kind: tgt_k.expect("present"),
                        origin: FactOrigin::AcquiredMetadata,
                        attributes: target_meta.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
                        literal_link: target_link.as_ref().and_then(|r| r.as_ref().ok()).cloned(),
                    }),
                    demand: effective_demand,
                };
                let compared = crate::recipe_acquire::assess(
                    recipe,
                    prod_shape,
                    &mut runtime,
                    scell,
                    tcell,
                    scratch,
                    scell.path(),
                    tcell.path(),
                    donor_acq.inner,
                )
                .map_err(|e| GroupLaneFailure {
                    lane,
                    stage: "compare",
                    relative: slot.rel.clone(),
                    error: e,
                })?;
                source_comparison = runtime.source.and_then(|s| s.comparison);
                target_comparison = runtime.target.and_then(|t| t.comparison);
                paired_comparison = runtime.paired_comparison;
                terminal_comparison = runtime.terminal_comparison;
                (false, compared)
            } else {
                // One-sided entry or type collision: structural difference with 0 leaf comparisons!
                (false, Comparison::Different)
            }
        }
    };

    Ok(LiveLaneEntry {
        slot_idx,
        demand,
        source_kind,
        target_kind,
        source_meta,
        source_link,
        target_meta,
        target_link,
        source_comparison,
        target_comparison,
        paired_comparison,
        terminal_comparison,
        comparison,
        omitted,
        default_descent: shape_decision.default_descent,
    })
}

fn listed_cells(path: &Path, acquire: &impl Acquire) -> Result<Vec<(OsString, Arc<AcquisitionCell>)>, Error> {
    let mut entries: Vec<_> = acquire
        .list(path)?
        .into_iter()
        .map(|e| (e.file_name(), Arc::new(AcquisitionCell::listed(e))))
        .collect();
    entries.sort_unstable_by(|a, b| a.0.as_encoded_bytes().cmp(b.0.as_encoded_bytes()));
    if entries.windows(2).any(|p| p[0].0 == p[1].0) {
        return Err(Error::io(
            path.to_owned(),
            "read directory entry",
            std::io::Error::new(std::io::ErrorKind::InvalidData, "duplicate physical listing name"),
        ));
    }
    Ok(entries)
}

fn lookup_optional(path: &Path, acquire: &impl Acquire) -> Result<Option<Arc<AcquisitionCell>>, Arc<Error>> {
    match acquire.path_metadata(path) {
        Ok(metadata) => Ok(Some(Arc::new(AcquisitionCell::lookup(path.to_owned(), Arc::new(metadata))))),
        Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(Arc::new(err)),
    }
}

fn join_rel(root: &Path, rel: &Path) -> PathBuf {
    if rel.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}

fn indexed_map<T: Sync, R: Send>(items: &[T], execution: Execution, f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    #[cfg(feature = "parallel")]
    if execution == Execution::Parallel && items.len() > 1 {
        use rayon::prelude::*;
        return items.par_iter().map(f).collect();
    }
    let _ = execution;
    items.iter().map(f).collect()
}
