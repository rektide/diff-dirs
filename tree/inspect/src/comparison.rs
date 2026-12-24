//! Explicit comparison meaning and finite physical fact demand.

use std::path::Path;
use std::sync::LazyLock;

use crate::{Available, CheckError, Demand, EntryFacts, Kind, Shape, SideDemands};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticId {
    pub family: String,
    pub version: u32,
    pub parameters: Vec<u8>,
}
impl SemanticId {
    pub fn valid(&self) -> bool {
        !self.family.is_empty() && self.version != 0
    }
    pub fn new(family: impl Into<String>, version: u32, parameters: Vec<u8>) -> Self {
        Self {
            family: family.into(),
            version,
            parameters,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    NotAssessed,
    Equal,
    Different,
    Unsupported { code: u32 },
    Unresolved { code: u32 },
}
impl Comparison {
    /// The old full-visitor projection is defined only for assessed equality/difference.
    pub fn legacy(self) -> Option<bool> {
        match self {
            Self::Equal => Some(false),
            Self::Different => Some(true),
            _ => None,
        }
    }
}
pub const UNSUPPORTED_PHYSICAL_KIND: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct ComparisonInput<'a> {
    pub shape: Shape,
    pub facts: EntryFacts<'a>,
    pub source_path: &'a Path,
    pub target_path: &'a Path,
}
/// Only compatible leaves reach `compare`; structural conclusions belong to inspection.
pub trait Comparator: Sync {
    /// Delegate complete compatible-leaf meaning to a finite built-in recipe.
    /// None retains the custom demand/compare protocol. This method is pure.
    fn recipe(&self, _: Shape) -> Option<crate::ComparisonRecipe> {
        None
    }
    fn identity(&self) -> &SemanticId;
    fn demand(&self, shape: Shape) -> SideDemands;
    fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError>;
    /// Additive diagnostic seam: the default records one `compare.custom`
    /// span around the existing [`Comparator::compare`] and preserves the
    /// result exactly. Built-ins override it to time each reached expression
    /// of the same `compare_leaves` evaluation. It changes neither
    /// [`ComparisonInput`] nor the comparator's semantic identity, and the
    /// ordinary method keeps working without any recorder attached.
    #[cfg(feature = "phase-diagnostics")]
    fn compare_with_phases(
        &self,
        input: ComparisonInput<'_>,
        phases: &diff_dirs_measure_phases::PhaseContext,
    ) -> Result<Comparison, CheckError> {
        use diff_dirs_measure_phases::Outcome;
        phases.comparison(
            diff_dirs_measure_phases::Class::COMPARE_CUSTOM,
            || self.compare(input),
            |compared| match compared {
                Comparison::Equal => Outcome::Equal,
                Comparison::Different => Outcome::Different,
                Comparison::Unsupported { .. } => Outcome::Unsupported,
                Comparison::Unresolved { .. } => Outcome::Unresolved,
                Comparison::NotAssessed => Outcome::NotAssessed,
            },
        )
    }
}

impl<M: Comparator + ?Sized> Comparator for &M {
    fn recipe(&self, shape: Shape) -> Option<crate::ComparisonRecipe> {
        (**self).recipe(shape)
    }
    fn identity(&self) -> &SemanticId {
        (**self).identity()
    }
    fn demand(&self, shape: Shape) -> SideDemands {
        (**self).demand(shape)
    }
    fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        (**self).compare(input)
    }
    // Borrowed comparators must keep their detailed events; forwarding only
    // `compare` would collapse every borrowed dispatch into `compare.custom`.
    #[cfg(feature = "phase-diagnostics")]
    fn compare_with_phases(
        &self,
        input: ComparisonInput<'_>,
        phases: &diff_dirs_measure_phases::PhaseContext,
    ) -> Result<Comparison, CheckError> {
        (**self).compare_with_phases(input, phases)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct StatKey;
#[derive(Clone, Copy, Debug, Default)]
pub struct SizeAndLink;
/// Selected regular-file metadata checks. Links always use literal targets.
/// Parsing rejects empty, duplicate and unknown names; display is canonical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatChecks(u8);
impl StatChecks {
    pub(crate) fn bits(self) -> u8 {
        self.0
    }
    pub(crate) fn from_bits(bits: u8) -> Result<Option<Self>, &'static str> {
        if bits & !7 != 0 {
            Err("invalid stat checks")
        } else {
            Ok((bits != 0).then_some(Self(bits)))
        }
    }
    pub const MTIME: Self = Self(1);
    pub const SIZE: Self = Self(2);
    pub const MODE: Self = Self(4);
    pub fn contains(self, check: Self) -> bool {
        self.0 & check.0 == check.0
    }
}
impl Default for StatChecks {
    fn default() -> Self {
        Self(3)
    }
}
impl std::str::FromStr for StatChecks {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut bits = 0;
        for name in value.split(',') {
            let bit = match name {
                "mtime" => 1,
                "size" => 2,
                "mode" => 4,
                _ => {
                    return Err(
                        "checks must be a nonempty comma-separated selection of mtime,size,mode",
                    );
                }
            };
            if bits & bit != 0 {
                return Err("duplicate stat check");
            }
            bits |= bit;
        }
        Ok(Self(bits))
    }
}
impl std::fmt::Display for StatChecks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut separator = "";
        for (check, name) in [
            (Self::MTIME, "mtime"),
            (Self::SIZE, "size"),
            (Self::MODE, "mode"),
        ] {
            if self.contains(check) {
                write!(f, "{separator}{name}")?;
                separator = ",";
            }
        }
        Ok(())
    }
}
/// Metadata heuristic, not a content or storage-sharing proof. Unix mode checks
/// compare permission and special bits (0o7777); other platforms use readonly.
#[derive(Clone, Debug)]
pub struct StatComparator {
    checks: StatChecks,
    identity: SemanticId,
}
impl StatComparator {
    pub fn new(checks: StatChecks) -> Self {
        Self {
            checks,
            identity: SemanticId::new("diff-dirs.stat-checks", 1, vec![checks.0]),
        }
    }
    pub fn checks(&self) -> StatChecks {
        self.checks
    }
}
impl Default for StatComparator {
    fn default() -> Self {
        Self::new(StatChecks::default())
    }
}
static STAT_ID: LazyLock<SemanticId> =
    LazyLock::new(|| SemanticId::new("diff-dirs.stat-key", 1, Vec::new()));
static SIZE_ID: LazyLock<SemanticId> =
    LazyLock::new(|| SemanticId::new("diff-dirs.size-and-link", 1, Vec::new()));
fn leaf_demand(shape: Shape) -> SideDemands {
    let demand = match (shape.source_kind(), shape.target) {
        (Some(Kind::File), Some(Kind::File)) => Demand {
            attributes: true,
            literal_link: false,
            xattrs: None,
        },
        (Some(Kind::Symlink), Some(Kind::Symlink)) => Demand {
            attributes: false,
            literal_link: true,
            xattrs: None,
        },
        _ => Demand::NONE,
    };
    SideDemands {
        source: demand,
        target: demand,
    }
}
impl Comparator for StatKey {
    fn identity(&self) -> &SemanticId {
        &STAT_ID
    }
    fn demand(&self, shape: Shape) -> SideDemands {
        leaf_demand(shape)
    }
    fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        compare_leaves(input, StatChecks::default())
    }
    #[cfg(feature = "phase-diagnostics")]
    fn compare_with_phases(
        &self,
        input: ComparisonInput<'_>,
        phases: &diff_dirs_measure_phases::PhaseContext,
    ) -> Result<Comparison, CheckError> {
        compare_leaves_phased(input, StatChecks::default(), phases)
    }
}
impl Comparator for SizeAndLink {
    fn identity(&self) -> &SemanticId {
        &SIZE_ID
    }
    fn demand(&self, shape: Shape) -> SideDemands {
        leaf_demand(shape)
    }
    fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        compare_leaves(input, StatChecks::SIZE)
    }
    #[cfg(feature = "phase-diagnostics")]
    fn compare_with_phases(
        &self,
        input: ComparisonInput<'_>,
        phases: &diff_dirs_measure_phases::PhaseContext,
    ) -> Result<Comparison, CheckError> {
        compare_leaves_phased(input, StatChecks::SIZE, phases)
    }
}
impl Comparator for StatComparator {
    fn identity(&self) -> &SemanticId {
        &self.identity
    }
    fn demand(&self, shape: Shape) -> SideDemands {
        leaf_demand(shape)
    }
    fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        compare_leaves(input, self.checks)
    }
    #[cfg(feature = "phase-diagnostics")]
    fn compare_with_phases(
        &self,
        input: ComparisonInput<'_>,
        phases: &diff_dirs_measure_phases::PhaseContext,
    ) -> Result<Comparison, CheckError> {
        compare_leaves_phased(input, self.checks, phases)
    }
}
pub(crate) fn compare_leaves(
    input: ComparisonInput<'_>,
    checks: StatChecks,
) -> Result<Comparison, CheckError> {
    let source = input
        .facts
        .source
        .ok_or("missing compatible source facts")?;
    let target = input
        .facts
        .target
        .ok_or("missing compatible target facts")?;
    let equal = if source.kind == Kind::File {
        let s = source
            .attributes
            .present()
            .ok_or("source attributes were not requested")?;
        let t = target
            .attributes
            .present()
            .ok_or("target attributes were not requested")?;
        // Preserve the legacy short circuit: timestamp extraction is not requested
        // by the stat-key predicate when size already establishes a difference.
        (!checks.contains(StatChecks::SIZE) || s.len() == t.len())
            && (!checks.contains(StatChecks::MTIME)
                || s.modified().map_err(|e| {
                    crate::Error::io(input.source_path.to_owned(), "read modification time", e)
                })? == t.modified().map_err(|e| {
                    crate::Error::io(input.target_path.to_owned(), "read modification time", e)
                })?)
            && (!checks.contains(StatChecks::MODE) || same_mode(s, t))
    } else {
        let (Available::Present(s), Available::Present(t)) =
            (source.literal_link, target.literal_link)
        else {
            return Err("literal link was not requested".into());
        };
        s.as_os_str() == t.as_os_str()
    };
    Ok(if equal {
        Comparison::Equal
    } else {
        Comparison::Different
    })
}

/// The same evaluation with each *reached* expression timed separately. The
/// boolean structure is identical to [`compare_leaves`]: a false size outcome
/// still prevents both `modified()` extractions, mtime source extraction
/// still precedes target extraction, and a source timestamp error still
/// skips the target read and the mode check.
#[cfg(feature = "phase-diagnostics")]
pub(crate) fn compare_leaves_phased(
    input: ComparisonInput<'_>,
    checks: StatChecks,
    phases: &diff_dirs_measure_phases::PhaseContext,
) -> Result<Comparison, CheckError> {
    use diff_dirs_measure_phases::Class;
    let source = input
        .facts
        .source
        .ok_or("missing compatible source facts")?;
    let target = input
        .facts
        .target
        .ok_or("missing compatible target facts")?;
    let equal = if source.kind == Kind::File {
        let s = source
            .attributes
            .present()
            .ok_or("source attributes were not requested")?;
        let t = target
            .attributes
            .present()
            .ok_or("target attributes were not requested")?;
        (!checks.contains(StatChecks::SIZE)
            || phases.predicate(Class::COMPARE_SIZE, || {
                Ok::<_, crate::CheckError>(s.len() == t.len())
            })?)
            && (!checks.contains(StatChecks::MTIME)
                || phases.predicate(Class::COMPARE_MTIME, || {
                    Ok::<_, crate::CheckError>(
                        s.modified().map_err(|e| {
                            crate::Error::io(
                                input.source_path.to_owned(),
                                "read modification time",
                                e,
                            )
                        })? == t.modified().map_err(|e| {
                            crate::Error::io(
                                input.target_path.to_owned(),
                                "read modification time",
                                e,
                            )
                        })?,
                    )
                })?)
            && (!checks.contains(StatChecks::MODE)
                || phases.predicate(Class::COMPARE_MODE, || {
                    Ok::<_, crate::CheckError>(same_mode(s, t))
                })?)
    } else {
        let (Available::Present(s), Available::Present(t)) =
            (source.literal_link, target.literal_link)
        else {
            return Err("literal link was not requested".into());
        };
        phases.predicate(Class::COMPARE_LITERAL_LINK, || {
            Ok::<_, crate::CheckError>(s.as_os_str() == t.as_os_str())
        })?
    };
    Ok(if equal {
        Comparison::Equal
    } else {
        Comparison::Different
    })
}

fn same_mode(s: &std::fs::Metadata, t: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        s.permissions().mode() & 0o7777 == t.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        s.permissions().readonly() == t.permissions().readonly()
    }
}

#[allow(dead_code)]
pub(crate) fn structural(shape: Shape) -> Option<Comparison> {
    if !shape.supported() {
        return Some(Comparison::Unsupported {
            code: UNSUPPORTED_PHYSICAL_KIND,
        });
    }
    match (shape.source_kind(), shape.target) {
        (Some(Kind::Directory), Some(Kind::Directory)) => Some(Comparison::Equal),
        (Some(s), Some(t)) if s == t => None,
        _ => Some(Comparison::Different),
    }
}
