use std::ffi::{OsStr, OsString};
use std::fmt::Debug;
use std::path::{Path, PathBuf};

use crate::cell::{Available, ComparisonRecipe, SideDemands, SidePresence, SourceObservation};
use crate::fs::{EarlyHints, Kind};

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

/// Policy-level refusal/validation error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyError(pub String);

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PolicyError {}

/// Information handed to `ObservationPolicy::bind_root` before any directory listing.
#[derive(Clone, Copy, Debug)]
pub struct RootBinding<'a> {
    pub lane: usize,
    pub source_root: &'a Path,
    pub target_root: &'a Path,
    pub source_kind: Option<Kind>,
    pub target_kind: Option<Kind>,
}

/// Result of explicit root binding (replaces synthetic 1-slot `RootGated`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootAdmission<C> {
    /// Enter the root with the given initial context and physical sides.
    Enter { context: C, sides: Sides },
    /// Prune this lane at the root before listing any directory (zero `readdir`).
    Prune,
}

/// Pre-stat name admission returned by `ObservationPolicy::names`.
/// Strictly an observation boundary—never an `Action`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameAdmission {
    Observe,
    Prune,
}

/// Post-kind assessment choice returned by `ObservationPolicy::shape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assessment {
    Compare(ComparisonRecipe),
    Omit,
}

/// Optional policy-suggested child descent (Design Fork 1: policy computes default child
/// context + sides; consumer may accept or override on `GroupVisit::commit`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildDescent<C> {
    pub sides: Sides,
    pub context: C,
}

/// Input to `ObservationPolicy::shape` after kind resolution, before full metadata/content reads.
#[derive(Clone, Copy, Debug)]
pub struct ShapeInput<'a> {
    pub lane: usize,
    pub parent_rel: &'a Path,
    pub name: &'a OsStr,
    pub source_kind: SourceObservation<Available<Kind>>,
    pub target_kind: Available<Kind>,
    pub source_early: Option<EarlyHints>,
    pub target_early: Option<EarlyHints>,
}

/// Output of `ObservationPolicy::shape`. Contains ZERO sync/effect `Action` types.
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
            demands: SideDemands::NONE,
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
/// Compile-time guarantee: this trait and crate have ZERO dependency on any sync or
/// filesystem-mutation type.
pub trait ObservationPolicy: Sync {
    type Context: Clone + Eq + Debug;

    /// Explicit root binding per lane before the first directory listing.
    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError>;

    /// Pre-stat name admission using strictly borrowed `&Path` and `&OsStr` (zero allocations).
    fn names(
        &self,
        _ctx: &Self::Context,
        _parent_rel: &Path,
        _name: &OsStr,
        _presence: SidePresence,
        _source_early: Option<EarlyHints>,
        _target_early: Option<EarlyHints>,
    ) -> NameAdmission {
        NameAdmission::Observe
    }

    /// Post-kind assessment and demand selection before full metadata/comparison I/O.
    fn shape(&self, ctx: &Self::Context, input: ShapeInput<'_>) -> Result<ShapeDecision<Self::Context>, PolicyError>;
}

/// Default zero-boilerplate observation policy: observes everything using `StatKey`,
/// descending into any directory present on either side.
#[derive(Clone, Copy, Debug, Default)]
pub struct ObserveAll {
    pub descend_one_sided: bool,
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
        let src_present = matches!(input.source_kind, SourceObservation::Observed(Available::Present(_)));
        let tgt_present = matches!(input.target_kind, Available::Present(_));

        let demands = SideDemands {
            source: crate::cell::Demand {
                attributes: src_present,
                literal_link: false,
            },
            target: crate::cell::Demand {
                attributes: tgt_present,
                literal_link: false,
            },
            extents: false,
        };

        let mut decision = ShapeDecision::compare(ComparisonRecipe::StatKey, demands);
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

/// One entry in a declared/manifest input group (Fixture 4: Manifest / Declared Input Contract).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredEntry {
    pub name: OsString,
    /// When `false` (e.g., an owned-obsolete target leaf), the walker MUST NOT touch the donor
    /// filesystem at all, and exposes `SourceObservation::NotRequested`.
    pub source_requested: bool,
    pub target_requested: bool,
}

/// How a directory's child names are discovered: physical `readdir` or declared manifest.
#[derive(Clone, Debug, Default)]
pub enum DirectoryInput {
    #[default]
    Physical,
    /// Exact declared names per relative directory path (no `readdir` on unlisted names,
    /// and 0 donor lookups when `source_requested == false`).
    DeclaredExact(std::collections::BTreeMap<PathBuf, Vec<DeclaredEntry>>),
}
