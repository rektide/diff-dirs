//! Complete desired/owned manifest execution. Native authority remains with the
//! caller; physical equality never confers occupied-name replacement permission.
mod manifest;
mod selection;
mod walker;

use std::ffi::OsStr;
use std::fmt;
use std::fs::Metadata;
use std::path::{Path, PathBuf};

use diff_dirs_tree_inspect::observation::{Available, SourceObservation};
use diff_dirs_tree_inspect::{
    CheckError, Comparison, DesiredInput, EarlyFacts, Kind, LeafId, NodeId, Side, SideDemands,
    SourceSession,
};
pub use diff_dirs_tree_inspect::{LeafExpectation, LeafKind, ManifestId};
pub use manifest::{OwnedLeafSet, PreparedLeafList};

use crate::{EffectBinding, Failure, Report};

/// Stable caller identity for a receiver lane.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TargetId(pub String);

impl From<&str> for TargetId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for TargetId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl fmt::Display for TargetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Request/setup error returned before listed lane execution starts.
#[derive(Debug)]
pub enum ListedError {
    InvalidState(&'static str),
    Binding(Box<Failure>),
}

impl fmt::Display for ListedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidState(message) => f.write_str(message),
            Self::Binding(failure) => failure.fmt(f),
        }
    }
}

impl std::error::Error for ListedError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidState(_) => None,
            Self::Binding(failure) => Some(failure.as_ref()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesiredLeaf {
    pub relative: PathBuf,
    pub expected: LeafExpectation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListedIntent {
    CreateAbsent,
    RenewOwned,
    /// Retain compatible owned leaves under this explicit metadata heuristic.
    RefreshOwned(diff_dirs_tree_inspect::StatChecks),
}

/// Optional metadata work on successfully retained desired leaves. This does not
/// strengthen the equality heuristic or grant occupied-name authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RetainedAttributes {
    #[default]
    Preserve,
    /// Conform regular leaves with an exact executable expectation in place.
    /// Unix executable means any 0o111 bit. A mismatch sets/clears 0o111 while
    /// preserving all other permission bits; an already conforming mode is untouched.
    ManifestExecutable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListedMode {
    Declared,
    DesiredPreparation,
    CoupledRemoval,
}

/// Resolved relations describe these supplied indexes, not provider-discovered
/// native ownership. Routes can have no corresponding declaration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListedRelation {
    pub desired: Option<DesiredInput>,
    pub owned_leaf: Option<LeafId>,
    pub owned_directory: Option<NodeId>,
}

/// Directory route candidate presented to a [`ListedGuard`].
#[derive(Clone, Copy, Debug)]
pub struct ListedRouteCandidate<'a> {
    pub source_root: &'a Path,
    pub target_root: &'a Path,
    pub side: Side,
    pub relative: &'a Path,
    pub kind: Kind,
}

/// Entry candidate presented to a [`ListedGuard`].
#[derive(Clone, Copy, Debug)]
pub struct ListedEntryCandidate<'a> {
    pub source_root: &'a Path,
    pub target_root: &'a Path,
    pub parent: &'a Path,
    pub name: &'a OsStr,
    pub desired: Option<DesiredInput>,
    pub source_kind: SourceObservation<Available<Kind>>,
    pub target_kind: Available<Kind>,
    pub source_early: Option<EarlyFacts>,
    pub target_early: Option<EarlyFacts>,
    pub comparison: Comparison,
}

impl ListedEntryCandidate<'_> {
    pub fn relative(&self) -> PathBuf {
        if self.parent.as_os_str().is_empty() {
            PathBuf::from(self.name)
        } else {
            self.parent.join(self.name)
        }
    }
}

/// Observed coordinate presented to a [`ListedGuard`].
#[derive(Clone, Copy, Debug)]
pub enum ListedObserved<'a> {
    Route(ListedRouteCandidate<'a>),
    Entry(ListedEntryCandidate<'a>),
}

/// Per-side demand-masked facts passed to [`ListedGuard::check`].
#[derive(Clone, Copy, Debug)]
pub struct ListedSideFacts<'a> {
    pub early: Option<EarlyFacts>,
    pub kind: Kind,
    pub attributes: Available<&'a Metadata>,
    pub literal_link: Available<&'a Path>,
}

/// Demand-masked source and target facts passed to [`ListedGuard::check`].
#[derive(Clone, Copy, Debug, Default)]
pub struct ListedFacts<'a> {
    pub source: Option<ListedSideFacts<'a>>,
    pub target: Option<ListedSideFacts<'a>>,
}

#[derive(Clone, Copy, Debug)]
pub struct ListedCandidate<'a> {
    pub observed: ListedObserved<'a>,
    pub intent: ListedIntent,
    pub mode: ListedMode,
    pub relation: ListedRelation,
}

/// Pure additional refusal only: cannot drop an obligation or widen ownership.
/// A route may request attributes only on its identified side. An O-only/census
/// entry must not request source facts; this is an integration refusal, not I/O.
pub trait ListedGuard: Sync {
    fn demand(&self, _: ListedCandidate<'_>) -> SideDemands {
        SideDemands::default()
    }
    fn check(
        &self,
        candidate: ListedCandidate<'_>,
        facts: ListedFacts<'_>,
    ) -> Result<(), CheckError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoListedGuard;

impl ListedGuard for NoListedGuard {
    fn check(&self, _: ListedCandidate<'_>, _: ListedFacts<'_>) -> Result<(), CheckError> {
        Ok(())
    }
}

pub struct ListedTarget<'a, G: ListedGuard> {
    pub id: &'a TargetId,
    pub binding: &'a EffectBinding,
    pub owned: &'a OwnedLeafSet,
    pub intent: ListedIntent,
    pub guard: &'a G,
    pub retained_attributes: RetainedAttributes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ManifestCoverage {
    pub desired: u64,
    pub installed: u64,
    /// Desired leaves accepted in place; never installation/clone effects.
    pub retained: u64,
    pub owned_obsolete: u64,
    pub owned_retired: u64,
    pub complete: bool,
}

#[derive(Debug)]
pub struct ListedOutcome {
    pub id: TargetId,
    pub coverage: ManifestCoverage,
    /// Successful in-place executable corrections, including a failed lane's
    /// actual prefix. Not installs or no-op chmods. Listed-only work does not
    /// inflate ordinary Progress/Failure or serialized ordinary cursor totals.
    pub retained_permissions_set: u64,
    pub outcome: Result<Report, Failure>,
}

#[derive(Debug)]
pub struct ListedReport {
    pub outcomes: Vec<ListedOutcome>,
}

/// One coarse call with ordered independent lane outcomes. Every desired leaf is
/// a real obligation, including when neither physical tree contains its name.
/// All started scopes/staging close before return; there is no saved interior.
///
/// Prepare each distinct S/O once, then lend the immutable indexes to receivers.
/// Only `coverage.complete` on a successful lane proves this manifest finished;
/// it does not establish native revision/cache authority or compare tree equality.
/// A changed physical source phase requires a fresh `SourceSession`.
///
/// ```no_run
/// use diff_dirs_transfer_sync::{
///     CopyPolicy, DesiredLeaf, EffectBinding, LeafExpectation, LeafKind,
///     ListedIntent, ListedTarget, NoListedGuard, OwnedLeafSet,
///     PreparedLeafList, TargetId, reconcile_listed,
/// };
/// use diff_dirs_tree_inspect::SourceSession;
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let desired = PreparedLeafList::from_specs([DesiredLeaf {
///     relative: "bin/tool".into(),
///     expected: LeafExpectation::Exact {
///         kind: LeafKind::RegularFile,
///         executable: Some(true), // Unix executable-bit contract
///     },
/// }])?;
/// let owned = OwnedLeafSet::new(["bin/old-tool"])?;
/// let binding = EffectBinding::new("source", "receiver", CopyPolicy::ReflinkRequired)?;
/// let source = SourceSession::new(binding.source());
/// let id = TargetId::from("receiver");
/// let report = reconcile_listed(&source, &desired, &[ListedTarget {
///     id: &id, binding: &binding, owned: &owned,
///     intent: ListedIntent::RenewOwned, guard: &NoListedGuard,
///     retained_attributes: Default::default(),
/// }])?;
/// let lane = &report.outcomes[0];
/// assert!(lane.outcome.is_ok() && lane.coverage.complete);
/// // Only now may a native caller consider its own state-adoption protocol.
/// # Ok(())
/// # }
/// ```
pub fn reconcile_listed<G: ListedGuard>(
    source: &SourceSession,
    desired: &PreparedLeafList,
    targets: &[ListedTarget<'_, G>],
) -> Result<ListedReport, ListedError> {
    walker::run(source, desired, targets)
}
