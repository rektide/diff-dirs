//! Neutral, sync-free observation policy and live shared-cell observation group.
//!
//! Compile-time isolation guarantee: this module has ZERO dependency on `transfer/sync`,
//! `Action`, `InstallAuthority`, `RemovalAuthority`, or filesystem mutation types.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::{self, Debug};
use std::fs::Metadata;
use std::ops::Bound;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use diff_dirs_tree_observe as observe;

use crate::acquire::{
    Acquire, AcquisitionCell, EntryRuntime, LiveFacts, Physical, union_xattr_namespace,
};
use crate::epoch::AdmittedRoute;
use crate::selection::{native_name, normal_relative};
use crate::{
    Comparison, ComparisonRecipe, Demand, EarlyFacts, Error, Execution, FactOrigin,
    FileComparisonFacts, Kind, ObservationResources, PairComparisonFacts, RecipeTerminal, Shape,
    SideDemands,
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
    pub const BOTH: Self = Self {
        source: true,
        target: true,
    };
    pub const SOURCE_ONLY: Self = Self {
        source: true,
        target: false,
    };
    pub const TARGET_ONLY: Self = Self {
        source: false,
        target: true,
    };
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
    /// Donor root path, or empty (`""`) when bound via peer-only `Walker::bind_peers`.
    /// Prefer [`Self::donor_root`] when a policy handles both paired and peer-only walks.
    pub source_root: &'a Path,
    pub target_root: &'a Path,
    /// Donor root kind when a donor root was bound and exists on disk; `None` when absent
    /// or in a peer-only walk. Inspect [`Self::source`] to distinguish
    /// [`SourceObservation::NotRequested`] (peer-only) from [`SourceObservation::Observed`]`(None)` (absent).
    pub source_kind: Option<Kind>,
    pub target_kind: Option<Kind>,
    pub source_metadata: Option<&'a Metadata>,
    pub target_metadata: Option<&'a Metadata>,
    /// Explicit donor observation state: [`SourceObservation::Observed`] for donor-to-target
    /// bindings, or [`SourceObservation::NotRequested`] for peer-only bindings (zero donor probes).
    pub source: SourceObservation<Option<Kind>>,
}

impl<'a> RootBinding<'a> {
    /// Returns `true` when this binding originates from a peer-only walk with no donor root.
    pub fn is_peer_only(&self) -> bool {
        self.source.is_not_requested()
    }

    /// Returns the bound donor root path, or `None` in peer-only mode.
    pub fn donor_root(&self) -> Option<&'a Path> {
        if self.source.is_not_requested() {
            None
        } else {
            Some(self.source_root)
        }
    }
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
    fn bind_root(&self, root: RootBinding<'_>)
    -> Result<RootAdmission<Self::Context>, PolicyError>;

    /// Stage 1: pre-stat name admission on strictly borrowed `&Path` and `&OsStr`
    /// (zero allocations on pruned subtrees).
    fn names(
        &self,
        _ctx: &Self::Context,
        _parent: &Path,
        _name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        NameAdmission::Observe
    }

    /// Stage 2: post-kind comparison recipe, fact demands, and optional default descent
    /// before demanded metadata/comparison I/O.
    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError>;

    /// Optional post-observation per-lane validation hook executed inside `observe_group`
    /// (allowing parallel prefetch workers to run read-only entry checks outside the prefetch lock).
    fn validate_lane(&self, _lane: &ObservedLane<'_, Self::Context>) -> Result<(), Error> {
        Ok(())
    }

    /// Optional fixed [`ComparisonRecipe`] used uniformly by this policy for all assessed
    /// compatible leaves, or `None` if the policy may vary recipes per entry.
    fn fixed_recipe(&self) -> Option<ComparisonRecipe> {
        None
    }

    /// Optional stable behavioral descriptor of this observation policy for checkpoint
    /// drift detection across pause/resume (`None` by default; callers with custom
    /// policies may also bind `SyncStreamConfig::with_policy_identity`).
    fn policy_descriptor(&self) -> Option<String> {
        None
    }
}

impl<P: ObservationPolicy + ?Sized> ObservationPolicy for &P {
    type Context = P::Context;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
        (**self).bind_root(root)
    }

    fn names(
        &self,
        ctx: &Self::Context,
        parent: &Path,
        name: &OsStr,
        presence: SidePresence,
        early: EarlyHints,
    ) -> NameAdmission {
        (**self).names(ctx, parent, name, presence, early)
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        (**self).shape(ctx, input)
    }

    fn validate_lane(&self, lane: &ObservedLane<'_, Self::Context>) -> Result<(), Error> {
        (**self).validate_lane(lane)
    }

    fn fixed_recipe(&self) -> Option<ComparisonRecipe> {
        (**self).fixed_recipe()
    }

    fn policy_descriptor(&self) -> Option<String> {
        (**self).policy_descriptor()
    }
}

/// Default zero-boilerplate observation policy: observes everything using a
/// [`ComparisonRecipe`] (defaulting to [`ComparisonRecipe::stat_key()`]), descending
/// into paired directories (and optionally one-sided directories).
#[derive(Clone, Copy, Debug)]
pub struct ObserveAll {
    pub descend_one_sided: bool,
    pub recipe: ComparisonRecipe,
    pub xattrs: Option<observe::XattrNamespace>,
}

impl Default for ObserveAll {
    fn default() -> Self {
        Self {
            descend_one_sided: false,
            recipe: ComparisonRecipe::stat_key(),
            xattrs: None,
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
            xattrs: None,
        }
    }

    pub fn with_recipe(mut self, recipe: ComparisonRecipe) -> Self {
        self.recipe = recipe;
        self
    }

    pub fn with_xattrs(mut self, ns: observe::XattrNamespace) -> Self {
        self.xattrs = Some(ns);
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
        let src_dir = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        );
        let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
        let src_present = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(_))
        );
        let tgt_present = matches!(input.target_kind, Available::Present(_));

        let demands = SideDemands {
            source: Demand {
                attributes: src_present,
                literal_link: false,
                xattrs: if src_present { self.xattrs } else { None },
            },
            target: Demand {
                attributes: tgt_present,
                literal_link: false,
                xattrs: if tgt_present { self.xattrs } else { None },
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

    fn fixed_recipe(&self) -> Option<ComparisonRecipe> {
        Some(self.recipe)
    }

    fn policy_descriptor(&self) -> Option<String> {
        let id = self.recipe.identity();
        Some(format!(
            "diff-dirs.observe-all.v1:one_sided={}:xattrs={:?}:recipe={}:v{}:{:?}",
            self.descend_one_sided, self.xattrs, id.family, id.version, id.parameters
        ))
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

/// Authority role of an entry declared inside [`DeclaredDirectory::Focused`].
///
/// Separates a **routing-only prefix** (used solely to navigate to a deeper focused
/// endpoint or reopened physical subtree) from a **requested endpoint**.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeclaredRole {
    /// A requested endpoint subject to normal observation and policy authority.
    #[default]
    Endpoint,
    /// A structural routing-only prefix navigating to a deeper focused region.
    ///
    /// Routing-only prefixes never authorize deleting unlisted siblings, replacing
    /// a blocking non-directory leaf, or unconditionally creating empty directories
    /// when deeper endpoints perform zero writes.
    RouteOnly,
}

/// One entry in a [`DeclaredDirectory::Focused`] directory with an explicit [`DeclaredRole`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusedEntry {
    pub entry: DeclaredEntry,
    pub role: DeclaredRole,
}

impl FocusedEntry {
    pub fn endpoint(
        name: impl Into<OsString>,
        source_requested: bool,
        target_requested: bool,
    ) -> Self {
        Self {
            entry: DeclaredEntry {
                name: name.into(),
                source_requested,
                target_requested,
            },
            role: DeclaredRole::Endpoint,
        }
    }

    pub fn route_only(
        name: impl Into<OsString>,
        source_requested: bool,
        target_requested: bool,
    ) -> Self {
        Self {
            entry: DeclaredEntry {
                name: name.into(),
                source_requested,
                target_requested,
            },
            role: DeclaredRole::RouteOnly,
        }
    }
}

/// Per-directory input mode inside a [`DirectoryInput::Manifest`].
///
/// # Honest Focused-Traversal Pricing and Coverage Boundaries
///
/// Focused traversal (`Exact`, `Focused`, `PhysicalShallow`, `PhysicalSubtree`)
/// prices work as:
/// `routing + exact lookups + reopened physical listings + requested evidence/effects`.
///
/// Selecting a focused manifest **never** proves whole-tree `O(dirty)` equivalence
/// across unvisited regions:
/// - Unmentioned siblings and unvisited subtrees are *out of question*, not proven clean.
/// - Changes on any receiver outside the focus (for example, an extra file acquired by
///   receiver `B` outside a donor-derived dirty list) remain unobserved unless that
///   region is entered.
/// - Reopening a directory via [`Self::PhysicalShallow`] or [`Self::PhysicalSubtree`]
///   enumerates that physical directory in full (and for `PhysicalSubtree`, all
///   unmentioned descendants until a deeper explicit manifest entry overrides inheritance).
/// - Callers claiming full-tree satisfaction must independently account for changes on
///   each side, membership/policy changes, deletions, and both ends of moves from a
///   valid baseline — or widen the focus and treat unvisited regions as unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeclaredDirectory {
    /// Exact declared names (no `readdir` on unlisted names; implicit [`DeclaredRole::Endpoint`]).
    Exact(Vec<DeclaredEntry>),
    /// Complete target-only census (`readdir` on target only, 0 donor syscalls).
    TargetCensus,
    /// Exact declared names with explicit per-entry [`DeclaredRole`] (`Endpoint` vs
    /// `RouteOnly`), performing zero `readdir` calls on unlisted names.
    Focused(Vec<FocusedEntry>),
    /// Reopens physical enumeration (`readdir`) for **this directory level only**;
    /// unmentioned descendants fall back to `Exact(&[])`.
    PhysicalShallow,
    /// Reopens physical enumeration (`readdir`) for **this directory and all unmentioned
    /// descendants**; any deeper explicit entry in [`DirectoryInput::Manifest`] overrides
    /// inheritance from that deeper prefix downward via nearest-mapped-ancestor lookup.
    PhysicalSubtree,
}

/// Validation error returned when constructing a [`DirectoryManifest`] with a
/// non-canonical, unsafe, or conflicting relative directory key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryManifestError {
    path: PathBuf,
    reason: &'static str,
}

impl DirectoryManifestError {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reason(&self) -> &'static str {
        self.reason
    }
}

impl fmt::Display for DirectoryManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid directory manifest key {:?}: {}",
            self.path, self.reason
        )
    }
}

impl std::error::Error for DirectoryManifestError {}

fn validate_manifest_key(path: &Path) -> Result<(), DirectoryManifestError> {
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err(DirectoryManifestError {
            path: path.to_path_buf(),
            reason: "manifest key must not contain NUL bytes",
        });
    }
    let mut rebuilt = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => rebuilt.push(seg),
            Component::CurDir => {
                return Err(DirectoryManifestError {
                    path: path.to_path_buf(),
                    reason: "manifest key must not contain '.' components",
                });
            }
            Component::ParentDir => {
                return Err(DirectoryManifestError {
                    path: path.to_path_buf(),
                    reason: "manifest key must not contain '..' components",
                });
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(DirectoryManifestError {
                    path: path.to_path_buf(),
                    reason: "manifest key must be a relative path without root or prefix",
                });
            }
        }
    }
    if rebuilt.as_os_str() != path.as_os_str() {
        return Err(DirectoryManifestError {
            path: path.to_path_buf(),
            reason: "manifest key must be canonical (no redundant separators, trailing slashes, or embedded '.')",
        });
    }
    Ok(())
}

/// Immutable, shared, canonical-key directory manifest bound into [`DirectoryInput::Manifest`]
/// and live [`ObservedGroup`] instances.
///
/// Every key is validated at construction to be a canonical normal relative path (`""` for
/// the root, or `Component::Normal` segments joined without `.`, `..`, root/prefix, NUL
/// bytes, redundant separators, or trailing slashes). That invariant guarantees Rust's
/// component-wise [`Path`] ordering makes `BTreeMap::range((Included(q), Unbounded))`
/// yield the exact contiguous `starts_with(q)` interval (self first, then strict descendants).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryManifest(Arc<BTreeMap<PathBuf, DeclaredDirectory>>);

impl DirectoryManifest {
    /// Construct an empty manifest.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Validate every key in `entries` and wrap the map in an immutable shared handle
    /// without reallocating the map.
    pub fn try_new(
        entries: BTreeMap<PathBuf, DeclaredDirectory>,
    ) -> Result<Self, DirectoryManifestError> {
        for key in entries.keys() {
            validate_manifest_key(key)?;
        }
        Ok(Self(Arc::new(entries)))
    }

    /// Validate keys and construct a manifest from `(path, mode)` entries, rejecting
    /// non-canonical keys and conflicting duplicate keys.
    pub fn from_entries(
        entries: impl IntoIterator<Item = (PathBuf, DeclaredDirectory)>,
    ) -> Result<Self, DirectoryManifestError> {
        let mut map = BTreeMap::new();
        for (key, dir) in entries {
            validate_manifest_key(&key)?;
            if let Some(existing) = map.get(&key) {
                if existing != &dir {
                    return Err(DirectoryManifestError {
                        path: key,
                        reason: "conflicting duplicate manifest key",
                    });
                }
                continue;
            }
            map.insert(key, dir);
        }
        Ok(Self(Arc::new(map)))
    }

    /// Infallible convenience wrapper over [`Self::try_new`] for callers with known-canonical keys.
    ///
    /// # Panics
    /// Panics if any key fails canonical relative path validation.
    pub fn new(entries: BTreeMap<PathBuf, DeclaredDirectory>) -> Self {
        Self::try_new(entries).unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, path: &Path) -> Option<&DeclaredDirectory> {
        self.0.get(path)
    }

    pub fn iter(&self) -> std::collections::btree_map::Iter<'_, PathBuf, DeclaredDirectory> {
        self.0.iter()
    }

    pub fn entries(&self) -> &BTreeMap<PathBuf, DeclaredDirectory> {
        self.0.as_ref()
    }
}

impl TryFrom<BTreeMap<PathBuf, DeclaredDirectory>> for DirectoryManifest {
    type Error = DirectoryManifestError;

    fn try_from(entries: BTreeMap<PathBuf, DeclaredDirectory>) -> Result<Self, Self::Error> {
        Self::try_new(entries)
    }
}

#[inline]
fn declared_dir_asks(dir: &DeclaredDirectory) -> bool {
    match dir {
        DeclaredDirectory::Exact(v) => !v.is_empty(),
        DeclaredDirectory::Focused(v) => !v.is_empty(),
        DeclaredDirectory::PhysicalShallow
        | DeclaredDirectory::PhysicalSubtree
        | DeclaredDirectory::TargetCensus => true,
    }
}

fn manifest_parent_inherits_physical_subtree(
    map: &BTreeMap<PathBuf, DeclaredDirectory>,
    rel: &Path,
) -> bool {
    let mut ancestor = rel.parent();
    while let Some(anc) = ancestor {
        if let Some(dir) = map.get(anc) {
            return matches!(dir, DeclaredDirectory::PhysicalSubtree);
        }
        ancestor = anc.parent();
    }
    false
}

pub(crate) fn manifest_allows_collapse_with_parent(
    map: &BTreeMap<PathBuf, DeclaredDirectory>,
    q: &Path,
    parent_inherits: impl FnOnce() -> bool,
) -> bool {
    let mut iter = map.range::<Path, _>((Bound::Included(q), Bound::Unbounded));
    let Some((first_k, first_v)) = iter.next() else {
        return parent_inherits();
    };
    manifest_query_metrics::record_collapse_row_visit();
    if !first_k.starts_with(q) {
        return parent_inherits();
    }
    let is_subtree = matches!(first_v, DeclaredDirectory::PhysicalSubtree);
    let allowed = if first_k.as_path() == q {
        is_subtree
    } else {
        is_subtree && parent_inherits()
    };
    if !allowed {
        return false;
    }
    for (k, v) in iter {
        manifest_query_metrics::record_collapse_row_visit();
        if !k.starts_with(q) {
            break;
        }
        if !matches!(v, DeclaredDirectory::PhysicalSubtree) {
            return false;
        }
    }
    true
}

pub(crate) fn manifest_has_requested_descendants_with_parent(
    map: &BTreeMap<PathBuf, DeclaredDirectory>,
    q: &Path,
    parent_inherits: impl FnOnce() -> bool,
) -> bool {
    let mut iter = map.range::<Path, _>((Bound::Included(q), Bound::Unbounded));
    let Some((first_k, first_v)) = iter.next() else {
        return parent_inherits();
    };
    manifest_query_metrics::record_requested_row_visit();
    if !first_k.starts_with(q) {
        return parent_inherits();
    }
    let asks = declared_dir_asks(first_v);
    let requested = if first_k.as_path() == q {
        asks
    } else {
        asks || parent_inherits()
    };
    if requested {
        return true;
    }
    for (k, v) in iter {
        manifest_query_metrics::record_requested_row_visit();
        if !k.starts_with(q) {
            break;
        }
        if declared_dir_asks(v) {
            return true;
        }
    }
    false
}

/// Authority source bound once onto an [`ObservedGroup`] so slot predicates can be
/// evaluated lazily on demand without per-slot sweeps or detached-input drift.
enum ManifestAuthority {
    Unrestricted,
    Restricted,
    Bound {
        manifest: DirectoryManifest,
        parent_inherits_physical_subtree: bool,
    },
}

/// How a directory's child names are discovered: physical union `readdir`,
/// exact declared manifest, target-only census, or mixed per-directory manifest.
#[derive(Clone, Debug, Default)]
pub enum DirectoryInput {
    #[default]
    Physical,
    DeclaredExact(BTreeMap<PathBuf, Vec<DeclaredEntry>>),
    TargetCensus,
    Manifest(DirectoryManifest),
}

impl DirectoryInput {
    /// Fallible constructor wrapping a validated [`DirectoryManifest`] in [`Self::Manifest`].
    pub fn try_manifest(
        entries: BTreeMap<PathBuf, DeclaredDirectory>,
    ) -> Result<Self, DirectoryManifestError> {
        Ok(Self::Manifest(DirectoryManifest::try_new(entries)?))
    }

    /// Convenience constructor wrapping known-canonical entries in [`Self::Manifest`].
    ///
    /// # Panics
    /// Panics if any key fails [`DirectoryManifest::try_new`] validation.
    pub fn manifest(entries: BTreeMap<PathBuf, DeclaredDirectory>) -> Self {
        Self::Manifest(DirectoryManifest::new(entries))
    }

    /// Returns `true` when `rel` is observed via a focused/exact subset (`Exact` or
    /// `Focused`, including unmentioned descendants outside a `PhysicalSubtree`) rather
    /// than a complete physical or target-census listing.
    pub fn is_focused_directory(&self, rel: &Path) -> bool {
        matches!(
            self.for_directory(rel),
            ResolvedDirectoryInput::Exact(_) | ResolvedDirectoryInput::Focused(_)
        )
    }

    /// Returns `true` when this input grants unrestricted recursive physical subtree
    /// authority at and below `dir_rel`, permitting a directory-to-leaf `Collapse`.
    ///
    /// Permits:
    /// - [`Self::Physical`]
    /// - [`Self::Manifest`] where `dir_rel` itself or its nearest mapped ancestor is
    ///   [`DeclaredDirectory::PhysicalSubtree`] AND no manifest entry at or strictly
    ///   below `dir_rel` overrides it with a narrower mode.
    pub fn allows_unrestricted_subtree_collapse(&self, dir_rel: &Path) -> bool {
        match self {
            Self::Physical => true,
            Self::TargetCensus | Self::DeclaredExact(_) => false,
            Self::Manifest(manifest) => {
                if !dir_rel
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
                {
                    return false;
                }
                let map = manifest.entries();
                manifest_allows_collapse_with_parent(map, dir_rel, || {
                    manifest_parent_inherits_physical_subtree(map, dir_rel)
                })
            }
        }
    }

    /// Returns `true` when this input requests any entries or enumeration at or below `dir_rel`.
    ///
    /// Used on `DeclaredRole::RouteOnly` prefixes to detect when a missing or unrequested
    /// donor/target directory would leave requested descendants unanswered instead of
    /// silently earning satisfaction.
    pub fn has_requested_descendants(&self, dir_rel: &Path) -> bool {
        match self {
            Self::Physical | Self::TargetCensus => true,
            Self::DeclaredExact(map) => map
                .range::<Path, _>((Bound::Included(dir_rel), Bound::Unbounded))
                .take_while(|(k, _)| k.starts_with(dir_rel))
                .any(|(_, entries)| !entries.is_empty()),
            Self::Manifest(manifest) => {
                let map = manifest.entries();
                manifest_has_requested_descendants_with_parent(map, dir_rel, || {
                    manifest_parent_inherits_physical_subtree(map, dir_rel)
                })
            }
        }
    }

    pub(crate) fn for_directory<'a>(&'a self, rel: &Path) -> ResolvedDirectoryInput<'a> {
        self.for_directory_with_authority(rel).0
    }

    fn for_directory_with_authority<'a>(
        &'a self,
        rel: &Path,
    ) -> (ResolvedDirectoryInput<'a>, ManifestAuthority) {
        match self {
            Self::Physical => (
                ResolvedDirectoryInput::Physical,
                ManifestAuthority::Unrestricted,
            ),
            Self::DeclaredExact(map) => (
                ResolvedDirectoryInput::Exact(map.get(rel).map(Vec::as_slice).unwrap_or(&[])),
                ManifestAuthority::Restricted,
            ),
            Self::TargetCensus => (
                ResolvedDirectoryInput::TargetCensus,
                ManifestAuthority::Restricted,
            ),
            Self::Manifest(manifest) => {
                let map = manifest.entries();
                let (resolved, parent_inherits_physical_subtree) = if let Some(dir) = map.get(rel) {
                    match dir {
                        DeclaredDirectory::Exact(entries) => {
                            (ResolvedDirectoryInput::Exact(entries.as_slice()), false)
                        }
                        DeclaredDirectory::TargetCensus => {
                            (ResolvedDirectoryInput::TargetCensus, false)
                        }
                        DeclaredDirectory::Focused(entries) => {
                            (ResolvedDirectoryInput::Focused(entries.as_slice()), false)
                        }
                        DeclaredDirectory::PhysicalShallow => {
                            (ResolvedDirectoryInput::Physical, false)
                        }
                        DeclaredDirectory::PhysicalSubtree => {
                            (ResolvedDirectoryInput::Physical, true)
                        }
                    }
                } else {
                    let inherited_subtree = manifest_parent_inherits_physical_subtree(map, rel);
                    if inherited_subtree {
                        (ResolvedDirectoryInput::Physical, true)
                    } else {
                        (ResolvedDirectoryInput::Exact(&[]), false)
                    }
                };
                (
                    resolved,
                    ManifestAuthority::Bound {
                        manifest: manifest.clone(),
                        parent_inherits_physical_subtree,
                    },
                )
            }
        }
    }
}

pub(crate) enum ResolvedDirectoryInput<'a> {
    Physical,
    Exact(&'a [DeclaredEntry]),
    Focused(&'a [FocusedEntry]),
    TargetCensus,
}

/// Exact physical observation counters (total and per-lane).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaneCountersSnapshot {
    pub target_listings: u64,
    pub target_metadata_acquisitions: u64,
    pub target_link_acquisitions: u64,
    pub target_xattr_acquisitions: u64,
    pub comparisons_evaluated: u64,
}

#[derive(Debug, Default)]
struct LaneAtomics {
    target_listings: AtomicU64,
    target_metadata: AtomicU64,
    target_links: AtomicU64,
    target_xattrs: AtomicU64,
    comparisons: AtomicU64,
}

impl LaneAtomics {
    fn snapshot(&self) -> LaneCountersSnapshot {
        LaneCountersSnapshot {
            target_listings: self.target_listings.load(Ordering::Relaxed),
            target_metadata_acquisitions: self.target_metadata.load(Ordering::Relaxed),
            target_link_acquisitions: self.target_links.load(Ordering::Relaxed),
            target_xattr_acquisitions: self.target_xattrs.load(Ordering::Relaxed),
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
    donor_xattrs: AtomicU64,
    target_xattrs: AtomicU64,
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
    pub donor_xattr_acquisitions: u64,
    pub target_xattr_acquisitions: u64,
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
            donor_xattrs: AtomicU64::new(0),
            target_xattrs: AtomicU64::new(0),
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
            donor_xattr_acquisitions: self.donor_xattrs.load(Ordering::Relaxed),
            target_xattr_acquisitions: self.target_xattrs.load(Ordering::Relaxed),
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

    fn record_xattrs(&self, side: CountSide) {
        match side {
            CountSide::Donor => {
                self.donor_xattrs.fetch_add(1, Ordering::Relaxed);
            }
            CountSide::Target(lane) => {
                self.target_xattrs.fetch_add(1, Ordering::Relaxed);
                if let Some(l) = self.lanes.get(lane) {
                    l.target_xattrs.fetch_add(1, Ordering::Relaxed);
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
    fn open_regular(
        &self,
        path: &Path,
        expected: &Metadata,
    ) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        self.inner.open_regular(path, expected)
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(
        &self,
        file: &observe::file::RegularFile,
    ) -> Result<observe::file::Observed<()>, Error> {
        self.inner.verify_regular(file)
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(
        &self,
        file: &observe::file::RegularFile,
        buffer: &mut [u8],
        offset: u64,
    ) -> Result<usize, Error> {
        self.inner.read_at(file, buffer, offset)
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(
        &self,
        file: &observe::file::RegularFile,
    ) -> Result<observe::file::Observed<observe::layout::LayoutBinding>, Error> {
        self.inner.layout_binding(file)
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(
        &self,
        file: &observe::file::RegularFile,
        start: u64,
        end: u64,
    ) -> Result<observe::file::Observed<observe::layout::LayoutPage>, Error> {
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
    fn xattrs(
        &self,
        path: &Path,
        ns: observe::XattrNamespace,
    ) -> Result<observe::XattrObservation, Error> {
        self.counters.record_xattrs(self.side);
        self.inner.xattrs(path, ns)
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
    pub xattrs: Available<&'a observe::XattrObservation>,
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
    pub declared_role: Option<DeclaredRole>,
}

impl<'a> EntryView<'a> {
    /// Physical directory sides actually present on disk for this entry.
    pub fn directory_sides(&self) -> Sides {
        let source = matches!(
            self.source,
            SourceObservation::Observed(Some(s)) if s.kind == Available::Present(Kind::Directory)
        );
        let target =
            matches!(self.target, Some(t) if t.kind == Available::Present(Kind::Directory));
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

    pub fn source_xattrs(&self) -> SourceObservation<Available<&'a observe::XattrObservation>> {
        match self.source {
            SourceObservation::NotRequested => SourceObservation::NotRequested,
            SourceObservation::Observed(None) => SourceObservation::Observed(Available::Absent),
            SourceObservation::Observed(Some(s)) => SourceObservation::Observed(s.xattrs),
        }
    }

    pub fn target_xattrs(&self) -> Available<&'a observe::XattrObservation> {
        if !self.target_requested {
            return Available::NotRequested;
        }
        match self.target {
            Some(t) => t.xattrs,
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
    pub declared_role: Option<DeclaredRole>,
}

impl EntrySummary {
    pub fn directory_sides(self) -> Sides {
        Sides {
            source: matches!(
                self.source_kind,
                SourceObservation::Observed(Available::Present(Kind::Directory))
            ),
            target: self.target_kind == Available::Present(Kind::Directory),
        }
    }

    /// Returns `true` when both source and target were observed as real directories.
    #[inline]
    pub fn is_paired_directory(self) -> bool {
        self.directory_sides() == Sides::BOTH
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

enum TargetSlots {
    Empty,
    OneCell(usize, Arc<AcquisitionCell>),
    Many(Vec<(usize, TargetSlot)>),
}

impl TargetSlots {
    #[inline]
    fn get_cell(&self, lane: usize) -> Option<&Arc<AcquisitionCell>> {
        match self {
            Self::Empty => None,
            Self::OneCell(id, cell) => (*id == lane).then_some(cell),
            Self::Many(vec) => vec.iter().find_map(|(id, slot)| {
                (*id == lane).then_some(slot).and_then(|s| match s {
                    TargetSlot::Cell(c) => Some(c),
                    TargetSlot::Deferred(Some(Ok(Some(c)))) => Some(c),
                    _ => None,
                })
            }),
        }
    }

    #[inline]
    fn get_mut(&mut self, lane: usize) -> Option<&mut TargetSlot> {
        match self {
            Self::Empty | Self::OneCell(_, _) => None,
            Self::Many(vec) => vec
                .iter_mut()
                .find_map(|(id, slot)| (*id == lane).then_some(slot)),
        }
    }
}

struct LiveEntrySlot {
    name: OsString,
    /// Materialized only for entries admitted by at least one lane's `policy.names()`.
    rel: PathBuf,
    donor: DonorSlot,
    /// Inline compact target storage: exact 24 bytes (same as `Vec`), zero heap allocation
    /// for 0 or 1 physical target lane.
    targets: TargetSlots,
    target_not_requested: bool,
    declared_role: Option<DeclaredRole>,
}

impl LiveEntrySlot {
    #[inline]
    fn target_cell(&self, lane: usize) -> Option<&Arc<AcquisitionCell>> {
        self.targets.get_cell(lane)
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

type XattrOutcome = Result<Arc<observe::XattrObservation>, Arc<Error>>;

#[derive(Default)]
struct EntryXattrSlot {
    source: Option<XattrOutcome>,
    target: Option<XattrOutcome>,
}

/// Compact summary of [`ComparisonRecipe`]s actually evaluated across a lane or walk.
///
/// Tracks zero recipes (`None`), one uniform recipe (`Single`), or heterogeneous recipes
/// (`Mixed`, signaling that no single comparator identity should be claimed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ObservedRecipe {
    #[default]
    None,
    Single(ComparisonRecipe),
    Mixed,
}

impl ObservedRecipe {
    #[inline]
    pub fn record(&mut self, recipe: ComparisonRecipe) {
        match *self {
            Self::None => *self = Self::Single(recipe),
            Self::Single(existing) if existing == recipe => {}
            Self::Single(_) | Self::Mixed => *self = Self::Mixed,
        }
    }

    #[inline]
    pub fn merge(&mut self, other: Self) {
        match (*self, other) {
            (_, Self::None) => {}
            (Self::None, rhs) => *self = rhs,
            (Self::Single(a), Self::Single(b)) if a == b => {}
            _ => *self = Self::Mixed,
        }
    }

    #[inline]
    pub fn single(self) -> Option<ComparisonRecipe> {
        match self {
            Self::Single(r) => Some(r),
            Self::None | Self::Mixed => None,
        }
    }
}

struct LiveLaneData<C> {
    lane: usize,
    sides: Sides,
    context: C,
    target_route: Option<Arc<AdmittedRoute>>,
    entries: Vec<LiveLaneEntry<C>>,
    /// Empty (zero-allocation) unless at least one entry in this lane demanded or enriched xattrs.
    xattrs: BTreeMap<usize, EntryXattrSlot>,
    pruned_names: usize,
    observed_recipe: ObservedRecipe,
}

/// Live neutral observation group holding shared `AcquisitionCell`s for the
/// currently active directory across participating lanes.
///
/// Dropped immediately on `GroupVisit::commit()` or uncommitted drop so live
/// metadata never accumulates across directories.
pub struct ObservedGroup<C> {
    relative: PathBuf,
    source_route: Option<Arc<AdmittedRoute>>,
    slots: Vec<LiveEntrySlot>,
    lanes: Vec<LiveLaneData<C>>,
    is_focused: bool,
    authority: ManifestAuthority,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
    donor_sharing: crate::sharing::DonorSharingCache,
}

impl<C> ObservedGroup<C> {
    pub fn relative(&self) -> &Path {
        &self.relative
    }

    /// Returns `true` when this directory was observed through a focused/exact
    /// subset (`Exact` or `Focused`) rather than a complete physical or target-census listing.
    pub fn is_focused(&self) -> bool {
        self.is_focused
    }

    pub fn source_route(&self) -> Option<&Arc<AdmittedRoute>> {
        self.source_route.as_ref()
    }

    pub fn resources(&self) -> &Arc<ObservationResources> {
        &self.resources
    }

    /// Temporarily move out this directory's per-slot donor sharing cache (zero allocation)
    /// so execution can borrow [`ObservedLane`] immutably while mutably reusing/updating
    /// donor extent maps during post-repair verification.
    #[doc(hidden)]
    pub fn take_donor_sharing(&mut self) -> crate::sharing::DonorSharingCache {
        std::mem::take(&mut self.donor_sharing)
    }

    /// Return a previously taken per-slot donor sharing cache back to this directory group.
    #[doc(hidden)]
    pub fn restore_donor_sharing(&mut self, cache: crate::sharing::DonorSharingCache) {
        self.donor_sharing = cache;
    }

    /// Snapshot donor extent-sharing cache diagnostics accumulated during this directory step.
    #[doc(hidden)]
    pub fn donor_sharing_stats(&self) -> crate::sharing::DonorSharingCacheStats {
        self.donor_sharing.stats()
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
        Some(ObservedLane {
            group: self,
            lane_pos: pos,
            rebase: None,
        })
    }

    pub fn lane_mut(&mut self, lane: usize) -> Option<EnrichableLane<'_, C>> {
        let pos = self.lanes.iter().position(|l| l.lane == lane)?;
        Some(EnrichableLane {
            group: self,
            lane_pos: pos,
        })
    }

    pub fn pruned_names_by_lane(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.lanes.iter().map(|l| (l.lane, l.pruned_names))
    }

    pub fn counters(&self) -> &Arc<ObservationCounters> {
        &self.counters
    }

    /// Iterate merged correspondence rows across the requested `participants` in exact native
    /// basename order (ascending internal slot ID), reusing caller-owned lifetime-free `scratch`.
    ///
    /// # Semantics & Missing-Member Contract
    /// - Emits **only** rows admitted by at least one requested participating lane, preserving
    ///   each lane's individual demand mask and `EntryView` isolation.
    /// - Yields `(lane_id, EntryView)` members in the caller's stable `participants` order
    ///   (deduplicating repeated lane IDs and skipping lanes not participating in this directory).
    /// - **Absence of a participant from a row means "this lane exposed no view here"**, NOT a
    ///   proof of absence on disk unless the lane listed the directory completely (`!is_focused()`),
    ///   pruned zero names (`pruned_names() == 0`), and completed without error.
    /// - Internal slot IDs remain private to this borrow.
    pub fn correspondences_with<'g, 's>(
        &'g self,
        participants: &[usize],
        scratch: &'s mut CorrespondenceScratch,
    ) -> Correspondences<'g, 's, C> {
        Correspondences::new(self, participants, ScratchRef::Borrowed(scratch))
    }

    /// Convenience sparse correspondence reader allocating a local [`CorrespondenceScratch`]
    /// for small lane counts or one-off directory visits. Prefer [`Self::correspondences_with`]
    /// inside traversal loops to reuse scratch buffers across directories with zero per-directory
    /// allocations after warm-up.
    pub fn correspondences<'g>(
        &'g self,
        participants: &[usize],
    ) -> Correspondences<'g, 'static, C> {
        Correspondences::new(
            self,
            participants,
            ScratchRef::Owned(CorrespondenceScratch::new()),
        )
    }

    #[cfg(test)]
    pub(crate) fn slot_count(&self) -> usize {
        self.slots.len()
    }

    #[cfg(test)]
    pub(crate) fn slot_has_target_cell(&self, slot_idx: usize, lane: usize) -> bool {
        self.slots
            .get(slot_idx)
            .and_then(|s| s.target_cell(lane))
            .is_some()
    }

    #[cfg(test)]
    pub(crate) fn entry_demand(&self, lane: usize, entry_idx: usize) -> Option<SideDemands> {
        let lane_data = self.lanes.iter().find(|l| l.lane == lane)?;
        lane_data.entries.get(entry_idx).map(|e| e.demand)
    }
}

#[derive(Clone, Copy, Debug)]
struct CursorLane {
    lane_id: usize,
    lane_pos: usize,
    head: usize,
    len: usize,
    cur_slot: usize,
}

#[derive(Clone, Copy, Debug)]
struct HeapNode {
    slot_idx: usize,
    part_idx: usize,
}

/// Lifetime-free reusable scratch buffer and probe diagnostics for
/// [`ObservedGroup::correspondences_with`].
///
/// Allocate once outside a `Walker::next_step()` loop and pass `&mut scratch` to each
/// directory visit to avoid per-row and per-directory scratch heap allocations after warm-up.
#[derive(Clone, Debug, Default)]
pub struct CorrespondenceScratch {
    cursors: Vec<CursorLane>,
    heap: Vec<HeapNode>,
    match_indices: Vec<usize>,
    row_members: Vec<(usize, usize)>,
    slot_probes: u64,
    emitted_members: u64,
}

impl CorrespondenceScratch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cumulative slot-index probes and heap key comparisons performed while reusing this scratch.
    pub fn slot_probes(&self) -> u64 {
        self.slot_probes
    }

    /// Cumulative `(lane, EntryView)` row members emitted while reusing this scratch.
    pub fn emitted_members(&self) -> u64 {
        self.emitted_members
    }

    /// Reset `slot_probes` and `emitted_members` counters to zero while retaining allocated
    /// scratch capacities.
    pub fn reset_stats(&mut self) {
        self.slot_probes = 0;
        self.emitted_members = 0;
    }
}

enum ScratchRef<'s> {
    Borrowed(&'s mut CorrespondenceScratch),
    Owned(CorrespondenceScratch),
}

impl ScratchRef<'_> {
    #[inline]
    fn as_ref(&self) -> &CorrespondenceScratch {
        match self {
            Self::Borrowed(s) => s,
            Self::Owned(s) => s,
        }
    }

    #[inline]
    fn as_mut(&mut self) -> &mut CorrespondenceScratch {
        match self {
            Self::Borrowed(s) => s,
            Self::Owned(s) => s,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergeMode {
    Done,
    Single(usize),
    Aligned(usize),
    Heap,
}

/// Lending sparse integer-slot-ID-merged row reader over an [`ObservedGroup`].
///
/// Created by [`ObservedGroup::correspondences_with`] or [`ObservedGroup::correspondences`].
/// Call [`Self::next_row`] in a `while let Some(row) = rows.next_row()` loop to inspect each
/// native-sorted basename exposed by at least one requested participant with zero per-row
/// heap allocations.
pub struct Correspondences<'g, 's, C> {
    group: &'g ObservedGroup<C>,
    scratch: ScratchRef<'s>,
    mode: MergeMode,
}

impl<'g, 's, C> Correspondences<'g, 's, C> {
    fn new(
        group: &'g ObservedGroup<C>,
        participants: &[usize],
        mut scratch: ScratchRef<'s>,
    ) -> Self {
        let s = scratch.as_mut();
        s.cursors.clear();
        s.heap.clear();
        s.match_indices.clear();
        s.row_members.clear();

        for &lane_id in participants {
            let Some(lane_pos) = group.lanes.iter().position(|l| l.lane == lane_id) else {
                continue;
            };
            if s.cursors.iter().any(|c| c.lane_pos == lane_pos) {
                continue;
            }
            let len = group.lanes[lane_pos].entries.len();
            if len == 0 {
                continue;
            }
            let first_slot = group.lanes[lane_pos].entries[0].slot_idx;
            s.slot_probes += 1;
            s.cursors.push(CursorLane {
                lane_id,
                lane_pos,
                head: 0,
                len,
                cur_slot: first_slot,
            });
        }

        let mode = match s.cursors.len() {
            0 => MergeMode::Done,
            1 => MergeMode::Single(0),
            _ => {
                let first = s.cursors[0].cur_slot;
                if s.cursors[1..].iter().all(|c| c.cur_slot == first) {
                    MergeMode::Aligned(first)
                } else {
                    s.heap
                        .extend(s.cursors.iter().enumerate().map(|(part_idx, c)| HeapNode {
                            slot_idx: c.cur_slot,
                            part_idx,
                        }));
                    build_heap(&mut s.heap, &mut s.slot_probes);
                    MergeMode::Heap
                }
            }
        };

        Self {
            group,
            scratch,
            mode,
        }
    }

    /// Cumulative slot probes recorded on the underlying [`CorrespondenceScratch`].
    pub fn slot_probes(&self) -> u64 {
        self.scratch.as_ref().slot_probes()
    }

    /// Cumulative emitted row members recorded on the underlying [`CorrespondenceScratch`].
    pub fn emitted_members(&self) -> u64 {
        self.scratch.as_ref().emitted_members()
    }

    /// Advance to the next native-sorted basename exposed by at least one requested participant.
    pub fn next_row(&mut self) -> Option<CorrespondenceRow<'g, '_, C>> {
        let s = self.scratch.as_mut();
        let target_slot = match self.mode {
            MergeMode::Done => return None,
            MergeMode::Single(part_idx) => {
                let c = &mut s.cursors[part_idx];
                let slot_idx = c.cur_slot;
                s.row_members.clear();
                s.row_members.push((part_idx, c.head));
                s.emitted_members += 1;
                c.head += 1;
                if c.head < c.len {
                    c.cur_slot = self.group.lanes[c.lane_pos].entries[c.head].slot_idx;
                    s.slot_probes += 1;
                } else {
                    c.cur_slot = usize::MAX;
                    self.mode = MergeMode::Done;
                }
                slot_idx
            }
            MergeMode::Aligned(target_slot) => {
                s.row_members.clear();
                let mut next_common: Option<usize> = None;
                let mut still_aligned = true;
                let mut active_count = 0usize;
                let mut last_active_part = 0usize;

                for (part_idx, c) in s.cursors.iter_mut().enumerate() {
                    if c.head >= c.len {
                        continue;
                    }
                    s.row_members.push((part_idx, c.head));
                    s.emitted_members += 1;
                    c.head += 1;
                    if c.head < c.len {
                        let next_slot = self.group.lanes[c.lane_pos].entries[c.head].slot_idx;
                        c.cur_slot = next_slot;
                        s.slot_probes += 1;
                        active_count += 1;
                        last_active_part = part_idx;
                        match next_common {
                            None => next_common = Some(next_slot),
                            Some(existing) if existing == next_slot => {}
                            Some(_) => still_aligned = false,
                        }
                    } else {
                        c.cur_slot = usize::MAX;
                    }
                }

                if active_count == 0 {
                    self.mode = MergeMode::Done;
                } else if active_count == 1 {
                    self.mode = MergeMode::Single(last_active_part);
                } else if still_aligned && active_count == s.cursors.len() {
                    self.mode = MergeMode::Aligned(next_common.expect("active_count >= 2"));
                } else {
                    s.heap.clear();
                    for (part_idx, c) in s.cursors.iter().enumerate() {
                        if c.head < c.len {
                            s.heap.push(HeapNode {
                                slot_idx: c.cur_slot,
                                part_idx,
                            });
                        }
                    }
                    build_heap(&mut s.heap, &mut s.slot_probes);
                    self.mode = MergeMode::Heap;
                }
                target_slot
            }
            MergeMode::Heap => {
                let len = s.heap.len();
                if len == 0 {
                    self.mode = MergeMode::Done;
                    return None;
                }
                let target_slot = s.heap[0].slot_idx;
                s.row_members.clear();

                let left_slot = if len > 1 {
                    s.slot_probes += 1;
                    Some(s.heap[1].slot_idx)
                } else {
                    None
                };
                let right_slot = if len > 2 {
                    s.slot_probes += 1;
                    Some(s.heap[2].slot_idx)
                } else {
                    None
                };
                let left_matches = left_slot == Some(target_slot);
                let right_matches = right_slot == Some(target_slot);

                if !left_matches && !right_matches {
                    let part_idx = s.heap[0].part_idx;
                    let c = &mut s.cursors[part_idx];
                    s.row_members.push((part_idx, c.head));
                    s.emitted_members += 1;
                    c.head += 1;
                    if c.head < c.len {
                        let next_slot = self.group.lanes[c.lane_pos].entries[c.head].slot_idx;
                        c.cur_slot = next_slot;
                        s.heap[0].slot_idx = next_slot;
                        if next_slot != target_slot + 1 {
                            let smaller_child = match (left_slot, right_slot) {
                                (Some(l), Some(r)) => Some(if r < l { (2, r) } else { (1, l) }),
                                (Some(l), None) => Some((1, l)),
                                _ => None,
                            };
                            if let Some((child_idx, child_slot)) = smaller_child
                                && next_slot > child_slot
                            {
                                s.heap.swap(0, child_idx);
                                sift_down_bottom_up(&mut s.heap, child_idx, &mut s.slot_probes);
                            }
                        }
                    } else {
                        c.cur_slot = usize::MAX;
                        let last = s.heap.pop().expect("non-empty heap");
                        if s.heap.is_empty() {
                            self.mode = MergeMode::Done;
                        } else if s.heap.len() == 1 {
                            self.mode = MergeMode::Single(last.part_idx);
                            s.heap.clear();
                        } else {
                            s.heap[0] = last;
                            sift_down_bottom_up(&mut s.heap, 0, &mut s.slot_probes);
                        }
                    }
                } else {
                    s.match_indices.clear();
                    s.match_indices.push(0);
                    if left_matches {
                        s.match_indices.push(1);
                    }
                    if right_matches {
                        s.match_indices.push(2);
                    }
                    let mut scan = 1;
                    while scan < s.match_indices.len() {
                        let idx = s.match_indices[scan];
                        scan += 1;
                        let left = 2 * idx + 1;
                        if left < len {
                            s.slot_probes += 1;
                            if s.heap[left].slot_idx == target_slot {
                                s.match_indices.push(left);
                            }
                        }
                        let right = left + 1;
                        if right < len {
                            s.slot_probes += 1;
                            if s.heap[right].slot_idx == target_slot {
                                s.match_indices.push(right);
                            }
                        }
                    }

                    let mut any_exhausted = false;
                    for &h_idx in &s.match_indices {
                        let part_idx = s.heap[h_idx].part_idx;
                        let c = &mut s.cursors[part_idx];
                        s.row_members.push((part_idx, c.head));
                        s.emitted_members += 1;
                        c.head += 1;
                        if c.head < c.len {
                            let next_slot = self.group.lanes[c.lane_pos].entries[c.head].slot_idx;
                            c.cur_slot = next_slot;
                            s.heap[h_idx].slot_idx = next_slot;
                        } else {
                            c.cur_slot = usize::MAX;
                            s.heap[h_idx].slot_idx = usize::MAX;
                            any_exhausted = true;
                        }
                    }

                    s.row_members
                        .sort_unstable_by_key(|&(part_idx, _)| part_idx);

                    if any_exhausted {
                        s.heap.retain(|n| n.slot_idx != usize::MAX);
                        if s.heap.is_empty() {
                            self.mode = MergeMode::Done;
                        } else if s.heap.len() == 1 {
                            self.mode = MergeMode::Single(s.heap[0].part_idx);
                            s.heap.clear();
                        } else {
                            build_heap(&mut s.heap, &mut s.slot_probes);
                        }
                    } else if s.match_indices.len() == len {
                        let first = s.heap[0].slot_idx;
                        if len == s.cursors.len() && s.heap[1..].iter().all(|n| n.slot_idx == first)
                        {
                            self.mode = MergeMode::Aligned(first);
                            s.heap.clear();
                        } else {
                            build_heap(&mut s.heap, &mut s.slot_probes);
                        }
                    } else if s.match_indices.len() * 4 >= len {
                        build_heap(&mut s.heap, &mut s.slot_probes);
                    } else {
                        for i in (0..s.match_indices.len()).rev() {
                            let h_idx = s.match_indices[i];
                            sift_down_standard(&mut s.heap, h_idx, &mut s.slot_probes);
                        }
                    }
                }
                target_slot
            }
        };

        let s = self.scratch.as_ref();
        Some(CorrespondenceRow {
            group: self.group,
            slot_idx: target_slot,
            cursors: &s.cursors,
            members: &s.row_members,
        })
    }
}

fn build_heap(heap: &mut [HeapNode], probes: &mut u64) {
    let len = heap.len();
    if len <= 1 {
        return;
    }
    for start in (0..len / 2).rev() {
        sift_down_standard(heap, start, probes);
    }
}

fn sift_down_standard(heap: &mut [HeapNode], mut pos: usize, probes: &mut u64) {
    let len = heap.len();
    let item = heap[pos];
    loop {
        let left = 2 * pos + 1;
        if left >= len {
            break;
        }
        let right = left + 1;
        let smallest = if right < len {
            *probes += 1;
            if heap[right].slot_idx < heap[left].slot_idx {
                right
            } else {
                left
            }
        } else {
            left
        };
        *probes += 1;
        if item.slot_idx <= heap[smallest].slot_idx {
            break;
        }
        heap[pos] = heap[smallest];
        pos = smallest;
    }
    heap[pos] = item;
}

fn sift_down_bottom_up(heap: &mut [HeapNode], start: usize, probes: &mut u64) {
    let len = heap.len();
    if len <= 1 {
        return;
    }
    let item = heap[start];
    let mut pos = start;
    loop {
        let left = 2 * pos + 1;
        if left >= len {
            break;
        }
        let right = left + 1;
        let smallest = if right < len {
            *probes += 1;
            if heap[right].slot_idx < heap[left].slot_idx {
                right
            } else {
                left
            }
        } else {
            left
        };
        heap[pos] = heap[smallest];
        pos = smallest;
    }
    while pos > start {
        let parent = (pos - 1) / 2;
        *probes += 1;
        if item.slot_idx < heap[parent].slot_idx {
            heap[pos] = heap[parent];
            pos = parent;
        } else {
            break;
        }
    }
    heap[pos] = item;
}

/// Borrowed view of one merged basename across all requested participants that admitted it.
///
/// Internal slot IDs are strictly private to this borrow. Absence of a participant from
/// [`Self::members`] means that participant exposed no view here (not proven physical absence
/// unless complete listing with zero pruning and successful lane completion also hold).
pub struct CorrespondenceRow<'g, 'r, C> {
    group: &'g ObservedGroup<C>,
    slot_idx: usize,
    cursors: &'r [CursorLane],
    members: &'r [(usize, usize)],
}

impl<'g, 'r, C> CorrespondenceRow<'g, 'r, C> {
    /// Native entry basename (ordered ascending across consecutive rows).
    pub fn name(&self) -> &'g OsStr {
        &self.group.slots[self.slot_idx].name
    }

    /// Relative path from the traversal root for this entry.
    pub fn relative(&self) -> &'g Path {
        &self.group.slots[self.slot_idx].rel
    }

    /// Number of requested participants exposing this name.
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Always `false` for rows yielded by [`Correspondences::next_row`].
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Iterate `(lane_id, EntryView<'g>)` for every requested participant that admitted this
    /// name, in stable caller-supplied participant order, preserving each lane's demand mask.
    pub fn members(&self) -> CorrespondenceMembers<'g, 'r, C> {
        CorrespondenceMembers {
            group: self.group,
            cursors: self.cursors,
            iter: self.members.iter(),
        }
    }
}

/// Exact-size double-ended iterator over `(lane_id, EntryView<'g>)` members of a
/// [`CorrespondenceRow`].
pub struct CorrespondenceMembers<'g, 'r, C> {
    group: &'g ObservedGroup<C>,
    cursors: &'r [CursorLane],
    iter: std::slice::Iter<'r, (usize, usize)>,
}

impl<'g, C> Iterator for CorrespondenceMembers<'g, '_, C> {
    type Item = (usize, EntryView<'g>);

    fn next(&mut self) -> Option<Self::Item> {
        let &(part_idx, entry_idx) = self.iter.next()?;
        let cursor = &self.cursors[part_idx];
        let view = ObservedLane {
            group: self.group,
            lane_pos: cursor.lane_pos,
            rebase: None,
        }
        .entry(entry_idx);
        Some((cursor.lane_id, view))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<C> DoubleEndedIterator for CorrespondenceMembers<'_, '_, C> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let &(part_idx, entry_idx) = self.iter.next_back()?;
        let cursor = &self.cursors[part_idx];
        let view = ObservedLane {
            group: self.group,
            lane_pos: cursor.lane_pos,
            rebase: None,
        }
        .entry(entry_idx);
        Some((cursor.lane_id, view))
    }
}

impl<C> ExactSizeIterator for CorrespondenceMembers<'_, '_, C> {
    fn len(&self) -> usize {
        self.iter.len()
    }
}

impl<C> std::iter::FusedIterator for CorrespondenceMembers<'_, '_, C> {}

struct LaneRebaseData {
    lane: usize,
    relative: PathBuf,
    entry_rels: Vec<PathBuf>,
}

/// Owned coordinate-rebasing projection for an [`ObservedLane`], mapping a
/// subtree-local lane (such as a collapse preflight subwalk on local lane `0`)
/// back to its original receiver lane ID and full logical `base_rel`-prefixed
/// coordinates while preserving inherited context and demanded facts.
pub struct RebasedLane<'a, C> {
    group: &'a ObservedGroup<C>,
    lane_pos: usize,
    data: LaneRebaseData,
}

impl<'a, C> RebasedLane<'a, C> {
    /// Borrow this rebased projection as a standard [`ObservedLane`].
    pub fn as_observed(&self) -> ObservedLane<'_, C> {
        ObservedLane {
            group: self.group,
            lane_pos: self.lane_pos,
            rebase: Some(&self.data),
        }
    }
}

/// Immutable, demand-masked view of one participating lane inside [`ObservedGroup`].
pub struct ObservedLane<'a, C> {
    group: &'a ObservedGroup<C>,
    lane_pos: usize,
    rebase: Option<&'a LaneRebaseData>,
}

impl<'a, C> ObservedLane<'a, C> {
    pub fn lane(&self) -> usize {
        self.rebase
            .map_or(self.group.lanes[self.lane_pos].lane, |r| r.lane)
    }

    pub fn relative(&self) -> &'a Path {
        self.rebase
            .map_or(self.group.relative.as_path(), |r| r.relative.as_path())
    }

    /// Build a coordinate-rebasing view mapping this lane to `lane` and prefixing
    /// `relative()` and every entry's `rel` with `base_rel`.
    pub fn rebased(&self, lane: usize, base_rel: &Path) -> RebasedLane<'a, C> {
        let cur_rel = self.relative();
        let relative = join_rel(base_rel, cur_rel);
        let lane_data = &self.group.lanes[self.lane_pos];
        let entry_rels = (0..lane_data.entries.len())
            .map(|idx| {
                let entry_rel = self.rebase.map_or(
                    self.group.slots[lane_data.entries[idx].slot_idx]
                        .rel
                        .as_path(),
                    |r| r.entry_rels[idx].as_path(),
                );
                join_rel(base_rel, entry_rel)
            })
            .collect();
        RebasedLane {
            group: self.group,
            lane_pos: self.lane_pos,
            data: LaneRebaseData {
                lane,
                relative,
                entry_rels,
            },
        }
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

    /// Comparison recipe summary actually evaluated for compatible leaves in this lane visit.
    pub fn observed_recipe(&self) -> ObservedRecipe {
        self.group.lanes[self.lane_pos].observed_recipe
    }

    pub fn is_focused(&self) -> bool {
        self.group.is_focused
    }

    pub fn len(&self) -> usize {
        self.group.lanes[self.lane_pos].entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Borrow the entry basename at `idx` without constructing a full [`EntryView`].
    #[inline]
    pub fn entry_name(&self, idx: usize) -> &'a OsStr {
        let le = &self.group.lanes[self.lane_pos].entries[idx];
        self.group.slots[le.slot_idx].name.as_os_str()
    }

    pub fn entry_summary(&self, idx: usize) -> EntrySummary {
        let le = &self.group.lanes[self.lane_pos].entries[idx];
        let slot = &self.group.slots[le.slot_idx];
        EntrySummary {
            index: idx,
            source_kind: le.source_kind,
            target_kind: le.target_kind,
            comparison: le.comparison,
            omitted: le.omitted,
            declared_role: slot.declared_role,
        }
    }

    pub fn entry(&self, idx: usize) -> EntryView<'a> {
        let lane_data = &self.group.lanes[self.lane_pos];
        let le = &lane_data.entries[idx];
        let slot = &self.group.slots[le.slot_idx];

        let source = match le.source_kind {
            SourceObservation::NotRequested => SourceObservation::NotRequested,
            SourceObservation::Observed(Available::Absent) => SourceObservation::Observed(None),
            SourceObservation::Observed(_) if !lane_data.sides.source => {
                SourceObservation::Observed(None)
            }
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
                        let xattrs = if le.demand.source.xattrs.is_none() {
                            Available::NotRequested
                        } else {
                            match lane_data.xattrs.get(&idx).and_then(|s| s.source.as_ref()) {
                                Some(Ok(x)) => Available::Present(x.as_ref()),
                                Some(Err(_)) => Available::Failed("read_xattrs"),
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
                            xattrs,
                            comparison,
                        }))
                    }
                    None => SourceObservation::Observed(None),
                }
            }
        };

        let target = match le.target_kind {
            Available::Absent | Available::NotRequested => None,
            _ if !lane_data.sides.target => None,
            kind => {
                let cell = slot.target_cell(lane_data.lane);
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
                    let xattrs = if le.demand.target.xattrs.is_none() {
                        Available::NotRequested
                    } else {
                        match lane_data.xattrs.get(&idx).and_then(|s| s.target.as_ref()) {
                            Some(Ok(x)) => Available::Present(x.as_ref()),
                            Some(Err(_)) => Available::Failed("read_xattrs"),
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
                        xattrs,
                        comparison,
                    }
                })
            }
        };

        let rel = self
            .rebase
            .map_or(slot.rel.as_path(), |r| r.entry_rels[idx].as_path());
        EntryView {
            index: idx,
            name: &slot.name,
            rel,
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
            declared_role: slot.declared_role,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = EntryView<'a>> {
        (0..self.len()).map(move |i| self.entry(i))
    }

    pub fn default_descent(&self, idx: usize) -> Option<&'a ChildDescent<C>> {
        self.group.lanes[self.lane_pos].entries[idx]
            .default_descent
            .as_ref()
    }

    /// Returns `true` when slot `idx` is a `DeclaredRole::RouteOnly` prefix whose active
    /// `DirectoryInput` manifest requests descendants at or below that directory.
    ///
    /// Evaluated lazily against the bound manifest authority using the slot's canonical
    /// observation-relative path (never a rebased display path).
    pub fn slot_has_requested_descendants(&self, idx: usize) -> bool {
        let le = &self.group.lanes[self.lane_pos].entries[idx];
        let slot = &self.group.slots[le.slot_idx];
        if slot.declared_role != Some(DeclaredRole::RouteOnly) {
            return false;
        }
        match &self.group.authority {
            ManifestAuthority::Unrestricted => true,
            ManifestAuthority::Restricted => false,
            ManifestAuthority::Bound {
                manifest,
                parent_inherits_physical_subtree,
            } => manifest_has_requested_descendants_with_parent(
                manifest.entries(),
                &slot.rel,
                || *parent_inherits_physical_subtree,
            ),
        }
    }

    /// Returns `true` when the active `DirectoryInput` grants unrestricted recursive
    /// physical subtree authority at and below slot `idx`, permitting directory-to-leaf
    /// `Collapse`.
    ///
    /// Evaluated lazily against the bound manifest authority using the slot's canonical
    /// observation-relative path (never a rebased display path).
    pub fn slot_allows_unrestricted_subtree_collapse(&self, idx: usize) -> bool {
        let le = &self.group.lanes[self.lane_pos].entries[idx];
        let slot = &self.group.slots[le.slot_idx];
        match &self.group.authority {
            ManifestAuthority::Unrestricted => true,
            ManifestAuthority::Restricted => false,
            ManifestAuthority::Bound {
                manifest,
                parent_inherits_physical_subtree,
            } => manifest_allows_collapse_with_parent(manifest.entries(), &slot.rel, || {
                *parent_inherits_physical_subtree
            }),
        }
    }

    /// Shared group-wide donor slot index for lane entry `idx` (stable across peer lanes
    /// even when lanes pruned different names).
    pub fn group_slot_index(&self, idx: usize) -> usize {
        self.group.lanes[self.lane_pos].entries[idx].slot_idx
    }
}

/// Lane-local eligibility for late enrichment on one side of an entry.
enum SideEnrichmentAccess<'a> {
    /// Side observation was explicitly `NotRequested` for this lane entry.
    NotRequested,
    /// Side was not observed present for this lane (absent on disk or excluded by `lane.sides`).
    Absent,
    /// Side was observed present for this lane and its live `AcquisitionCell` is accessible.
    Present(&'a Arc<AcquisitionCell>),
}

/// Resolve lane-local donor eligibility BEFORE mutating demand or reading the shared donor slot.
///
/// Sharing a donor `AcquisitionCell` across peer lanes saves work for lanes that independently
/// observed the donor side, but MUST NEVER grant a lane a side it did not observe or request.
fn donor_enrichment_access<'a, C>(
    sides: Sides,
    entry: &LiveLaneEntry<C>,
    slot: &'a LiveEntrySlot,
) -> SideEnrichmentAccess<'a> {
    match entry.source_kind {
        SourceObservation::NotRequested => SideEnrichmentAccess::NotRequested,
        SourceObservation::Observed(Available::Present(_)) if sides.source => match &slot.donor {
            DonorSlot::Cell(c) => SideEnrichmentAccess::Present(c),
            DonorSlot::Deferred(Some(Ok(Some(c)))) => SideEnrichmentAccess::Present(c),
            DonorSlot::NotRequested => SideEnrichmentAccess::NotRequested,
            _ => SideEnrichmentAccess::Absent,
        },
        _ => SideEnrichmentAccess::Absent,
    }
}

/// Resolve lane-local target eligibility BEFORE mutating demand or reading this lane's target slot.
fn target_enrichment_access<'a, C>(
    lane_id: usize,
    sides: Sides,
    entry: &LiveLaneEntry<C>,
    slot: &'a LiveEntrySlot,
) -> SideEnrichmentAccess<'a> {
    match entry.target_kind {
        Available::NotRequested => SideEnrichmentAccess::NotRequested,
        Available::Present(_) if sides.target => match slot.target_cell(lane_id) {
            Some(c) => SideEnrichmentAccess::Present(c),
            None => SideEnrichmentAccess::Absent,
        },
        _ => SideEnrichmentAccess::Absent,
    }
}

/// Mutable, demand-enrichable view of one participating lane inside [`ObservedGroup`].
///
/// Allows downstream sync layers (`EffectPolicy`) to enrich execution-only demands
/// (`literal_link`, `attributes`) on the SAME live `AcquisitionCell`s without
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

    pub fn is_focused(&self) -> bool {
        self.group.is_focused
    }

    pub fn as_observed(&self) -> ObservedLane<'_, C> {
        ObservedLane {
            group: self.group,
            lane_pos: self.lane_pos,
            rebase: None,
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
        self.group.lanes[self.lane_pos].entries[idx]
            .default_descent
            .as_ref()
    }

    /// Returns `true` when slot `idx` is a `DeclaredRole::RouteOnly` prefix whose active
    /// `DirectoryInput` manifest requests descendants at or below that directory.
    pub fn slot_has_requested_descendants(&self, idx: usize) -> bool {
        self.as_observed().slot_has_requested_descendants(idx)
    }

    /// Returns `true` when the active `DirectoryInput` grants unrestricted recursive
    /// physical subtree authority at and below slot `idx`, permitting directory-to-leaf
    /// `Collapse`.
    pub fn slot_allows_unrestricted_subtree_collapse(&self, idx: usize) -> bool {
        self.as_observed()
            .slot_allows_unrestricted_subtree_collapse(idx)
    }

    /// Enrich `literal_link` on the shared donor `AcquisitionCell` strictly for this lane.
    ///
    /// # Lane-local eligibility & return contract
    /// - Checks this lane's `sides.source` and `entry.source_kind` **before** mutating
    ///   demand or touching the shared donor slot. A peer lane's donor cell never grants
    ///   a `Sides::TARGET_ONLY` or `NotRequested` lane access to donor facts.
    /// - `SourceObservation::NotRequested`: returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::InvalidInput`] (consistent with [`Self::enrich_donor_attributes`]
    ///   and [`Self::enrich_donor_xattrs`]); performs zero syscalls and leaves demand untouched.
    /// - `SourceObservation::Observed(Available::Absent)` (or `!self.sides().source`):
    ///   returns `Err(Error::Io)` with [`std::io::ErrorKind::NotFound`]; performs zero
    ///   syscalls and leaves demand untouched.
    /// - `SourceObservation::Observed(Available::Present(_))` with `self.sides().source`:
    ///   updates ONLY this lane's demand mask and link outcome slot. A failed `read_link`
    ///   never poisons this or any peer lane's `kind`/`attributes`, and a successful
    ///   `read_link` stays `Available::NotRequested` in peer lanes.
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

    pub(crate) fn enrich_donor_link_using(
        &mut self,
        entry_idx: usize,
        acquire: &impl Acquire,
    ) -> Result<PathBuf, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let sides = lane_data.sides;
        let entry = &mut lane_data.entries[entry_idx];
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match donor_enrichment_access(sides, entry, slot) {
            SideEnrichmentAccess::Present(c) => c,
            SideEnrichmentAccess::NotRequested => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read symlink",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "donor observation was NotRequested",
                    ),
                }));
            }
            SideEnrichmentAccess::Absent => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read symlink",
                    source: std::io::Error::new(std::io::ErrorKind::NotFound, "donor entry absent"),
                }));
            }
        };
        entry.demand.source.literal_link = true;
        let outcome = cell.acquire_link(acquire);
        entry.source_link = Some(outcome.clone());
        outcome.map(|p| (*p).clone())
    }

    /// Enrich `attributes` on the shared donor `AcquisitionCell` strictly for this lane.
    ///
    /// # Lane-local eligibility & return contract
    /// - Checks this lane's `sides.source` and `entry.source_kind` **before** mutating
    ///   demand or touching the shared donor slot. A peer lane's donor cell never grants
    ///   a `Sides::TARGET_ONLY` or `NotRequested` lane access to donor facts.
    /// - `SourceObservation::NotRequested`: returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::InvalidInput`] (consistent with [`Self::enrich_donor_link`]
    ///   and [`Self::enrich_donor_xattrs`]); performs zero syscalls and leaves demand untouched.
    /// - `SourceObservation::Observed(Available::Absent)` (or `!self.sides().source`):
    ///   returns `Ok(None)`; performs zero syscalls and leaves demand untouched.
    /// - `SourceObservation::Observed(Available::Present(_))` with `self.sides().source`:
    ///   updates ONLY this lane's demand mask and metadata outcome slot and returns `Ok(Some(_))`.
    pub fn enrich_donor_attributes(
        &mut self,
        entry_idx: usize,
    ) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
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

    pub(crate) fn enrich_donor_attributes_using(
        &mut self,
        entry_idx: usize,
        acquire: &impl Acquire,
    ) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let sides = lane_data.sides;
        let entry = &mut lane_data.entries[entry_idx];
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match donor_enrichment_access(sides, entry, slot) {
            SideEnrichmentAccess::Present(c) => c,
            SideEnrichmentAccess::NotRequested => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "lstat",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "donor observation was NotRequested",
                    ),
                }));
            }
            SideEnrichmentAccess::Absent => return Ok(None),
        };
        entry.demand.source.attributes = true;
        let outcome = cell.acquire_metadata(acquire);
        entry.source_meta = Some(outcome.clone());
        outcome.map(Some)
    }

    /// Enrich `literal_link` on this lane's target `AcquisitionCell`.
    ///
    /// - `Available::NotRequested`: returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::InvalidInput`] without mutating demand.
    /// - `Available::Absent` (or `!self.sides().target`): returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::NotFound`] without mutating demand.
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

    pub(crate) fn enrich_target_link_using(
        &mut self,
        entry_idx: usize,
        acquire: &impl Acquire,
    ) -> Result<PathBuf, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let lane_id = lane_data.lane;
        let sides = lane_data.sides;
        let entry = &mut lane_data.entries[entry_idx];
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match target_enrichment_access(lane_id, sides, entry, slot) {
            SideEnrichmentAccess::Present(c) => c,
            SideEnrichmentAccess::NotRequested => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read symlink",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "target observation was NotRequested",
                    ),
                }));
            }
            SideEnrichmentAccess::Absent => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read symlink",
                    source: std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "target entry absent",
                    ),
                }));
            }
        };
        entry.demand.target.literal_link = true;
        let outcome = cell.acquire_link(acquire);
        entry.target_link = Some(outcome.clone());
        outcome.map(|p| (*p).clone())
    }

    /// Enrich `attributes` on this lane's target `AcquisitionCell`.
    ///
    /// - `Available::NotRequested`: returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::InvalidInput`] without mutating demand.
    /// - `Available::Absent` (or `!self.sides().target`): returns `Ok(None)` without mutating demand.
    pub fn enrich_target_attributes(
        &mut self,
        entry_idx: usize,
    ) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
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

    pub(crate) fn enrich_target_attributes_using(
        &mut self,
        entry_idx: usize,
        acquire: &impl Acquire,
    ) -> Result<Option<Arc<Metadata>>, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let lane_id = lane_data.lane;
        let sides = lane_data.sides;
        let entry = &mut lane_data.entries[entry_idx];
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match target_enrichment_access(lane_id, sides, entry, slot) {
            SideEnrichmentAccess::Present(c) => c,
            SideEnrichmentAccess::NotRequested => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "lstat",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "target observation was NotRequested",
                    ),
                }));
            }
            SideEnrichmentAccess::Absent => return Ok(None),
        };
        entry.demand.target.attributes = true;
        let outcome = cell.acquire_metadata(acquire);
        entry.target_meta = Some(outcome.clone());
        outcome.map(Some)
    }

    /// Enrich extended attributes on the shared donor `AcquisitionCell` strictly for this lane.
    ///
    /// # Lane-local eligibility & return contract
    /// - Checks this lane's `sides.source` and `entry.source_kind` **before** mutating
    ///   demand or touching the shared donor slot. A peer lane's donor cell never grants
    ///   a `Sides::TARGET_ONLY` or `NotRequested` lane access to donor facts.
    /// - `SourceObservation::NotRequested`: returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::InvalidInput`] (consistent with [`Self::enrich_donor_link`]
    ///   and [`Self::enrich_donor_attributes`]); performs zero syscalls and leaves demand untouched.
    /// - `SourceObservation::Observed(Available::Absent)` (or `!self.sides().source`):
    ///   returns `Ok(None)`; performs zero syscalls and leaves demand untouched.
    /// - `SourceObservation::Observed(Available::Present(_))` with `self.sides().source`:
    ///   updates ONLY this lane's demand mask and xattr outcome slot. A failed xattr read
    ///   never poisons this or any peer lane's `kind`/`attributes`, and a successful xattr
    ///   read stays `Available::NotRequested` in peer lanes.
    pub fn enrich_donor_xattrs(
        &mut self,
        entry_idx: usize,
        ns: observe::XattrNamespace,
    ) -> Result<Option<Arc<observe::XattrObservation>>, Arc<Error>> {
        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let counting = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Donor,
        };
        self.enrich_donor_xattrs_using(entry_idx, ns, &counting)
    }

    pub(crate) fn enrich_donor_xattrs_using(
        &mut self,
        entry_idx: usize,
        ns: observe::XattrNamespace,
        acquire: &impl Acquire,
    ) -> Result<Option<Arc<observe::XattrObservation>>, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let sides = lane_data.sides;
        let entry = &mut lane_data.entries[entry_idx];
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match donor_enrichment_access(sides, entry, slot) {
            SideEnrichmentAccess::Present(c) => c,
            SideEnrichmentAccess::NotRequested => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read xattrs",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "donor observation was NotRequested",
                    ),
                }));
            }
            SideEnrichmentAccess::Absent => return Ok(None),
        };
        let prev_demand = entry.demand.source.xattrs;
        entry.demand.source.xattrs = union_xattr_namespace(prev_demand, Some(ns));
        let outcome = cell.acquire_xattrs(ns, acquire);
        // Preserve a stronger `All` cached view on this lane if caller only requested `UserOnly`.
        let keep_existing_all = prev_demand == Some(observe::XattrNamespace::All)
            && ns == observe::XattrNamespace::UserOnly;
        if !keep_existing_all {
            lane_data.xattrs.entry(entry_idx).or_default().source = Some(outcome.clone());
        }
        outcome.map(Some)
    }

    /// Enrich extended attributes on this lane's target `AcquisitionCell`.
    ///
    /// - `Available::NotRequested`: returns `Err(Error::Io)` with
    ///   [`std::io::ErrorKind::InvalidInput`] without mutating demand.
    /// - `Available::Absent` (or `!self.sides().target`): returns `Ok(None)` without mutating demand.
    pub fn enrich_target_xattrs(
        &mut self,
        entry_idx: usize,
        ns: observe::XattrNamespace,
    ) -> Result<Option<Arc<observe::XattrObservation>>, Arc<Error>> {
        let lane_id = self.group.lanes[self.lane_pos].lane;
        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let counting = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Target(lane_id),
        };
        self.enrich_target_xattrs_using(entry_idx, ns, &counting)
    }

    pub(crate) fn enrich_target_xattrs_using(
        &mut self,
        entry_idx: usize,
        ns: observe::XattrNamespace,
        acquire: &impl Acquire,
    ) -> Result<Option<Arc<observe::XattrObservation>>, Arc<Error>> {
        let lane_data = &mut self.group.lanes[self.lane_pos];
        let lane_id = lane_data.lane;
        let sides = lane_data.sides;
        let entry = &mut lane_data.entries[entry_idx];
        let slot = &self.group.slots[entry.slot_idx];
        let cell = match target_enrichment_access(lane_id, sides, entry, slot) {
            SideEnrichmentAccess::Present(c) => c,
            SideEnrichmentAccess::NotRequested => {
                return Err(Arc::new(Error::Io {
                    path: slot.rel.clone(),
                    operation: "read xattrs",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "target observation was NotRequested",
                    ),
                }));
            }
            SideEnrichmentAccess::Absent => return Ok(None),
        };
        let prev_demand = entry.demand.target.xattrs;
        entry.demand.target.xattrs = union_xattr_namespace(prev_demand, Some(ns));
        let outcome = cell.acquire_xattrs(ns, acquire);
        let keep_existing_all = prev_demand == Some(observe::XattrNamespace::All)
            && ns == observe::XattrNamespace::UserOnly;
        if !keep_existing_all {
            lane_data.xattrs.entry(entry_idx).or_default().target = Some(outcome.clone());
        }
        outcome.map(Some)
    }

    /// Pure-metadata, zero-`FIEMAP` inode-privacy classification for a paired regular file entry.
    ///
    /// - Performs ZERO `FIEMAP` syscalls and works without the Linux `file-comparison` backend.
    /// - Reuses already-acquired `Metadata` on the lane's `AcquisitionCell`s when present.
    /// - Checks `(st_dev, st_ino)` equality (`SameInode`) and `target_meta.nlink() > 1`
    ///   (`DistinctMultiplyLinkedInode`) strictly from `Metadata` — **independent of file length**
    ///   so unequal-length hardlinked targets under custom `mtime`-only recipes are still caught.
    /// - Returns `Ok(None)` when the slot is not a paired regular file (`Kind::File` on both
    ///   donor and target) or when either side is absent / not requested for this lane.
    /// - Never mutates `Comparison::Equal` or peer lanes' demand masks.
    pub fn classify_pair_inode_relation(
        &mut self,
        entry_idx: usize,
    ) -> Result<Option<crate::InodeRelation>, crate::PairProbeError> {
        let (slot_idx, lane_id, is_paired_file) = {
            let lane_data = &self.group.lanes[self.lane_pos];
            let entry = &lane_data.entries[entry_idx];
            let paired = lane_data.sides.source
                && lane_data.sides.target
                && matches!(
                    (entry.source_kind, entry.target_kind),
                    (
                        SourceObservation::Observed(Available::Present(Kind::File)),
                        Available::Present(Kind::File)
                    )
                );
            (entry.slot_idx, lane_data.lane, paired)
        };
        if !is_paired_file {
            return Ok(None);
        }

        let (donor_cell, target_cell) = {
            let slot = &self.group.slots[slot_idx];
            let donor = match &slot.donor {
                DonorSlot::Cell(c) => Some(Arc::clone(c)),
                DonorSlot::Deferred(Some(Ok(Some(c)))) => Some(Arc::clone(c)),
                _ => None,
            };
            let target = slot.target_cell(lane_id).map(Arc::clone);
            match (donor, target) {
                (Some(d), Some(t)) => (d, t),
                _ => return Ok(None),
            }
        };

        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let donor_acquire = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Donor,
        };
        let target_acquire = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Target(lane_id),
        };

        let donor_meta = donor_cell
            .acquire_metadata(&donor_acquire)
            .map_err(crate::PairProbeError::donor)?;
        let target_meta = target_cell
            .acquire_metadata(&target_acquire)
            .map_err(crate::PairProbeError::target)?;
        if !donor_meta.is_file() || !target_meta.is_file() {
            return Ok(None);
        }

        Ok(Some(crate::sharing::classify_inode_relation_metadata(
            &donor_meta,
            &target_meta,
        )))
    }

    /// Lazily probe pairwise Btrfs extent sharing and inode-privacy relation for a paired
    /// regular file entry.
    ///
    /// - Performs ZERO `FIEMAP` syscalls unless explicitly invoked.
    /// - Returns `Ok(None)` when the slot is not a paired regular file (`Kind::File` on both
    ///   donor and target) or when donor and target file lengths differ.
    /// - Reuses cached donor layout bindings and extent runs on this directory group when
    ///   multiple target lanes probe the same donor file.
    /// - Never mutates `Comparison::Equal` or peer lanes' demand masks.
    pub fn probe_pair_sharing(
        &mut self,
        entry_idx: usize,
    ) -> Result<Option<crate::PairSharing>, crate::PairProbeError> {
        let (slot_idx, lane_id, is_paired_file) = {
            let lane_data = &self.group.lanes[self.lane_pos];
            let entry = &lane_data.entries[entry_idx];
            let paired = lane_data.sides.source
                && lane_data.sides.target
                && matches!(
                    (entry.source_kind, entry.target_kind),
                    (
                        SourceObservation::Observed(Available::Present(Kind::File)),
                        Available::Present(Kind::File)
                    )
                );
            (entry.slot_idx, lane_data.lane, paired)
        };
        if !is_paired_file {
            return Ok(None);
        }

        let (donor_cell, target_cell) = {
            let slot = &self.group.slots[slot_idx];
            let donor = match &slot.donor {
                DonorSlot::Cell(c) => Some(Arc::clone(c)),
                DonorSlot::Deferred(Some(Ok(Some(c)))) => Some(Arc::clone(c)),
                _ => None,
            };
            let target = slot.target_cell(lane_id).map(Arc::clone);
            match (donor, target) {
                (Some(d), Some(t)) => (d, t),
                _ => return Ok(None),
            }
        };

        let resources = Arc::clone(&self.group.resources);
        let physical = Physical::new(&resources);
        let counters = Arc::clone(&self.group.counters);
        let donor_acquire = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Donor,
        };
        let target_acquire = CountingAcquire {
            inner: &physical,
            counters: &counters,
            side: CountSide::Target(lane_id),
        };

        let donor_meta = donor_cell
            .acquire_metadata(&donor_acquire)
            .map_err(crate::PairProbeError::donor)?;
        let target_meta = target_cell
            .acquire_metadata(&target_acquire)
            .map_err(crate::PairProbeError::target)?;
        if !donor_meta.is_file() || !target_meta.is_file() || donor_meta.len() != target_meta.len()
        {
            return Ok(None);
        }

        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            crate::sharing::probe_pair_sharing_live(
                slot_idx,
                donor_cell.path(),
                &donor_meta,
                target_cell.path(),
                &target_meta,
                &mut self.group.donor_sharing,
                crate::sharing::LayoutCacheRef::Resources(&self.group.resources),
                false,
            )
            .map(Some)
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            let inode = crate::sharing::classify_inode_relation_metadata(&donor_meta, &target_meta);
            Ok(Some(crate::PairSharing {
                verdict: crate::SharingVerdict::Unknown(
                    crate::SharingUnknownReason::BackendUnavailable,
                ),
                inode,
            }))
        }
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

/// Observe one directory across peer-only lanes with NO donor root.
///
/// Always classifies the donor side as [`SourceObservation::NotRequested`] and
/// [`Comparison::NotAssessed`] across every [`DirectoryInput`] mode (including
/// [`DirectoryInput::Physical`] and [`DirectoryInput::Manifest`]) so peer-only
/// walkers and read-only previews never fabricate donor absence or removal plans.
#[allow(clippy::too_many_arguments)]
pub fn observe_peer_group<P: ObservationPolicy>(
    policy: &P,
    relative: &Path,
    lanes: Vec<GroupLaneRequest<'_, P::Context>>,
    input: &DirectoryInput,
    execution: Execution,
    resources: Arc<ObservationResources>,
    counters: Arc<ObservationCounters>,
) -> GroupObservation<P::Context> {
    let res_ref = Arc::clone(&resources);
    let physical = Physical::new(&res_ref);
    observe_group_using_mode(
        policy,
        Path::new(""),
        relative,
        None,
        lanes,
        input,
        execution,
        resources,
        counters,
        &physical,
        true,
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
    observe_group_using_mode(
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
        false,
    )
}

/// Observe one peer-only directory group with optional explicit phase-diagnostics attribution.
#[cfg(feature = "phase-diagnostics")]
#[allow(clippy::too_many_arguments)]
pub fn observe_peer_group_with_phases<P: ObservationPolicy>(
    policy: &P,
    relative: &Path,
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
    observe_group_using_mode(
        policy,
        Path::new(""),
        relative,
        None,
        lanes,
        input,
        execution,
        resources,
        counters,
        &physical,
        true,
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
    observe_group_using_mode(
        policy,
        source_root,
        relative,
        source_route,
        lanes,
        input,
        execution,
        resources,
        counters,
        acquire,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn observe_group_using_mode<P: ObservationPolicy, A: Acquire>(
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
    peer_only: bool,
) -> GroupObservation<P::Context> {
    let mut failed_lanes = Vec::new();
    if !normal_relative(relative) {
        let err = Arc::new(Error::Io {
            path: relative.to_owned(),
            operation: "validate directory",
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid relative directory path",
            ),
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
                is_focused: false,
                authority: ManifestAuthority::Restricted,
                resources,
                counters,
                donor_sharing: crate::sharing::DonorSharingCache::new(),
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

    let mut slots: Vec<LiveEntrySlot> = Vec::new();
    let mut healthy_lanes: Vec<HealthyLaneState<'_, P::Context>> = Vec::with_capacity(lanes.len());
    let is_focused: bool;

    let (resolved_input, authority) = input.for_directory_with_authority(relative);
    match resolved_input {
        ResolvedDirectoryInput::Physical => {
            is_focused = false;
            let any_source = lanes.iter().any(|l| l.sides.source);
            let any_target = lanes.iter().any(|l| l.sides.target);

            if !any_target {
                // Dedicated 1-way source-only fast path (e.g. `jw add` / `CreateDir` / `Expand`):
                // sort raw `observe::Entry` by borrowed name and run `policy.names()` BEFORE
                // allocating any `OsString`, `PathBuf`, or `Arc<AcquisitionCell>`!
                let mut donor_entries = Vec::new();
                let mut donor_err: Option<Arc<Error>> = None;
                if any_source {
                    let donor_dir = join_rel(source_root, relative);
                    let donor_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Donor,
                    };
                    match listed_entries(&donor_dir, &donor_acq) {
                        Ok(items) => donor_entries = items,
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
                        healthy_lanes.push(HealthyLaneState {
                            req: lane,
                            admitted: Vec::new(),
                            pruned: 0,
                        });
                    }
                }
                if any_source {
                    if healthy_lanes.iter().any(|l| l.req.sides.target) {
                        counters.record_donor_paired_listing();
                    } else {
                        counters.record_donor_opaque_listing();
                    }
                }

                if healthy_lanes.len() == 1 {
                    let h_lane = &mut healthy_lanes[0];
                    if h_lane.req.sides.source {
                        for entry in donor_entries {
                            let presence = SidePresence {
                                source: true,
                                target: false,
                                source_requested: true,
                                target_requested: false,
                                source_state: EarlySidePresence::Present,
                                target_state: EarlySidePresence::Absent,
                            };
                            let early = EarlyHints {
                                source: Some(entry.hints()),
                                target: None,
                            };
                            if policy.names(
                                &h_lane.req.context,
                                relative,
                                entry.name(),
                                presence,
                                early,
                            ) == NameAdmission::Prune
                            {
                                h_lane.pruned += 1;
                                continue;
                            }
                            let slot_idx = slots.len();
                            let name = entry.file_name();
                            let rel = join_rel_name(relative, &name);
                            slots.push(LiveEntrySlot {
                                name,
                                rel,
                                donor: DonorSlot::Cell(Arc::new(AcquisitionCell::listed(entry))),
                                targets: TargetSlots::Empty,
                                target_not_requested: false,
                                declared_role: None,
                            });
                            h_lane.admitted.push(slot_idx);
                        }
                    }
                } else if !healthy_lanes.is_empty() {
                    let mut admitting_lanes: Vec<usize> = Vec::with_capacity(healthy_lanes.len());
                    for entry in donor_entries {
                        admitting_lanes.clear();
                        let hints = entry.hints();
                        let name_ref = entry.name();
                        for (h_idx, h_lane) in healthy_lanes.iter_mut().enumerate() {
                            if !h_lane.req.sides.source {
                                continue;
                            }
                            let presence = SidePresence {
                                source: true,
                                target: false,
                                source_requested: true,
                                target_requested: false,
                                source_state: EarlySidePresence::Present,
                                target_state: EarlySidePresence::Absent,
                            };
                            let early = EarlyHints {
                                source: Some(hints),
                                target: None,
                            };
                            if policy.names(
                                &h_lane.req.context,
                                relative,
                                name_ref,
                                presence,
                                early,
                            ) == NameAdmission::Prune
                            {
                                h_lane.pruned += 1;
                            } else {
                                admitting_lanes.push(h_idx);
                            }
                        }
                        if admitting_lanes.is_empty() {
                            continue;
                        }
                        let slot_idx = slots.len();
                        let name = entry.file_name();
                        let rel = join_rel_name(relative, &name);
                        slots.push(LiveEntrySlot {
                            name,
                            rel,
                            donor: DonorSlot::Cell(Arc::new(AcquisitionCell::listed(entry))),
                            targets: TargetSlots::Empty,
                            target_not_requested: false,
                            declared_role: None,
                        });
                        for &h_idx in &admitting_lanes {
                            healthy_lanes[h_idx].admitted.push(slot_idx);
                        }
                    }
                }
            } else if lanes.len() == 1 && lanes[0].sides.target {
                // Tight 2-way merge (donor + 1 target lane): zero BTreeMap, zero auxiliary Vecs,
                // zero pre-prune allocations!
                let lane = lanes.into_iter().next().expect("single lane");
                let mut donor_entries: Vec<observe::Entry> = Vec::new();
                let mut donor_err: Option<Arc<Error>> = None;
                if lane.sides.source {
                    let donor_dir = join_rel(source_root, relative);
                    let donor_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Donor,
                    };
                    match listed_entries(&donor_dir, &donor_acq) {
                        Ok(items) => donor_entries = items,
                        Err(e) => donor_err = Some(Arc::new(e)),
                    }
                }
                let mut target_iter: Option<std::vec::IntoIter<observe::Entry>> = None;
                if lane.sides.source
                    && let Some(err) = donor_err
                {
                    failed_lanes.push(GroupLaneFailure {
                        lane: lane.lane,
                        stage: "read_dir(donor)",
                        relative: relative.to_owned(),
                        error: err,
                    });
                } else {
                    let target_dir = join_rel(lane.target_root, relative);
                    let target_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Target(lane.lane),
                    };
                    match listed_entries(&target_dir, &target_acq) {
                        Ok(items) => {
                            healthy_lanes.push(HealthyLaneState {
                                req: lane,
                                admitted: Vec::new(),
                                pruned: 0,
                            });
                            target_iter = Some(items.into_iter());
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
                if any_source {
                    if healthy_lanes.iter().any(|l| l.req.sides.target) {
                        counters.record_donor_paired_listing();
                    } else {
                        counters.record_donor_opaque_listing();
                    }
                }
                if let Some(mut target_iter) = target_iter {
                    let h_lane = &mut healthy_lanes[0];
                    let sides = h_lane.req.sides;
                    let mut donor_iter = if sides.source {
                        donor_entries.into_iter()
                    } else {
                        Vec::new().into_iter()
                    };
                    loop {
                        let cmp = match (
                            donor_iter.as_slice().first(),
                            target_iter.as_slice().first(),
                        ) {
                            (Some(d), Some(t)) => {
                                d.name().as_encoded_bytes().cmp(t.name().as_encoded_bytes())
                            }
                            (Some(_), None) => std::cmp::Ordering::Less,
                            (None, Some(_)) => std::cmp::Ordering::Greater,
                            (None, None) => break,
                        };
                        let (src_present, tgt_present, admitted) = {
                            let (src_present, tgt_present, name_ref, early) = match cmp {
                                std::cmp::Ordering::Less => {
                                    let d = donor_iter.as_slice().first().expect("donor head");
                                    (
                                        true,
                                        false,
                                        d.name(),
                                        EarlyHints {
                                            source: Some(d.hints()),
                                            target: None,
                                        },
                                    )
                                }
                                std::cmp::Ordering::Greater => {
                                    let t = target_iter.as_slice().first().expect("target head");
                                    (
                                        false,
                                        true,
                                        t.name(),
                                        EarlyHints {
                                            source: None,
                                            target: Some(t.hints()),
                                        },
                                    )
                                }
                                std::cmp::Ordering::Equal => {
                                    let d = donor_iter.as_slice().first().expect("donor head");
                                    let t = target_iter.as_slice().first().expect("target head");
                                    (
                                        true,
                                        true,
                                        d.name(),
                                        EarlyHints {
                                            source: Some(d.hints()),
                                            target: Some(t.hints()),
                                        },
                                    )
                                }
                            };
                            let presence = SidePresence {
                                source: src_present,
                                target: tgt_present,
                                source_requested: !peer_only && sides.source,
                                target_requested: true,
                                source_state: if src_present {
                                    EarlySidePresence::Present
                                } else if peer_only {
                                    EarlySidePresence::NotRequested
                                } else {
                                    EarlySidePresence::Absent
                                },
                                target_state: if tgt_present {
                                    EarlySidePresence::Present
                                } else {
                                    EarlySidePresence::Absent
                                },
                            };
                            let ok = policy.names(
                                &h_lane.req.context,
                                relative,
                                name_ref,
                                presence,
                                early,
                            ) == NameAdmission::Observe;
                            (src_present, tgt_present, ok)
                        };
                        if !admitted {
                            h_lane.pruned += 1;
                            if src_present {
                                let _ = donor_iter.next();
                            }
                            if tgt_present {
                                let _ = target_iter.next();
                            }
                            continue;
                        }
                        let d_entry = src_present.then(|| donor_iter.next().expect("donor head"));
                        let t_entry = tgt_present.then(|| target_iter.next().expect("target head"));
                        let name = d_entry
                            .as_ref()
                            .or(t_entry.as_ref())
                            .expect("at least one present")
                            .file_name();
                        let rel = join_rel_name(relative, &name);
                        let donor = if peer_only {
                            DonorSlot::NotRequested
                        } else {
                            match d_entry {
                                Some(e) => DonorSlot::Cell(Arc::new(AcquisitionCell::listed(e))),
                                None => DonorSlot::Absent,
                            }
                        };
                        let targets = match t_entry {
                            Some(e) => TargetSlots::OneCell(
                                h_lane.req.lane,
                                Arc::new(AcquisitionCell::listed(e)),
                            ),
                            None => TargetSlots::Empty,
                        };
                        let slot_idx = slots.len();
                        slots.push(LiveEntrySlot {
                            name,
                            rel,
                            donor,
                            targets,
                            target_not_requested: false,
                            declared_role: None,
                        });
                        h_lane.admitted.push(slot_idx);
                    }
                }
            } else {
                let mut donor_entries: Vec<observe::Entry> = Vec::new();
                let mut donor_err: Option<Arc<Error>> = None;
                if any_source {
                    let donor_dir = join_rel(source_root, relative);
                    let donor_acq = CountingAcquire {
                        inner: acquire,
                        counters: &counters,
                        side: CountSide::Donor,
                    };
                    match listed_entries(&donor_dir, &donor_acq) {
                        Ok(items) => donor_entries = items,
                        Err(e) => donor_err = Some(Arc::new(e)),
                    }
                }

                let mut healthy_target_iters: Vec<Option<std::vec::IntoIter<observe::Entry>>> =
                    Vec::with_capacity(lanes.len());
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
                        match listed_entries(&target_dir, &target_acq) {
                            Ok(items) => {
                                healthy_lanes.push(HealthyLaneState {
                                    req: lane,
                                    admitted: Vec::new(),
                                    pruned: 0,
                                });
                                healthy_target_iters.push(Some(items.into_iter()));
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
                        healthy_lanes.push(HealthyLaneState {
                            req: lane,
                            admitted: Vec::new(),
                            pruned: 0,
                        });
                        healthy_target_iters.push(None);
                    }
                }

                if any_source {
                    if healthy_lanes.iter().any(|l| l.req.sides.target) {
                        counters.record_donor_paired_listing();
                    } else {
                        counters.record_donor_opaque_listing();
                    }
                }

                if !healthy_lanes.is_empty() {
                    let any_healthy_source = healthy_lanes.iter().any(|l| l.req.sides.source);
                    let donor_iter = if any_healthy_source {
                        donor_entries.into_iter()
                    } else {
                        Vec::new().into_iter()
                    };
                    merge_k_way_early_admission(
                        policy,
                        relative,
                        &mut healthy_lanes,
                        donor_iter,
                        &mut healthy_target_iters,
                        peer_only,
                        &mut slots,
                    );
                }
            }
        }
        ResolvedDirectoryInput::Exact(declared_entries) => {
            is_focused = true;
            let mut union_map: BTreeMap<NativeName, (bool, bool, DeclaredRole)> = BTreeMap::new();
            for decl in declared_entries {
                if !native_name(&decl.name) {
                    let err = Arc::new(Error::Io {
                        path: join_rel(relative, Path::new(&decl.name)),
                        operation: "validate declared entry",
                        source: std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "declared name must be a single normal basename",
                        ),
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
                            is_focused: true,
                            authority,
                            resources,
                            counters,
                            donor_sharing: crate::sharing::DonorSharingCache::new(),
                        },
                        failed_lanes,
                    };
                }
                let entry_val = (
                    decl.source_requested,
                    decl.target_requested,
                    DeclaredRole::Endpoint,
                );
                match union_map.entry(NativeName(decl.name.clone())) {
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(entry_val);
                    }
                    std::collections::btree_map::Entry::Occupied(o) => {
                        if *o.get() != entry_val {
                            let err = Arc::new(Error::Io {
                                path: join_rel(relative, Path::new(&decl.name)),
                                operation: "validate declared entry",
                                source: std::io::Error::new(
                                    std::io::ErrorKind::InvalidInput,
                                    "conflicting duplicate declared entry for basename",
                                ),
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
                                    is_focused: true,
                                    authority,
                                    resources,
                                    counters,
                                    donor_sharing: crate::sharing::DonorSharingCache::new(),
                                },
                                failed_lanes,
                            };
                        }
                    }
                }
            }
            healthy_lanes.extend(lanes.into_iter().map(|req| HealthyLaneState {
                req,
                admitted: Vec::new(),
                pruned: 0,
            }));
            admit_declared_entries(
                policy,
                relative,
                &mut healthy_lanes,
                union_map
                    .into_iter()
                    .map(|(NativeName(n), (s, t, r))| (n, s, t, r)),
                peer_only,
                &mut slots,
            );
        }
        ResolvedDirectoryInput::Focused(focused_entries) => {
            is_focused = true;
            let mut union_map: BTreeMap<NativeName, (bool, bool, DeclaredRole)> = BTreeMap::new();
            for focused in focused_entries {
                let decl = &focused.entry;
                if !native_name(&decl.name) {
                    let err = Arc::new(Error::Io {
                        path: join_rel(relative, Path::new(&decl.name)),
                        operation: "validate declared entry",
                        source: std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "declared name must be a single normal basename",
                        ),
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
                            is_focused: true,
                            authority,
                            resources,
                            counters,
                            donor_sharing: crate::sharing::DonorSharingCache::new(),
                        },
                        failed_lanes,
                    };
                }
                let entry_val = (decl.source_requested, decl.target_requested, focused.role);
                match union_map.entry(NativeName(decl.name.clone())) {
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(entry_val);
                    }
                    std::collections::btree_map::Entry::Occupied(o) => {
                        if *o.get() != entry_val {
                            let err = Arc::new(Error::Io {
                                path: join_rel(relative, Path::new(&decl.name)),
                                operation: "validate declared entry",
                                source: std::io::Error::new(
                                    std::io::ErrorKind::InvalidInput,
                                    "conflicting duplicate declared entry for basename",
                                ),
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
                                    is_focused: true,
                                    authority,
                                    resources,
                                    counters,
                                    donor_sharing: crate::sharing::DonorSharingCache::new(),
                                },
                                failed_lanes,
                            };
                        }
                    }
                }
            }
            healthy_lanes.extend(lanes.into_iter().map(|req| HealthyLaneState {
                req,
                admitted: Vec::new(),
                pruned: 0,
            }));
            admit_declared_entries(
                policy,
                relative,
                &mut healthy_lanes,
                union_map
                    .into_iter()
                    .map(|(NativeName(n), (s, t, r))| (n, s, t, r)),
                peer_only,
                &mut slots,
            );
        }
        ResolvedDirectoryInput::TargetCensus => {
            is_focused = false;
            // Complete target-only census: ZERO donor readdir and ZERO donor lstat!
            let single_target_fast_path = lanes.len() == 1 && lanes[0].sides.target;
            if single_target_fast_path {
                let lane = lanes.into_iter().next().expect("single lane");
                let target_dir = join_rel(lane.target_root, relative);
                let target_acq = CountingAcquire {
                    inner: acquire,
                    counters: &counters,
                    side: CountSide::Target(lane.lane),
                };
                match listed_entries(&target_dir, &target_acq) {
                    Ok(items) => {
                        let lane_id = lane.lane;
                        healthy_lanes.push(HealthyLaneState {
                            req: lane,
                            admitted: Vec::new(),
                            pruned: 0,
                        });
                        let h_lane = &mut healthy_lanes[0];
                        for entry in items {
                            let presence = SidePresence {
                                source: false,
                                target: true,
                                source_requested: false,
                                target_requested: true,
                                source_state: EarlySidePresence::NotRequested,
                                target_state: EarlySidePresence::Present,
                            };
                            let early = EarlyHints {
                                source: None,
                                target: Some(entry.hints()),
                            };
                            if policy.names(
                                &h_lane.req.context,
                                relative,
                                entry.name(),
                                presence,
                                early,
                            ) == NameAdmission::Prune
                            {
                                h_lane.pruned += 1;
                                continue;
                            }
                            let slot_idx = slots.len();
                            let name = entry.file_name();
                            let rel = join_rel_name(relative, &name);
                            slots.push(LiveEntrySlot {
                                name,
                                rel,
                                donor: DonorSlot::NotRequested,
                                targets: TargetSlots::OneCell(
                                    lane_id,
                                    Arc::new(AcquisitionCell::listed(entry)),
                                ),
                                target_not_requested: false,
                                declared_role: None,
                            });
                            h_lane.admitted.push(slot_idx);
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
                let mut healthy_target_iters: Vec<Option<std::vec::IntoIter<observe::Entry>>> =
                    Vec::with_capacity(lanes.len());
                for lane in lanes {
                    if !lane.sides.target {
                        failed_lanes.push(GroupLaneFailure {
                            lane: lane.lane,
                            stage: "target_census",
                            relative: relative.to_owned(),
                            error: Arc::new(Error::Io {
                                path: join_rel(lane.target_root, relative),
                                operation: "target census",
                                source: std::io::Error::new(
                                    std::io::ErrorKind::InvalidInput,
                                    "target census requires a real target route",
                                ),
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
                    match listed_entries(&target_dir, &target_acq) {
                        Ok(items) => {
                            healthy_lanes.push(HealthyLaneState {
                                req: lane,
                                admitted: Vec::new(),
                                pruned: 0,
                            });
                            healthy_target_iters.push(Some(items.into_iter()));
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
                if !healthy_lanes.is_empty() {
                    merge_k_way_early_admission(
                        policy,
                        relative,
                        &mut healthy_lanes,
                        Vec::new().into_iter(),
                        &mut healthy_target_iters,
                        true,
                        &mut slots,
                    );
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

    for h_lane in healthy_lanes {
        let lane_req = h_lane.req;
        let admitted_slots = h_lane.admitted;
        let pruned_names = h_lane.pruned;
        let lane = lane_req.lane;
        let sides = lane_req.sides;
        let ctx = lane_req.context;
        let target_root = lane_req.target_root;
        let target_acq = CountingAcquire {
            inner: acquire,
            counters: &counters,
            side: CountSide::Target(lane),
        };

        // Resolve any deferred declared slots ONCE before parallel/sequential evaluation.
        if is_focused {
            let mut deferred_failure: Option<GroupLaneFailure> = None;
            for &slot_idx in &admitted_slots {
                let slot = &mut slots[slot_idx];
                if sides.source
                    && let DonorSlot::Deferred(resolved) = &mut slot.donor
                {
                    let res = resolved.get_or_insert_with(|| {
                        lookup_optional(&join_rel(source_root, &slot.rel), &donor_acq)
                    });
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
                if sides.target {
                    let rel_ref = &slot.rel;
                    if let Some(TargetSlot::Deferred(resolved)) = slot.targets.get_mut(lane) {
                        let res = resolved.get_or_insert_with(|| {
                            lookup_optional(&join_rel(target_root, rel_ref), &target_acq)
                        });
                        if let Err(err) = res {
                            deferred_failure = Some(GroupLaneFailure {
                                lane,
                                stage: "lstat(target)",
                                relative: rel_ref.clone(),
                                error: err.clone(),
                            });
                            break;
                        }
                    }
                }
            }
            if let Some(fail) = deferred_failure {
                failed_lanes.push(fail);
                continue;
            }
        }

        // Stage 2 & 3: kind resolution, `shape()`, demanded acquisition, and recipe comparison.
        // Because `ObservationPolicy` is `Sync` and `AcquisitionCell` is thread-safe,
        // within-group evaluation can run in parallel when `execution == Execution::Parallel`.
        let lane_xattrs: Mutex<BTreeMap<usize, EntryXattrSlot>> = Mutex::new(BTreeMap::new());
        match evaluate_lane_slots(
            &admitted_slots,
            execution,
            |entry_idx, &slot_idx, observed_recipe| {
                let slot = &slots[slot_idx];
                evaluate_lane_slot(
                    policy,
                    &ctx,
                    lane,
                    sides,
                    relative,
                    entry_idx,
                    slot_idx,
                    slot,
                    slot.target_not_requested,
                    &donor_acq,
                    &target_acq,
                    &counters,
                    &scratch,
                    &lane_xattrs,
                    observed_recipe,
                )
            },
        ) {
            Ok((lane_entries, observed_recipe)) => {
                live_lanes.push(LiveLaneData {
                    lane,
                    sides,
                    context: ctx,
                    target_route: lane_req.target_route,
                    entries: lane_entries,
                    xattrs: lane_xattrs
                        .into_inner()
                        .expect("lane xattrs mutex poisoned"),
                    pruned_names,
                    observed_recipe,
                });
            }
            Err(fail) => failed_lanes.push(fail),
        }
    }

    let mut group = ObservedGroup {
        relative: relative.to_owned(),
        source_route,
        slots,
        lanes: live_lanes,
        is_focused,
        authority,
        resources,
        counters,
        donor_sharing: crate::sharing::DonorSharingCache::new(),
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

    GroupObservation {
        group,
        failed_lanes,
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_lane_slot<P: ObservationPolicy, A: Acquire>(
    policy: &P,
    ctx: &P::Context,
    lane: usize,
    sides: Sides,
    relative: &Path,
    entry_idx: usize,
    slot_idx: usize,
    slot: &LiveEntrySlot,
    target_not_requested: bool,
    donor_acq: &CountingAcquire<'_, A>,
    target_acq: &CountingAcquire<'_, A>,
    counters: &ObservationCounters,
    scratch: &crate::recipe_acquire::Scratch,
    lane_xattrs: &Mutex<BTreeMap<usize, EntryXattrSlot>>,
    observed_recipe: &mut ObservedRecipe,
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
        slot.target_cell(lane)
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
            DonorSlot::Absent | DonorSlot::Deferred(Some(Ok(None))) => {
                SourceObservation::Observed(Available::Absent)
            }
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
        && matches!(
            (src_k, tgt_k),
            (Some(Kind::File), Some(Kind::File)) | (Some(Kind::Symlink), Some(Kind::Symlink))
        );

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
        let meta = cell
            .acquire_metadata(donor_acq)
            .map_err(|e| GroupLaneFailure {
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
        let meta = cell
            .acquire_metadata(target_acq)
            .map_err(|e| GroupLaneFailure {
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
        let link = cell
            .acquire_link(target_acq)
            .map_err(|e| GroupLaneFailure {
                lane,
                stage: "read_link(target)",
                relative: slot.rel.clone(),
                error: e,
            })?;
        target_link = Some(Ok(link));
    }

    // Opt-in extended attribute acquisition (ZERO syscalls and ZERO locks when `xattrs == None`).
    let mut source_xattrs = None;
    let mut target_xattrs = None;
    if let Some(ns) = effective_demand.source.xattrs
        && let Some(cell) = donor_cell
    {
        let obs = cell
            .acquire_xattrs(ns, donor_acq)
            .map_err(|e| GroupLaneFailure {
                lane,
                stage: "read_xattrs(donor)",
                relative: slot.rel.clone(),
                error: e,
            })?;
        source_xattrs = Some(Ok(obs));
    }
    if let Some(ns) = effective_demand.target.xattrs
        && let Some(cell) = target_cell
    {
        let obs = cell
            .acquire_xattrs(ns, target_acq)
            .map_err(|e| GroupLaneFailure {
                lane,
                stage: "read_xattrs(target)",
                relative: slot.rel.clone(),
                error: e,
            })?;
        target_xattrs = Some(Ok(obs));
    }
    if source_xattrs.is_some() || target_xattrs.is_some() {
        let mut guard = lane_xattrs.lock().expect("lane xattrs mutex poisoned");
        guard.insert(
            entry_idx,
            EntryXattrSlot {
                source: source_xattrs,
                target: target_xattrs,
            },
        );
    }

    // Evaluate comparison recipe ONLY for compatible leaves when Assessment::Compare.
    let mut source_comparison = None;
    let mut target_comparison = None;
    let mut paired_comparison = None;
    let mut terminal_comparison = None;

    let (omitted, comparison) = match recipe_opt {
        None => (true, Comparison::NotAssessed),
        Some(recipe) => {
            if matches!(source_kind, SourceObservation::NotRequested)
                || matches!(target_kind, Available::NotRequested)
            {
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
                    source: SourceObservation::Observed(Available::Present(
                        src_k.expect("present"),
                    )),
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

    if compatible_leaves && let Some(recipe) = recipe_opt {
        observed_recipe.record(recipe);
    }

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

struct HealthyLaneState<'a, C> {
    req: GroupLaneRequest<'a, C>,
    admitted: Vec<usize>,
    pruned: usize,
}

/// Clean k-way sorted cursor merge with per-admitting-target early admission.
///
/// Evaluates `policy.names()` directly on borrowed `Entry::name()` and `Entry::hints()`
/// BEFORE cloning any `OsString`, joining any `PathBuf`, or building any `AcquisitionCell`.
/// - If 0 lanes admit a name: all raw `Entry` handles are dropped in place (0 allocations).
/// - If >= 1 lane admits a name:
///   - A donor `AcquisitionCell` is built ONLY if `donor_matches` AND at least one admitting
///     lane has `sides.source == true`.
///   - A target `AcquisitionCell` is built ONLY for each lane that BOTH had a matching target
///     `Entry` AND admitted the name (non-admitting lanes' target `Entry`s are dropped in place).
#[allow(clippy::too_many_arguments)]
fn merge_k_way_early_admission<P: ObservationPolicy>(
    policy: &P,
    relative: &Path,
    healthy_lanes: &mut [HealthyLaneState<'_, P::Context>],
    mut donor_iter: std::vec::IntoIter<observe::Entry>,
    target_iters: &mut [Option<std::vec::IntoIter<observe::Entry>>],
    is_target_census: bool,
    slots: &mut Vec<LiveEntrySlot>,
) {
    let mut active_targets: Vec<usize> = target_iters
        .iter()
        .enumerate()
        .filter_map(|(i, it)| {
            it.as_ref()
                .is_some_and(|v| !v.as_slice().is_empty())
                .then_some(i)
        })
        .collect();
    let mut matched_targets: Vec<usize> = Vec::with_capacity(active_targets.len());
    let mut admitting_lanes: Vec<usize> = Vec::with_capacity(healthy_lanes.len());
    let mut admitting_matched_targets: Vec<usize> = Vec::with_capacity(active_targets.len());

    loop {
        matched_targets.clear();
        let mut min_name: Option<&OsStr> = None;
        let mut donor_matches = false;

        if let Some(d) = donor_iter.as_slice().first() {
            min_name = Some(d.name());
            donor_matches = true;
        }
        for &h_idx in &active_targets {
            if let Some(t) = target_iters[h_idx]
                .as_ref()
                .and_then(|it| it.as_slice().first())
            {
                let t_name = t.name();
                match min_name {
                    None => {
                        min_name = Some(t_name);
                        donor_matches = false;
                        matched_targets.clear();
                        matched_targets.push(h_idx);
                    }
                    Some(cur) => match t_name.as_encoded_bytes().cmp(cur.as_encoded_bytes()) {
                        std::cmp::Ordering::Less => {
                            min_name = Some(t_name);
                            donor_matches = false;
                            matched_targets.clear();
                            matched_targets.push(h_idx);
                        }
                        std::cmp::Ordering::Equal => {
                            matched_targets.push(h_idx);
                        }
                        std::cmp::Ordering::Greater => {}
                    },
                }
            }
        }

        let Some(name_ref) = min_name else {
            break;
        };

        admitting_lanes.clear();
        admitting_matched_targets.clear();
        let mut need_donor_cell = false;

        if donor_matches {
            let donor_hints = donor_iter.as_slice().first().expect("donor head").hints();
            let mut m_pos = 0usize;
            for (h_idx, h_lane) in healthy_lanes.iter_mut().enumerate() {
                let tgt_present =
                    if m_pos < matched_targets.len() && matched_targets[m_pos] == h_idx {
                        m_pos += 1;
                        true
                    } else {
                        false
                    };
                let src_present = h_lane.req.sides.source;
                if !src_present && !tgt_present {
                    continue;
                }
                let target_hints = if tgt_present {
                    target_iters[h_idx]
                        .as_ref()
                        .and_then(|it| it.as_slice().first())
                        .map(observe::Entry::hints)
                } else {
                    None
                };
                let presence = SidePresence {
                    source: src_present,
                    target: tgt_present,
                    source_requested: h_lane.req.sides.source,
                    target_requested: h_lane.req.sides.target,
                    source_state: if src_present {
                        EarlySidePresence::Present
                    } else {
                        EarlySidePresence::Absent
                    },
                    target_state: if tgt_present {
                        EarlySidePresence::Present
                    } else {
                        EarlySidePresence::Absent
                    },
                };
                let early = EarlyHints {
                    source: if src_present { Some(donor_hints) } else { None },
                    target: target_hints,
                };
                if policy.names(&h_lane.req.context, relative, name_ref, presence, early)
                    == NameAdmission::Prune
                {
                    h_lane.pruned += 1;
                } else {
                    admitting_lanes.push(h_idx);
                    if src_present {
                        need_donor_cell = true;
                    }
                    if tgt_present {
                        admitting_matched_targets.push(h_idx);
                    }
                }
            }
        } else {
            // Donor does not have `name_ref`: ONLY lanes in `matched_targets` have `tgt_present == true`!
            for &h_idx in &matched_targets {
                let h_lane = &mut healthy_lanes[h_idx];
                let target_hints = target_iters[h_idx]
                    .as_ref()
                    .and_then(|it| it.as_slice().first())
                    .map(observe::Entry::hints);
                let presence = SidePresence {
                    source: false,
                    target: true,
                    source_requested: !is_target_census && h_lane.req.sides.source,
                    target_requested: true,
                    source_state: if is_target_census {
                        EarlySidePresence::NotRequested
                    } else {
                        EarlySidePresence::Absent
                    },
                    target_state: EarlySidePresence::Present,
                };
                let early = EarlyHints {
                    source: None,
                    target: target_hints,
                };
                if policy.names(&h_lane.req.context, relative, name_ref, presence, early)
                    == NameAdmission::Prune
                {
                    h_lane.pruned += 1;
                } else {
                    admitting_lanes.push(h_idx);
                    admitting_matched_targets.push(h_idx);
                }
            }
        }

        // Borrow of `name_ref` ends here; pop and consume or drop matched heads.
        let mut any_exhausted = false;
        if admitting_lanes.is_empty() {
            if donor_matches {
                let _ = donor_iter.next();
            }
            for &h_idx in &matched_targets {
                let it = target_iters[h_idx].as_mut().expect("matched target iter");
                let _ = it.next();
                if it.as_slice().is_empty() {
                    any_exhausted = true;
                }
            }
        } else {
            let mut slot_name: Option<OsString> = None;
            let donor = if is_target_census {
                DonorSlot::NotRequested
            } else if donor_matches {
                let d_entry = donor_iter.next().expect("donor head");
                slot_name = Some(d_entry.file_name());
                if need_donor_cell {
                    DonorSlot::Cell(Arc::new(AcquisitionCell::listed(d_entry)))
                } else {
                    // No admitting lane uses source; drop donor `Entry` without allocating a cell.
                    DonorSlot::Absent
                }
            } else {
                DonorSlot::Absent
            };

            let target_count = admitting_matched_targets.len();
            let mut targets = if target_count <= 1 {
                TargetSlots::Empty
            } else {
                TargetSlots::Many(Vec::with_capacity(target_count))
            };
            let mut adm_pos = 0usize;
            for &h_idx in &matched_targets {
                let it = target_iters[h_idx].as_mut().expect("matched target iter");
                let t_entry = it.next().expect("matched target head");
                if it.as_slice().is_empty() {
                    any_exhausted = true;
                }
                let lane_admitted_this = if adm_pos < admitting_matched_targets.len()
                    && admitting_matched_targets[adm_pos] == h_idx
                {
                    adm_pos += 1;
                    true
                } else {
                    false
                };
                if lane_admitted_this {
                    if slot_name.is_none() {
                        slot_name = Some(t_entry.file_name());
                    }
                    let lane_id = healthy_lanes[h_idx].req.lane;
                    let cell = Arc::new(AcquisitionCell::listed(t_entry));
                    match &mut targets {
                        TargetSlots::Empty => targets = TargetSlots::OneCell(lane_id, cell),
                        TargetSlots::OneCell(_, _) => {
                            unreachable!("target_count <= 1 already handled")
                        }
                        TargetSlots::Many(vec) => vec.push((lane_id, TargetSlot::Cell(cell))),
                    }
                }
                // Non-admitting matched target `Entry` is dropped right here with 0 allocations!
            }

            let name = slot_name.expect("at least one admitting entry provides name");
            let rel = join_rel_name(relative, &name);
            let slot_idx = slots.len();
            slots.push(LiveEntrySlot {
                name,
                rel,
                donor,
                targets,
                target_not_requested: false,
                declared_role: None,
            });
            for &h_idx in &admitting_lanes {
                healthy_lanes[h_idx].admitted.push(slot_idx);
            }
        }

        if any_exhausted {
            active_targets.retain(|&h_idx| {
                target_iters[h_idx]
                    .as_ref()
                    .is_some_and(|it| !it.as_slice().is_empty())
            });
        }
    }
}

fn admit_declared_entries<P: ObservationPolicy>(
    policy: &P,
    relative: &Path,
    healthy_lanes: &mut [HealthyLaneState<'_, P::Context>],
    entries: impl IntoIterator<Item = (OsString, bool, bool, DeclaredRole)>,
    peer_only: bool,
    slots: &mut Vec<LiveEntrySlot>,
) {
    let mut admitting_lanes: Vec<usize> = Vec::with_capacity(healthy_lanes.len());
    for (name, source_requested, target_requested, role) in entries {
        admitting_lanes.clear();
        let mut target_admitting_count = 0usize;
        for (h_idx, h_lane) in healthy_lanes.iter_mut().enumerate() {
            let src_req = !peer_only && h_lane.req.sides.source && source_requested;
            let tgt_req = h_lane.req.sides.target && target_requested;
            if !src_req && !tgt_req {
                continue;
            }
            let presence = SidePresence {
                source: false,
                target: false,
                source_requested: src_req,
                target_requested: tgt_req,
                source_state: if src_req {
                    EarlySidePresence::Requested
                } else {
                    EarlySidePresence::NotRequested
                },
                target_state: if tgt_req {
                    EarlySidePresence::Requested
                } else {
                    EarlySidePresence::NotRequested
                },
            };
            if policy.names(
                &h_lane.req.context,
                relative,
                &name,
                presence,
                EarlyHints::default(),
            ) == NameAdmission::Prune
            {
                h_lane.pruned += 1;
            } else {
                admitting_lanes.push(h_idx);
                if tgt_req {
                    target_admitting_count += 1;
                }
            }
        }
        if admitting_lanes.is_empty() {
            continue;
        }
        let donor = if !peer_only && source_requested {
            DonorSlot::Deferred(None)
        } else {
            // CRITICAL: `NotRequested` never performs any donor syscall!
            DonorSlot::NotRequested
        };
        let targets = if target_requested && target_admitting_count > 0 {
            let mut vec = Vec::with_capacity(target_admitting_count);
            for &h_idx in &admitting_lanes {
                let lane_req = &healthy_lanes[h_idx].req;
                if lane_req.sides.target {
                    vec.push((lane_req.lane, TargetSlot::Deferred(None)));
                }
            }
            TargetSlots::Many(vec)
        } else {
            TargetSlots::Empty
        };
        let rel = join_rel_name(relative, &name);
        let slot_idx = slots.len();
        slots.push(LiveEntrySlot {
            name,
            rel,
            donor,
            targets,
            target_not_requested: !target_requested,
            declared_role: Some(role),
        });
        for &h_idx in &admitting_lanes {
            healthy_lanes[h_idx].admitted.push(slot_idx);
        }
    }
}

fn listed_entries(path: &Path, acquire: &impl Acquire) -> Result<Vec<observe::Entry>, Error> {
    let mut entries = acquire.list(path)?;
    entries.sort_unstable_by(|a, b| a.name().as_encoded_bytes().cmp(b.name().as_encoded_bytes()));
    if entries
        .windows(2)
        .any(|p| p[0].name().as_encoded_bytes() == p[1].name().as_encoded_bytes())
    {
        return Err(Error::io(
            path.to_owned(),
            "read directory entry",
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "duplicate physical listing name",
            ),
        ));
    }
    Ok(entries)
}

fn join_rel_name(relative: &Path, name: &OsStr) -> PathBuf {
    if relative.as_os_str().is_empty() {
        PathBuf::from(name)
    } else {
        relative.join(name)
    }
}

fn lookup_optional(
    path: &Path,
    acquire: &impl Acquire,
) -> Result<Option<Arc<AcquisitionCell>>, Arc<Error>> {
    match acquire.path_metadata(path) {
        Ok(metadata) => Ok(Some(Arc::new(AcquisitionCell::lookup(
            path.to_owned(),
            Arc::new(metadata),
        )))),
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

fn evaluate_lane_slots<T: Sync, E: Send, Err: Send>(
    items: &[T],
    execution: Execution,
    f: impl Fn(usize, &T, &mut ObservedRecipe) -> Result<E, Err> + Sync + Send,
) -> Result<(Vec<E>, ObservedRecipe), Err> {
    #[cfg(feature = "parallel")]
    if execution == Execution::Parallel && items.len() > 1 {
        use rayon::prelude::*;

        struct ParallelRecipeFolder<'a> {
            shared: &'a Mutex<ObservedRecipe>,
            local: ObservedRecipe,
        }
        impl Drop for ParallelRecipeFolder<'_> {
            fn drop(&mut self) {
                if self.local != ObservedRecipe::None
                    && let Ok(mut guard) = self.shared.lock()
                {
                    guard.merge(self.local);
                }
            }
        }

        let shared_recipe = Mutex::new(ObservedRecipe::None);
        let results: Vec<_> = items
            .par_iter()
            .enumerate()
            .map_init(
                || ParallelRecipeFolder {
                    shared: &shared_recipe,
                    local: ObservedRecipe::None,
                },
                |folder, (i, item)| f(i, item, &mut folder.local),
            )
            .collect();
        let observed_recipe = shared_recipe
            .into_inner()
            .expect("lane observed recipe mutex poisoned");
        let mut entries = Vec::with_capacity(results.len());
        for res in results {
            entries.push(res?);
        }
        return Ok((entries, observed_recipe));
    }

    let _ = execution;
    let mut entries = Vec::with_capacity(items.len());
    let mut observed_recipe = ObservedRecipe::None;
    for (i, item) in items.iter().enumerate() {
        entries.push(f(i, item, &mut observed_recipe)?);
    }
    Ok((entries, observed_recipe))
}

#[cfg(not(test))]
mod manifest_query_metrics {
    #[inline(always)]
    pub(super) fn record_collapse_row_visit() {}

    #[inline(always)]
    pub(super) fn record_requested_row_visit() {}
}

#[cfg(test)]
pub(crate) mod manifest_query_metrics {
    use std::cell::Cell;

    thread_local! {
        static COLLAPSE_ROW_VISITS: Cell<u64> = const { Cell::new(0) };
        static REQUESTED_ROW_VISITS: Cell<u64> = const { Cell::new(0) };
    }

    #[inline]
    pub(super) fn record_collapse_row_visit() {
        COLLAPSE_ROW_VISITS.with(|c| c.set(c.get() + 1));
    }

    #[inline]
    pub(super) fn record_requested_row_visit() {
        REQUESTED_ROW_VISITS.with(|c| c.set(c.get() + 1));
    }

    pub(crate) fn reset() {
        COLLAPSE_ROW_VISITS.with(|c| c.set(0));
        REQUESTED_ROW_VISITS.with(|c| c.set(0));
    }

    pub(crate) fn collapse_row_visits() -> u64 {
        COLLAPSE_ROW_VISITS.with(Cell::get)
    }

    pub(crate) fn requested_row_visits() -> u64 {
        REQUESTED_ROW_VISITS.with(Cell::get)
    }
}
