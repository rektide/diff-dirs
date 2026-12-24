//! Immutable finite recipes. Selection and evaluation perform no observation.
use crate::{
    CheckError, Comparator, Comparison, ComparisonInput, Demand, Kind, SemanticId, Shape,
    SideDemands, StatChecks,
};
pub use diff_dirs_tree_observe::{
    file::{ObjectStamp, Observed},
    layout::{LayoutBinding, LayoutDomain},
};

/// Nonzero logical coverage, independent of the fixed read/page scratch sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SampleBytes(u64);
impl SampleBytes {
    pub const KIB16: Self = Self(16 * 1024);
    pub const KIB32: Self = Self(32 * 1024);
    pub const KIB64: Self = Self(64 * 1024);
    pub const MIB1: Self = Self(1024 * 1024);
    pub fn new(bytes: u64) -> Result<Self, &'static str> {
        if bytes == 0 {
            Err("sample coverage must be nonzero")
        } else {
            Ok(Self(bytes))
        }
    }
    pub fn get(self) -> u64 {
        self.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentCheck {
    SampledHash(SampleBytes),
    FullHash,
    ExactBytes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutCheck {
    SampledHash(SampleBytes),
    FullHash,
    Direct,
}
/// Selected conjunction; size -> mtime -> mode -> layout -> logical contents.
/// Hash equality is probabilistic/noncryptographic. Layout difference does not
/// imply byte difference. Links always compare literal targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComparisonRecipe {
    stat: Option<StatChecks>,
    layout: Option<LayoutCheck>,
    content: Option<ContentCheck>,
}
impl ComparisonRecipe {
    /// Default metadata comparison recipe (`StatChecks::SIZE | StatChecks::MTIME`,
    /// symlinks compared by literal target spelling).
    pub fn stat_key() -> Self {
        Self::stat(StatChecks::default())
    }
    pub fn stat(checks: StatChecks) -> Self {
        Self {
            stat: Some(checks),
            layout: None,
            content: None,
        }
    }
    pub fn content_hash() -> Self {
        Self {
            stat: None,
            layout: None,
            content: Some(ContentCheck::SampledHash(SampleBytes::KIB16)),
        }
    }
    pub fn layout_hash() -> Self {
        Self {
            stat: None,
            layout: Some(LayoutCheck::SampledHash(SampleBytes::KIB64)),
            content: None,
        }
    }
    pub fn exact_bytes() -> Self {
        Self::content_hash().with_content(ContentCheck::ExactBytes)
    }
    pub fn direct_layout() -> Self {
        Self::layout_hash().with_layout(LayoutCheck::Direct)
    }
    pub fn with_stat(mut self, checks: StatChecks) -> Self {
        self.stat = Some(checks);
        self
    }
    pub fn with_content(mut self, check: ContentCheck) -> Self {
        self.content = Some(check);
        self
    }
    pub fn with_layout(mut self, check: LayoutCheck) -> Self {
        self.layout = Some(check);
        self
    }
    pub fn stat_checks(self) -> Option<StatChecks> {
        self.stat
    }
    pub fn content(self) -> Option<ContentCheck> {
        self.content
    }
    pub fn layout(self) -> Option<LayoutCheck> {
        self.layout
    }
    /// Canonical semantic bytes: versioned fixed algorithms, linear-v1, SYNC,
    /// same unique live Btrfs mount; no native struct serialization.
    pub fn identity(self) -> SemanticId {
        let mut p = vec![self.stat.map_or(0, |s| s.bits())];
        for (tag, sample) in [
            match self.layout {
                None => (0, 0),
                Some(LayoutCheck::SampledHash(n)) => (1, n.get()),
                Some(LayoutCheck::FullHash) => (2, 0),
                Some(LayoutCheck::Direct) => (3, 0),
            },
            match self.content {
                None => (0, 0),
                Some(ContentCheck::SampledHash(n)) => (1, n.get()),
                Some(ContentCheck::FullHash) => (2, 0),
                Some(ContentCheck::ExactBytes) => (3, 0),
            },
        ] {
            p.push(tag);
            p.extend_from_slice(&sample.to_le_bytes());
        }
        SemanticId::new(
            "diff-dirs.recipe.xxh64-0-xxh3-128-0.linear-v1.sync.unique-btrfs-mount",
            1,
            p,
        )
    }
    /// Strict transport decoding; rejects unknown versions/tags, empty recipes,
    /// noncanonical sample fields and zero sample coverage.
    pub fn from_identity(id: &SemanticId) -> Result<Self, &'static str> {
        if id.family != Self::content_hash().identity().family
            || id.version != 1
            || id.parameters.len() != 19
        {
            return Err("unsupported recipe identity");
        }
        let p = &id.parameters;
        let stat = StatChecks::from_bits(p[0])?;
        let value =
            |i: usize| u64::from_le_bytes(p[i + 1..i + 9].try_into().expect("fixed recipe length"));
        let layout = match (p[1], value(1)) {
            (0, 0) => None,
            (1, n) => Some(LayoutCheck::SampledHash(SampleBytes::new(n)?)),
            (2, 0) => Some(LayoutCheck::FullHash),
            (3, 0) => Some(LayoutCheck::Direct),
            _ => return Err("invalid layout recipe"),
        };
        let content = match (p[10], value(10)) {
            (0, 0) => None,
            (1, n) => Some(ContentCheck::SampledHash(SampleBytes::new(n)?)),
            (2, 0) => Some(ContentCheck::FullHash),
            (3, 0) => Some(ContentCheck::ExactBytes),
            _ => return Err("invalid content recipe"),
        };
        if stat.is_none() && layout.is_none() && content.is_none() {
            return Err("empty recipe");
        }
        Ok(Self {
            stat,
            layout,
            content,
        })
    }
    pub(crate) fn demand(self, shape: Shape) -> SideDemands {
        let d = if shape.source_kind() == Some(Kind::Symlink) {
            Demand {
                attributes: false,
                literal_link: true,
                xattrs: None,
            }
        } else {
            Demand {
                attributes: true,
                literal_link: false,
                xattrs: None,
            }
        };
        SideDemands {
            source: d,
            target: d,
        }
    }
    pub(crate) fn cheap(self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        crate::comparison::compare_leaves(input, self.cheap_checks())
    }
    fn cheap_checks(self) -> StatChecks {
        let bits = self.stat.map_or(0, StatChecks::bits)
            | if self.layout.is_some() || self.content.is_some() {
                StatChecks::SIZE.bits()
            } else {
                0
            };
        StatChecks::from_bits(bits)
            .expect("finite stat mask")
            .expect("nonempty recipe")
    }
    #[cfg(feature = "phase-diagnostics")]
    pub(crate) fn cheap_with_phases(
        self,
        input: ComparisonInput<'_>,
        phases: &diff_dirs_measure_phases::PhaseContext,
    ) -> Result<Comparison, CheckError> {
        crate::comparison::compare_leaves_phased(input, self.cheap_checks(), phases)
    }
    pub(crate) fn evaluate(self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        let cheap = self.cheap(input)?;
        if let Some(terminal) = input.facts.terminal_comparison.present() {
            if terminal.recipe() != self
                || cheap != Comparison::Equal
                || input.shape.source_kind() != Some(Kind::File)
                || input.shape.target != Some(Kind::File)
                || (self.layout.is_none() && self.content.is_none())
            {
                return Err("terminal observation does not match the reached recipe".into());
            }
            return Ok(terminal.comparison());
        }
        if cheap != Comparison::Equal || input.shape.source_kind() == Some(Kind::Symlink) {
            return Ok(cheap);
        }
        let s = input
            .facts
            .source
            .ok_or("source missing")?
            .comparison
            .present();
        let t = input
            .facts
            .target
            .ok_or("target missing")?
            .comparison
            .present();
        let pair = input.facts.paired_comparison.present();
        if let Some(check) = self.layout {
            let c = match check {
                LayoutCheck::Direct => observed_pair(pair.and_then(|p| p.layout_direct.as_ref()))?,
                _ => {
                    let (s, t) = (
                        s.ok_or("source layout not requested")?,
                        t.ok_or("target layout not requested")?,
                    );
                    let (sd, td) = (
                        s.layout_domain.ok_or("source layout domain not observed")?,
                        t.layout_domain.ok_or("target layout domain not observed")?,
                    );
                    if sd != td {
                        return Ok(Comparison::Unsupported {
                            code: diff_dirs_tree_observe::file::ADDRESS_DOMAIN,
                        });
                    }
                    if matches!(check, LayoutCheck::SampledHash(_)) {
                        let c =
                            compare_observed(s.layout_sample.as_ref(), t.layout_sample.as_ref())?;
                        if c != Comparison::Equal {
                            return Ok(c);
                        }
                    }
                    compare_observed(s.layout_full.as_ref(), t.layout_full.as_ref())?
                }
            };
            if c != Comparison::Equal {
                return Ok(c);
            }
        }
        if let Some(check) = self.content {
            let c = match check {
                ContentCheck::ExactBytes => {
                    observed_pair(pair.and_then(|p| p.content_exact.as_ref()))?
                }
                _ => {
                    let (s, t) = (
                        s.ok_or("source content not requested")?,
                        t.ok_or("target content not requested")?,
                    );
                    if matches!(check, ContentCheck::SampledHash(_)) {
                        let c =
                            compare_observed(s.content_sample.as_ref(), t.content_sample.as_ref())?;
                        if c != Comparison::Equal {
                            return Ok(c);
                        }
                    }
                    compare_observed(s.content_full.as_ref(), t.content_full.as_ref())?
                }
            };
            if c != Comparison::Equal {
                return Ok(c);
            }
        }
        Ok(Comparison::Equal)
    }
}
pub(crate) fn compare_observed<T: PartialEq>(
    s: Option<&Observed<T>>,
    t: Option<&Observed<T>>,
) -> Result<Comparison, CheckError> {
    let s = s.ok_or("source comparison observation not requested")?;
    match s {
        Observed::Unsupported(code) => return Ok(Comparison::Unsupported { code: *code }),
        Observed::Unresolved(code) => return Ok(Comparison::Unresolved { code: *code }),
        Observed::Ready(_) => (),
    }
    let t = t.ok_or("target comparison observation not requested")?;
    Ok(match (s, t) {
        (Observed::Unsupported(code), _) | (_, Observed::Unsupported(code)) => {
            Comparison::Unsupported { code: *code }
        }
        (Observed::Unresolved(code), _) | (_, Observed::Unresolved(code)) => {
            Comparison::Unresolved { code: *code }
        }
        (Observed::Ready(s), Observed::Ready(t)) => {
            if s == t {
                Comparison::Equal
            } else {
                Comparison::Different
            }
        }
    })
}
fn observed_pair(v: Option<&Observed<bool>>) -> Result<Comparison, CheckError> {
    Ok(match v.ok_or("paired observation not requested")? {
        Observed::Ready(true) => Comparison::Equal,
        Observed::Ready(false) => Comparison::Different,
        Observed::Unsupported(code) => Comparison::Unsupported { code: *code },
        Observed::Unresolved(code) => Comparison::Unresolved { code: *code },
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleDigest {
    pub covered: u64,
    pub xxh64: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullDigest {
    pub covered: u64,
    pub xxh3_128: u128,
}
#[derive(Clone, Debug)]
pub struct FileComparisonFacts {
    pub layout_binding: Option<LayoutBinding>,
    pub binding: ObjectStamp,
    pub layout_domain: Option<LayoutDomain>,
    pub content_sample: Option<Observed<SampleDigest>>,
    pub content_full: Option<Observed<FullDigest>>,
    pub layout_sample: Option<Observed<SampleDigest>>,
    pub layout_full: Option<Observed<FullDigest>>,
}
impl FileComparisonFacts {
    #[cfg(feature = "file-comparison")]
    pub(crate) fn new(binding: ObjectStamp) -> Self {
        Self {
            layout_binding: None,
            binding,
            layout_domain: None,
            content_sample: None,
            content_full: None,
            layout_sample: None,
            layout_full: None,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct PairComparisonFacts {
    pub layout_direct: Option<Observed<bool>>,
    pub content_exact: Option<Observed<bool>>,
}
/// Lane-local terminal observation from a reached recipe. This records only
/// unsupported/unresolved outcomes, never invented object or digest witnesses.
/// Construction belongs to inspection; replay is bound to the selected recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeTerminal {
    recipe: ComparisonRecipe,
    reason: TerminalReason,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum TerminalReason {
    Unsupported(u32),
    Unresolved(u32),
}
impl RecipeTerminal {
    pub fn recipe(&self) -> ComparisonRecipe {
        self.recipe
    }
    pub fn comparison(&self) -> Comparison {
        match self.reason {
            TerminalReason::Unsupported(code) => Comparison::Unsupported { code },
            TerminalReason::Unresolved(code) => Comparison::Unresolved { code },
        }
    }
    pub(crate) fn new(recipe: ComparisonRecipe, comparison: Comparison) -> Option<Self> {
        let reason = match comparison {
            Comparison::Unsupported { code } => TerminalReason::Unsupported(code),
            Comparison::Unresolved { code } => TerminalReason::Unresolved(code),
            _ => return None,
        };
        Some(Self { recipe, reason })
    }
}
#[derive(Clone, Debug)]
pub struct RecipeComparator {
    recipe: ComparisonRecipe,
    identity: SemanticId,
}
impl RecipeComparator {
    pub fn new(recipe: ComparisonRecipe) -> Self {
        Self {
            recipe,
            identity: recipe.identity(),
        }
    }
}
impl Comparator for RecipeComparator {
    fn identity(&self) -> &SemanticId {
        &self.identity
    }
    fn recipe(&self, _: Shape) -> Option<ComparisonRecipe> {
        Some(self.recipe)
    }
    fn demand(&self, shape: Shape) -> SideDemands {
        self.recipe.demand(shape)
    }
    fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
        self.recipe.evaluate(input)
    }
}
