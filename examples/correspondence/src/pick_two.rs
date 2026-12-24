//! Program 1 — *Pick Two* field-drive selection and post-unplug supplement construction
//! built on `diff-dirs` `0.13.0` RFC2 seams (`GroupVisit::correspondences_with` with a
//! reused `CorrespondenceScratch`, `DeclaredDirectory::Focused` Round 2 queries, and
//! `seed_leaves`, while keeping the 22-line `CoordFoldFrame` DFS stack in example code).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Component, Path, PathBuf};

use diff_dirs_tree_api::{
    Assessment, Available, ChildChoice, CommitPlan, Comparison, ComparisonRecipe,
    CorrespondenceScratch, DeclaredRole, Demand, DirectoryInput, EarlyHints, Execution, Kind,
    LaneCommit, LaneOutcome, LaneSpec, NameAdmission, ObservationPolicy, PolicyError,
    RootAdmission, RootBinding, ShapeDecision, ShapeInput, SideDemands, SidePresence, Sides,
    SourceObservation, Step, Walker, WalkerConfig, WalkerError,
};

use crate::{build_focused_manifest, decode_os_hex, encode_os_hex, exact_comparison_bytes};

/// Maximum number of candidate drives supported by the dense `2^N` mask histogram.
pub const MAX_HISTOGRAM_DRIVES: usize = 8;

/// Named candidate drive participating in a survey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveSpec {
    pub id: String,
    pub root: PathBuf,
}

impl DriveSpec {
    pub fn new(id: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        Self {
            id: id.into(),
            root: root.into(),
        }
    }
}

/// How the field reader may combine base drives with the supplement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PricingRule {
    /// Any chosen base drive may supply any file independently.
    FreeMixing,
    /// Each top-level project directory mounts a single base drive plus the supplement.
    OneBasePerProject,
}

/// Deterministic tie-breaking rule when two `k`-drive subsets have equal `(bytes, files)` cost.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TieBreak {
    /// Lexicographically smallest sorted drive-ID list wins (e.g., `["A", "B"] < ["A", "C"]`).
    #[default]
    Lexicographic,
    /// Subsets containing the preferred drive ID beat subsets lacking it on equal `(bytes, files)`,
    /// falling back to lexicographic drive-ID order.
    PreferDrive(String),
}

/// Checked byte and file-count cost of a supplement (tracking files ensures missing
/// zero-byte files are never silently dropped).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cost {
    pub bytes: u64,
    pub files: u64,
}

impl Cost {
    pub const ZERO: Self = Self { bytes: 0, files: 0 };

    pub fn checked_add(self, rhs: Self) -> Result<Self, PickTwoError> {
        Ok(Self {
            bytes: self
                .bytes
                .checked_add(rhs.bytes)
                .ok_or(PickTwoError::ArithmeticOverflow)?,
            files: self
                .files
                .checked_add(rhs.files)
                .ok_or(PickTwoError::ArithmeticOverflow)?,
        })
    }

    pub fn checked_sub(self, rhs: Self) -> Result<Self, PickTwoError> {
        Ok(Self {
            bytes: self
                .bytes
                .checked_sub(rhs.bytes)
                .ok_or(PickTwoError::ArithmeticOverflow)?,
            files: self
                .files
                .checked_sub(rhs.files)
                .ok_or(PickTwoError::ArithmeticOverflow)?,
        })
    }
}

/// Honest lower (optimistic / `possible_mask`) and upper (definite / `definite_mask`) cost bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostBounds {
    pub lower: Cost,
    pub upper: Cost,
}

impl CostBounds {
    pub fn exact(cost: Cost) -> Self {
        Self {
            lower: cost,
            upper: cost,
        }
    }

    pub fn is_exact(self) -> bool {
        self.lower == self.upper
    }
}

/// Whether the survey retains only small aggregates or streams per-file witnesses to an
/// application-owned spool file for post-unplug supplement construction.
#[derive(Clone, Copy, Debug)]
pub enum Save<'a> {
    QuoteOnly,
    Witnesses(&'a Path),
}

/// Errors returned by *Pick Two* survey, decision, Round 2 resolution, or supplement extraction.
#[derive(Debug)]
pub enum PickTwoError {
    InvalidInput(String),
    Walker(WalkerError),
    LaneFailed {
        lane: usize,
        drive_id: String,
        detail: String,
    },
    IndeterminateComparison {
        drive_id: String,
        rel: PathBuf,
        comparison: Comparison,
    },
    UnsupportedMasterKind {
        rel: PathBuf,
        kind: Kind,
    },
    MissingMasterMetadata {
        rel: PathBuf,
    },
    ArithmeticOverflow,
    UndecidedQuote {
        subset: Vec<String>,
        bounds: CostBounds,
    },
    UnsettledTrip,
    Io {
        operation: &'static str,
        path: PathBuf,
        source: std::io::Error,
    },
    CorruptSpool(String),
}

impl fmt::Display for PickTwoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::Walker(err) => write!(f, "walker error: {err}"),
            Self::LaneFailed {
                lane,
                drive_id,
                detail,
            } => write!(f, "lane {lane} ({drive_id}) failed: {detail}"),
            Self::IndeterminateComparison {
                drive_id,
                rel,
                comparison,
            } => {
                write!(
                    f,
                    "indeterminate comparison for drive {drive_id} at {}: {comparison:?}",
                    rel.display()
                )
            }
            Self::UnsupportedMasterKind { rel, kind } => write!(
                f,
                "unsupported master entry kind {kind:?} at {}",
                rel.display()
            ),
            Self::MissingMasterMetadata { rel } => {
                write!(f, "missing master metadata at {}", rel.display())
            }
            Self::ArithmeticOverflow => write!(f, "checked cost arithmetic overflow"),
            Self::UndecidedQuote { subset, bounds } => {
                write!(f, "quote for {subset:?} is still undecided: {bounds:?}")
            }
            Self::UnsettledTrip => write!(
                f,
                "trip is unsettled or still has undecided supplement cells"
            ),
            Self::Io {
                operation,
                path,
                source,
            } => write!(f, "{operation} {}: {source}", path.display()),
            Self::CorruptSpool(msg) => write!(f, "corrupt witness spool: {msg}"),
        }
    }
}

impl std::error::Error for PickTwoError {}

impl From<WalkerError> for PickTwoError {
    fn from(value: WalkerError) -> Self {
        Self::Walker(value)
    }
}

/// Physical observation and retention telemetry recorded for a survey pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SurveyMetrics {
    pub donor_listings: u64,
    pub donor_paired_listings: u64,
    pub donor_opaque_listings: u64,
    pub target_listings: u64,
    pub target_listings_by_drive: BTreeMap<String, u64>,
    pub donor_metadata_acquisitions: u64,
    pub target_metadata_acquisitions: u64,
    pub comparisons_evaluated: u64,
    pub comparison_bytes: u64,
    pub admitted_lane_entries: usize,
    pub groups_presented: usize,
    pub retained_names: usize,
    pub spooled_witness_rows: usize,
}

/// Per-project missing-file vectors folded at each top-level project directory return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTotals {
    pub project: OsString,
    /// Indexed by canonical sorted drive order (`Survey::drive_ids()`).
    pub definite_missing: Vec<Cost>,
    /// Optimistic lower bound on missing cost if all withheld comparisons turn out equal.
    pub possible_missing: Vec<Cost>,
}

/// One withheld equal-size regular pair whose exact-byte verdict is still unknown.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UndecidedCell {
    pub drive_id: String,
    pub project: OsString,
    pub rel: PathBuf,
    pub bytes: u64,
}

/// Internal tracking for a file that has at least one withheld drive comparison.
/// Never allocated for fully resolved files (`definite_mask == possible_mask`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct FileUnknownRecord {
    project: Option<OsString>,
    rel: PathBuf,
    bytes: u64,
    definite_mask: u32,
    possible_mask: u32,
}

/// Result of `Survey::choose` / `Survey::choose_with_tie_break`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TripDecision {
    pub rule: PricingRule,
    pub k: usize,
    pub settled: bool,
    pub chosen_drives: Vec<String>,
    pub cost_bounds: CostBounds,
    /// For `OneBasePerProject`, the chosen (or currently best upper-bound) base drive ID per project.
    pub project_bases: BTreeMap<OsString, String>,
    /// All `k`-drive subsets whose optimistic lower bound still rivals the best upper bound.
    pub contending_subsets: Vec<Vec<String>>,
    /// Unknown cells that can still change which `k`-drive subset wins.
    pub decisive_for_winner: Vec<UndecidedCell>,
    /// Unknown cells that can still change the settled winner's supplement or optimal base selection.
    pub decisive_for_construction: Vec<UndecidedCell>,
    /// Deduplicated union of `decisive_for_winner` and `decisive_for_construction`.
    pub decisive_unknowns: Vec<UndecidedCell>,
}

/// Telemetry returned by Round 2 decisive-unknown resolution.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Round2Report {
    pub requested_cells: usize,
    pub resolved_cells: usize,
    pub donor_listings: u64,
    pub target_listings: u64,
    pub comparisons_evaluated: u64,
    pub comparison_bytes: u64,
    pub drives_contacted: Vec<String>,
}

/// Complete or bounded survey result. All drive indices are canonicalized by sorted stable
/// drive ID so outputs are invariant under input drive permutations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survey {
    drive_ids: Vec<String>,
    input_order: Vec<String>,
    definite_histogram: Vec<Cost>,
    possible_histogram: Vec<Cost>,
    projects: Vec<ProjectTotals>,
    root_files_definite_missing: Vec<Cost>,
    root_files_possible_missing: Vec<Cost>,
    unknown_files: BTreeMap<PathBuf, FileUnknownRecord>,
    metrics: SurveyMetrics,
}

impl Survey {
    /// Canonical sorted stable drive IDs.
    pub fn drive_ids(&self) -> &[String] {
        &self.drive_ids
    }

    /// Original caller-supplied drive order (for provenance/debugging only).
    pub fn input_order(&self) -> &[String] {
        &self.input_order
    }

    /// Observation and retention telemetry for the survey.
    pub fn metrics(&self) -> &SurveyMetrics {
        &self.metrics
    }

    /// Per-project folded missing-cost vectors (sorted by project native name).
    pub fn projects(&self) -> &[ProjectTotals] {
        &self.projects
    }

    /// Exact mask histogram over `definite_mask` (length `1 << drive_ids.len()`).
    pub fn definite_histogram(&self) -> &[Cost] {
        &self.definite_histogram
    }

    /// Optimistic mask histogram over `possible_mask` (length `1 << drive_ids.len()`).
    pub fn possible_histogram(&self) -> &[Cost] {
        &self.possible_histogram
    }

    /// All currently unresolved `(drive_id, rel)` cells.
    pub fn undecided_cells(&self) -> Vec<UndecidedCell> {
        let mut out = Vec::new();
        for rec in self.unknown_files.values() {
            let diff = rec.possible_mask & !rec.definite_mask;
            for (canon_idx, drive_id) in self.drive_ids.iter().enumerate() {
                if (diff & (1u32 << canon_idx)) != 0 {
                    out.push(UndecidedCell {
                        drive_id: drive_id.clone(),
                        project: rec.project.clone().unwrap_or_default(),
                        rel: rec.rel.clone(),
                        bytes: rec.bytes,
                    });
                }
            }
        }
        out.sort();
        out
    }

    /// Price any non-empty drive subset (specified by stable drive IDs) under `rule`.
    pub fn quote_bounds(
        &self,
        selected_ids: &[&str],
        rule: PricingRule,
    ) -> Result<CostBounds, PickTwoError> {
        let mask = self.subset_mask(selected_ids)?;
        self.quote_bounds_mask(mask, rule)
    }

    /// Exact quote for a non-empty drive subset; errors if any relevant cell is still undecided.
    pub fn quote(&self, selected_ids: &[&str], rule: PricingRule) -> Result<Cost, PickTwoError> {
        let bounds = self.quote_bounds(selected_ids, rule)?;
        if bounds.is_exact() {
            Ok(bounds.upper)
        } else {
            let mut subset: Vec<String> = selected_ids.iter().map(|s| (*s).to_owned()).collect();
            subset.sort();
            Err(PickTwoError::UndecidedQuote { subset, bounds })
        }
    }

    /// Price all `2^N - 1` non-empty subsets of candidate drives under `rule`.
    pub fn all_nonempty_quotes(
        &self,
        rule: PricingRule,
    ) -> Result<BTreeMap<Vec<String>, CostBounds>, PickTwoError> {
        let n = self.drive_ids.len();
        let mut out = BTreeMap::new();
        for mask in 1u32..(1u32 << n) {
            let ids = self.mask_to_ids(mask);
            let bounds = self.quote_bounds_mask(mask, rule)?;
            out.insert(ids, bounds);
        }
        Ok(out)
    }

    /// Choose the optimal `k`-drive subset under `rule` with default lexicographic drive-ID tie-break.
    pub fn choose(&self, k: usize, rule: PricingRule) -> Result<TripDecision, PickTwoError> {
        self.choose_with_tie_break(k, rule, &TieBreak::Lexicographic)
    }

    /// Choose the optimal `k`-drive subset under `rule` and an explicit `tie_break`, reporting
    /// whether the choice is settled and exactly which unknown cells (if any) remain decisive.
    pub fn choose_with_tie_break(
        &self,
        k: usize,
        rule: PricingRule,
        tie_break: &TieBreak,
    ) -> Result<TripDecision, PickTwoError> {
        let n = self.drive_ids.len();
        if k == 0 || k > n {
            return Err(PickTwoError::InvalidInput(format!(
                "k={k} must be in 1..={n}"
            )));
        }

        let mut candidates: Vec<(u32, Vec<String>, CostBounds)> = Vec::new();
        for mask in 1u32..(1u32 << n) {
            if mask.count_ones() as usize == k {
                let ids = self.mask_to_ids(mask);
                let bounds = self.quote_bounds_mask(mask, rule)?;
                candidates.push((mask, ids, bounds));
            }
        }

        // Find the best upper-bound subset (optimizing (upper, tie_break_key)).
        let best_upper_idx = candidates
            .iter()
            .enumerate()
            .min_by(|(_, (_, a_ids, a_b)), (_, (_, b_ids, b_b))| {
                cmp_subset_cost(a_b.upper, a_ids, b_b.upper, b_ids, tie_break)
            })
            .map(|(idx, _)| idx)
            .expect("at least one k-subset");

        let (best_mask, best_ids, best_bounds) = candidates[best_upper_idx].clone();

        // A subset S is a contender iff its optimistic lower bound beats or ties best_upper.
        let mut contending: Vec<(u32, Vec<String>, CostBounds)> = candidates
            .into_iter()
            .filter(|(_, ids, bounds)| {
                cmp_subset_cost(bounds.lower, ids, best_bounds.upper, &best_ids, tie_break)
                    != std::cmp::Ordering::Greater
            })
            .collect();
        contending.sort_by(|(_, a_ids, a_b), (_, b_ids, b_b)| {
            cmp_subset_cost(a_b.lower, a_ids, b_b.lower, b_ids, tie_break)
        });

        let settled = contending.len() == 1;
        let contending_subsets: Vec<Vec<String>> =
            contending.iter().map(|(_, ids, _)| ids.clone()).collect();

        // Determine per-project base assignments for the winning/best subset.
        let mut project_bases = BTreeMap::new();
        if rule == PricingRule::OneBasePerProject {
            for proj in &self.projects {
                let winner_idx = self.pick_project_base_idx(proj, best_mask);
                project_bases.insert(proj.project.clone(), self.drive_ids[winner_idx].clone());
            }
        }

        // Identify strictly decisive unknowns for winner selection and for supplement construction.
        let mut decisive_for_winner = BTreeSet::new();
        let mut decisive_for_construction = BTreeSet::new();

        if !settled {
            for &(mask, _, _) in &contending {
                self.collect_affecting_unknowns(mask, rule, &mut decisive_for_winner);
            }
        } else {
            self.collect_construction_unknowns(best_mask, rule, &mut decisive_for_construction);
        }

        let mut union_set = BTreeSet::new();
        union_set.extend(decisive_for_winner.iter().cloned());
        union_set.extend(decisive_for_construction.iter().cloned());

        Ok(TripDecision {
            rule,
            k,
            settled,
            chosen_drives: best_ids,
            cost_bounds: best_bounds,
            project_bases,
            contending_subsets,
            decisive_for_winner: decisive_for_winner.into_iter().collect(),
            decisive_for_construction: decisive_for_construction.into_iter().collect(),
            decisive_unknowns: union_set.into_iter().collect(),
        })
    }

    /// Resolve ONLY the supplied decisive unknown cells via a targeted Round 2
    /// `DirectoryInput::Manifest` (`DeclaredDirectory::Focused`, with `FocusedEntry::route_only`
    /// ancestor prefixes and `FocusedEntry::endpoint` target leaves) walk using
    /// `ComparisonRecipe::exact_bytes()`, updating histograms, project totals, unknown state,
    /// and (optionally) the witness spool in place.
    pub fn resolve_decisive_round2(
        &mut self,
        master: &Path,
        drives: &[DriveSpec],
        decisive: &[UndecidedCell],
        spool: Option<&Path>,
    ) -> Result<Round2Report, PickTwoError> {
        if decisive.is_empty() {
            return Ok(Round2Report::default());
        }

        let drive_roots: BTreeMap<&str, &Path> = drives
            .iter()
            .map(|d| (d.id.as_str(), d.root.as_path()))
            .collect();
        let mut by_drive: BTreeMap<String, BTreeSet<PathBuf>> = BTreeMap::new();
        for cell in decisive {
            if !drive_roots.contains_key(cell.drive_id.as_str()) {
                return Err(PickTwoError::InvalidInput(format!(
                    "drive '{}' not supplied for Round 2",
                    cell.drive_id
                )));
            }
            by_drive
                .entry(cell.drive_id.clone())
                .or_default()
                .insert(cell.rel.clone());
        }

        let mut report = Round2Report {
            requested_cells: decisive.len(),
            ..Round2Report::default()
        };

        // Track resolved verdicts `(rel, canon_idx) -> is_good` so we can update spool too.
        let mut resolved_verdicts: BTreeMap<(PathBuf, usize), bool> = BTreeMap::new();

        for (drive_id, rel_set) in &by_drive {
            let canon_idx = self
                .drive_ids
                .iter()
                .position(|id| id == drive_id)
                .ok_or_else(|| PickTwoError::InvalidInput(format!("unknown drive '{drive_id}'")))?;
            let drive_root = drive_roots[drive_id.as_str()];
            let focused_manifest = build_focused_manifest(rel_set.iter().cloned());

            let policy = Round2ExactPolicy {
                target_leaves: rel_set.clone(),
            };
            let config = WalkerConfig {
                execution: Execution::Sequential,
                input: DirectoryInput::Manifest(focused_manifest),
                ..WalkerConfig::default()
            };

            let mut walker: Walker<Round2ExactPolicy, (), ()> = Walker::bind_roots_with_config(
                policy,
                master,
                vec![LaneSpec::new(drive_root)],
                config,
            )?;

            let mut seen_leaves: BTreeMap<PathBuf, bool> = BTreeMap::new();
            let mut fatal: Option<PickTwoError> = None;

            loop {
                let mut abort_msg: Option<String> = None;
                match walker.next_step()? {
                    None => break,
                    Some(Step::Group(g)) => {
                        if g.has_unwinding_lanes() {
                            let detail = g.first_unwinding_error_message().unwrap_or_else(|| {
                                "lane failed during Round 2 observation".to_owned()
                            });
                            abort_msg = Some(detail.clone());
                            fatal = Some(PickTwoError::LaneFailed {
                                lane: 0,
                                drive_id: drive_id.clone(),
                                detail,
                            });
                        } else {
                            let mut group_err: Option<PickTwoError> = None;
                            if let Some(obs) = g.lane(0) {
                                for i in 0..obs.len() {
                                    let entry = obs.entry(i);
                                    if entry.declared_role != Some(DeclaredRole::Endpoint)
                                        || !rel_set.contains(entry.rel)
                                    {
                                        continue;
                                    }
                                    report.comparison_bytes = report
                                        .comparison_bytes
                                        .saturating_add(exact_comparison_bytes(&entry));
                                    let good = match (
                                        entry.source_kind(),
                                        entry.target_kind(),
                                        entry.comparison,
                                    ) {
                                        (
                                            SourceObservation::Observed(Available::Present(
                                                Kind::File,
                                            )),
                                            Available::Present(Kind::File),
                                            Comparison::Equal,
                                        ) => true,
                                        (
                                            SourceObservation::Observed(Available::Present(
                                                Kind::File,
                                            )),
                                            Available::Present(Kind::File),
                                            Comparison::Different,
                                        ) => false,
                                        (
                                            SourceObservation::Observed(Available::Present(
                                                Kind::File,
                                            )),
                                            Available::Absent | Available::Present(_),
                                            Comparison::Different | Comparison::NotAssessed,
                                        ) => false,
                                        (
                                            _,
                                            _,
                                            comp @ (Comparison::Unsupported { .. }
                                            | Comparison::Unresolved { .. }),
                                        ) => {
                                            group_err =
                                                Some(PickTwoError::IndeterminateComparison {
                                                    drive_id: drive_id.clone(),
                                                    rel: entry.rel.to_path_buf(),
                                                    comparison: comp,
                                                });
                                            break;
                                        }
                                        _ => false,
                                    };
                                    seen_leaves.insert(entry.rel.to_path_buf(), good);
                                }
                            }
                            if let Some(err) = group_err {
                                abort_msg = Some(err.to_string());
                                fatal = Some(err);
                            } else {
                                g.commit_default();
                            }
                        }
                    }
                    Some(Step::Finish(_)) => {}
                    Some(Step::Cleanup(c)) => {
                        if fatal.is_none() {
                            fatal = Some(PickTwoError::LaneFailed {
                                lane: c.lane,
                                drive_id: drive_id.clone(),
                                detail: c.primary_error.to_string(),
                            });
                        }
                    }
                }
                if let Some(msg) = abort_msg {
                    walker.abort_all(msg);
                }
            }

            if let Some(err) = fatal {
                return Err(err);
            }
            if !matches!(walker.lane_outcome(0), Some(LaneOutcome::Completed)) {
                return Err(PickTwoError::LaneFailed {
                    lane: 0,
                    drive_id: drive_id.clone(),
                    detail: format!(
                        "unexpected Round 2 lane outcome: {:?}",
                        walker.lane_outcome(0)
                    ),
                });
            }

            let metrics = walker.metrics();
            report.donor_listings += metrics.observation.donor_listings;
            report.target_listings += metrics.observation.target_listings;
            report.comparisons_evaluated += metrics.observation.comparisons_evaluated;
            report.drives_contacted.push(drive_id.clone());

            for rel in rel_set {
                // If an ancestor routing directory was absent or a non-directory on this drive,
                // the walker did not descend to the leaf, which proves the drive cannot supply it.
                let is_good = seen_leaves.get(rel).copied().unwrap_or(false);
                resolved_verdicts.insert((rel.clone(), canon_idx), is_good);
                self.apply_resolved_cell(rel, canon_idx, is_good)?;
                report.resolved_cells += 1;
            }
        }

        if let Some(spool_path) = spool {
            self.rewrite_spool_with_resolutions(spool_path, &resolved_verdicts)?;
        }

        self.metrics.retained_names = self.undecided_cells().len();
        Ok(report)
    }

    /// Stream the application-owned witness spool (after candidate drives have been unplugged!)
    /// and return the exact sorted relative paths required on the supplement for `trip`.
    pub fn supplement(
        &self,
        trip: &TripDecision,
        spool_path: &Path,
    ) -> Result<Vec<PathBuf>, PickTwoError> {
        if !trip.settled || !trip.decisive_for_construction.is_empty() {
            return Err(PickTwoError::UnsettledTrip);
        }

        let chosen_mask = self.subset_mask(
            &trip
                .chosen_drives
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        )?;
        let mut project_base_bits: BTreeMap<OsString, u32> = BTreeMap::new();
        if trip.rule == PricingRule::OneBasePerProject {
            for (proj, drive_id) in &trip.project_bases {
                let idx = self
                    .drive_ids
                    .iter()
                    .position(|id| id == drive_id)
                    .ok_or_else(|| {
                        PickTwoError::InvalidInput(format!("unknown base drive '{drive_id}'"))
                    })?;
                project_base_bits.insert(proj.clone(), 1u32 << idx);
            }
        }

        let file = File::open(spool_path).map_err(|source| PickTwoError::Io {
            operation: "open witness spool",
            path: spool_path.to_path_buf(),
            source,
        })?;
        let reader = BufReader::new(file);
        let mut paths = Vec::new();

        for (line_no, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|source| PickTwoError::Io {
                operation: "read witness spool",
                path: spool_path.to_path_buf(),
                source,
            })?;
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let row = parse_spool_row(&line, line_no + 1)?;
            let needed = match trip.rule {
                PricingRule::FreeMixing => {
                    let def_hit = (row.definite_mask & chosen_mask) != 0;
                    let poss_hit = (row.possible_mask & chosen_mask) != 0;
                    if !def_hit && poss_hit {
                        return Err(PickTwoError::UnsettledTrip);
                    }
                    !def_hit
                }
                PricingRule::OneBasePerProject => {
                    let base_bit = *project_base_bits.get(&row.project).ok_or_else(|| {
                        PickTwoError::CorruptSpool(format!(
                            "missing project base for {:?}",
                            row.project
                        ))
                    })?;
                    let def_hit = (row.definite_mask & base_bit) != 0;
                    let poss_hit = (row.possible_mask & base_bit) != 0;
                    if !def_hit && poss_hit {
                        return Err(PickTwoError::UnsettledTrip);
                    }
                    !def_hit
                }
            };
            if needed {
                paths.push(row.rel);
            }
        }

        paths.sort_by(|a, b| {
            a.as_os_str()
                .as_encoded_bytes()
                .cmp(b.as_os_str().as_encoded_bytes())
        });
        Ok(paths)
    }

    fn apply_resolved_cell(
        &mut self,
        rel: &Path,
        canon_idx: usize,
        is_good: bool,
    ) -> Result<(), PickTwoError> {
        let Some(rec) = self.unknown_files.get_mut(rel) else {
            return Ok(());
        };
        let bit = 1u32 << canon_idx;
        let was_unknown = (rec.possible_mask & bit) != 0 && (rec.definite_mask & bit) == 0;
        if !was_unknown {
            return Ok(());
        }

        let cost = Cost {
            bytes: rec.bytes,
            files: 1,
        };
        let old_def = rec.definite_mask as usize;
        let old_poss = rec.possible_mask as usize;

        if is_good {
            rec.definite_mask |= bit;
            let new_def = rec.definite_mask as usize;
            self.definite_histogram[old_def] =
                self.definite_histogram[old_def].checked_sub(cost)?;
            self.definite_histogram[new_def] =
                self.definite_histogram[new_def].checked_add(cost)?;
            if let Some(proj_name) = &rec.project {
                if let Some(proj) = self.projects.iter_mut().find(|p| &p.project == proj_name) {
                    proj.definite_missing[canon_idx] =
                        proj.definite_missing[canon_idx].checked_sub(cost)?;
                }
            } else {
                self.root_files_definite_missing[canon_idx] =
                    self.root_files_definite_missing[canon_idx].checked_sub(cost)?;
            }
        } else {
            rec.possible_mask &= !bit;
            let new_poss = rec.possible_mask as usize;
            self.possible_histogram[old_poss] =
                self.possible_histogram[old_poss].checked_sub(cost)?;
            self.possible_histogram[new_poss] =
                self.possible_histogram[new_poss].checked_add(cost)?;
            if let Some(proj_name) = &rec.project {
                if let Some(proj) = self.projects.iter_mut().find(|p| &p.project == proj_name) {
                    proj.possible_missing[canon_idx] =
                        proj.possible_missing[canon_idx].checked_add(cost)?;
                }
            } else {
                self.root_files_possible_missing[canon_idx] =
                    self.root_files_possible_missing[canon_idx].checked_add(cost)?;
            }
        }

        if rec.definite_mask == rec.possible_mask {
            self.unknown_files.remove(rel);
        }
        Ok(())
    }

    fn rewrite_spool_with_resolutions(
        &self,
        spool_path: &Path,
        resolved: &BTreeMap<(PathBuf, usize), bool>,
    ) -> Result<(), PickTwoError> {
        let orig = File::open(spool_path).map_err(|source| PickTwoError::Io {
            operation: "open witness spool for update",
            path: spool_path.to_path_buf(),
            source,
        })?;
        let tmp_path = temp_spool_path(spool_path);
        let tmp_file = File::create(&tmp_path).map_err(|source| PickTwoError::Io {
            operation: "create updated witness spool",
            path: tmp_path.clone(),
            source,
        })?;
        let mut writer = BufWriter::new(tmp_file);
        let reader = BufReader::new(orig);

        for (line_no, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|source| PickTwoError::Io {
                operation: "read witness spool during update",
                path: spool_path.to_path_buf(),
                source,
            })?;
            if line.is_empty() || line.starts_with('#') {
                writeln!(writer, "{line}").map_err(|source| PickTwoError::Io {
                    operation: "write updated witness spool header",
                    path: tmp_path.clone(),
                    source,
                })?;
                continue;
            }
            let mut row = parse_spool_row(&line, line_no + 1)?;
            for canon_idx in 0..self.drive_ids.len() {
                if let Some(&is_good) = resolved.get(&(row.rel.clone(), canon_idx)) {
                    let bit = 1u32 << canon_idx;
                    if is_good {
                        row.definite_mask |= bit;
                        row.possible_mask |= bit;
                    } else {
                        row.definite_mask &= !bit;
                        row.possible_mask &= !bit;
                    }
                }
            }
            write_spool_row(
                &mut writer,
                &row.project,
                &row.rel,
                row.bytes,
                row.definite_mask,
                row.possible_mask,
            )
            .map_err(|source| PickTwoError::Io {
                operation: "write updated witness spool row",
                path: tmp_path.clone(),
                source,
            })?;
        }
        writer.flush().map_err(|source| PickTwoError::Io {
            operation: "flush updated witness spool",
            path: tmp_path.clone(),
            source,
        })?;
        drop(writer);
        fs::rename(&tmp_path, spool_path).map_err(|source| PickTwoError::Io {
            operation: "publish updated witness spool",
            path: spool_path.to_path_buf(),
            source,
        })?;
        Ok(())
    }

    fn subset_mask(&self, selected_ids: &[&str]) -> Result<u32, PickTwoError> {
        if selected_ids.is_empty() {
            return Err(PickTwoError::InvalidInput(
                "drive subset must be non-empty".to_owned(),
            ));
        }
        let mut mask = 0u32;
        for &id in selected_ids {
            let idx =
                self.drive_ids.iter().position(|d| d == id).ok_or_else(|| {
                    PickTwoError::InvalidInput(format!("unknown drive ID '{id}'"))
                })?;
            mask |= 1u32 << idx;
        }
        Ok(mask)
    }

    fn mask_to_ids(&self, mask: u32) -> Vec<String> {
        self.drive_ids
            .iter()
            .enumerate()
            .filter(|&(i, _)| (mask & (1u32 << i)) != 0)
            .map(|(_, id)| id.clone())
            .collect()
    }

    fn quote_bounds_mask(&self, mask: u32, rule: PricingRule) -> Result<CostBounds, PickTwoError> {
        match rule {
            PricingRule::FreeMixing => {
                let mut lower = Cost::ZERO;
                let mut upper = Cost::ZERO;
                for (m, &cost) in self.possible_histogram.iter().enumerate() {
                    if (m as u32 & mask) == 0 {
                        lower = lower.checked_add(cost)?;
                    }
                }
                for (m, &cost) in self.definite_histogram.iter().enumerate() {
                    if (m as u32 & mask) == 0 {
                        upper = upper.checked_add(cost)?;
                    }
                }
                Ok(CostBounds { lower, upper })
            }
            PricingRule::OneBasePerProject => {
                let mut lower = Cost::ZERO;
                let mut upper = Cost::ZERO;
                for proj in &self.projects {
                    let proj_lower = min_cost_in_mask(&proj.possible_missing, mask);
                    let proj_upper = min_cost_in_mask(&proj.definite_missing, mask);
                    lower = lower.checked_add(proj_lower)?;
                    upper = upper.checked_add(proj_upper)?;
                }
                if self
                    .root_files_definite_missing
                    .iter()
                    .any(|c| *c != Cost::ZERO)
                    || self
                        .root_files_possible_missing
                        .iter()
                        .any(|c| *c != Cost::ZERO)
                {
                    lower = lower
                        .checked_add(min_cost_in_mask(&self.root_files_possible_missing, mask))?;
                    upper = upper
                        .checked_add(min_cost_in_mask(&self.root_files_definite_missing, mask))?;
                }
                Ok(CostBounds { lower, upper })
            }
        }
    }

    /// Pick the deterministic winning base drive index for one project given subset `mask`.
    /// Prefers a drive whose definite missing cost already attains the project's optimistic lower
    /// bound (avoiding unnecessary Round 2 reads when another drive in `mask` already proves
    /// optimality), breaking ties by lowest canonical drive index (lexicographic stable drive ID).
    fn pick_project_base_idx(&self, proj: &ProjectTotals, mask: u32) -> usize {
        let min_possible = min_cost_in_mask(&proj.possible_missing, mask);
        if let Some(proven_opt) = (0..self.drive_ids.len())
            .find(|&i| (mask & (1u32 << i)) != 0 && proj.definite_missing[i] == min_possible)
        {
            return proven_opt;
        }
        (0..self.drive_ids.len())
            .filter(|&i| (mask & (1u32 << i)) != 0)
            .min_by_key(|&i| (proj.definite_missing[i], i))
            .expect("non-empty subset mask")
    }

    fn collect_affecting_unknowns(
        &self,
        mask: u32,
        rule: PricingRule,
        out: &mut BTreeSet<UndecidedCell>,
    ) {
        match rule {
            PricingRule::FreeMixing => {
                for rec in self.unknown_files.values() {
                    // Only affects FreeMixing(mask) if NO drive in `mask` definitely has it,
                    // while AT LEAST ONE drive in `mask` possibly has it.
                    if (rec.definite_mask & mask) == 0 && (rec.possible_mask & mask) != 0 {
                        let unknown_in_mask = (rec.possible_mask & !rec.definite_mask) & mask;
                        for (i, id) in self.drive_ids.iter().enumerate() {
                            if (unknown_in_mask & (1u32 << i)) != 0 {
                                out.insert(UndecidedCell {
                                    drive_id: id.clone(),
                                    project: rec.project.clone().unwrap_or_default(),
                                    rel: rec.rel.clone(),
                                    bytes: rec.bytes,
                                });
                            }
                        }
                    }
                }
            }
            PricingRule::OneBasePerProject => {
                for proj in &self.projects {
                    let proj_upper = min_cost_in_mask(&proj.definite_missing, mask);
                    let proj_lower = min_cost_in_mask(&proj.possible_missing, mask);
                    if proj_lower == proj_upper {
                        continue;
                    }
                    // Only drives in `mask` whose possible_missing < proj_upper can improve this project!
                    let improving_drives_mask: u32 = (0..self.drive_ids.len())
                        .filter(|&i| {
                            (mask & (1u32 << i)) != 0
                                && proj.possible_missing[i] < proj_upper
                                && proj.possible_missing[i] < proj.definite_missing[i]
                        })
                        .fold(0u32, |acc, i| acc | (1u32 << i));
                    for rec in self.unknown_files.values() {
                        if rec.project.as_ref() != Some(&proj.project) {
                            continue;
                        }
                        let relevant =
                            (rec.possible_mask & !rec.definite_mask) & improving_drives_mask;
                        for (i, id) in self.drive_ids.iter().enumerate() {
                            if (relevant & (1u32 << i)) != 0 {
                                out.insert(UndecidedCell {
                                    drive_id: id.clone(),
                                    project: proj.project.clone(),
                                    rel: rec.rel.clone(),
                                    bytes: rec.bytes,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn collect_construction_unknowns(
        &self,
        winner_mask: u32,
        rule: PricingRule,
        out: &mut BTreeSet<UndecidedCell>,
    ) {
        match rule {
            PricingRule::FreeMixing => {
                // Any file where winner_mask has no definite copy but has a possible copy needs resolution
                // before we know whether to put it on the supplement.
                self.collect_affecting_unknowns(winner_mask, PricingRule::FreeMixing, out);
            }
            PricingRule::OneBasePerProject => {
                for proj in &self.projects {
                    let chosen_base_idx = self.pick_project_base_idx(proj, winner_mask);
                    let min_possible = min_cost_in_mask(&proj.possible_missing, winner_mask);
                    // If `chosen_base_idx` already achieves `min_possible` with its definite_missing,
                    // its supplement is already exact (and optimal) — zero unknowns needed for this project!
                    if proj.definite_missing[chosen_base_idx] == min_possible {
                        continue;
                    }
                    // Otherwise we need to resolve unknowns for drives in `winner_mask` that could still
                    // become the optimal base OR for `chosen_base_idx` itself.
                    let relevant_drives_mask: u32 = (0..self.drive_ids.len())
                        .filter(|&i| {
                            (winner_mask & (1u32 << i)) != 0
                                && proj.possible_missing[i] < proj.definite_missing[i]
                        })
                        .fold(0u32, |acc, i| acc | (1u32 << i));
                    for rec in self.unknown_files.values() {
                        if rec.project.as_ref() != Some(&proj.project) {
                            continue;
                        }
                        let relevant =
                            (rec.possible_mask & !rec.definite_mask) & relevant_drives_mask;
                        for (i, id) in self.drive_ids.iter().enumerate() {
                            if (relevant & (1u32 << i)) != 0 {
                                out.insert(UndecidedCell {
                                    drive_id: id.clone(),
                                    project: proj.project.clone(),
                                    rel: rec.rel.clone(),
                                    bytes: rec.bytes,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

fn min_cost_in_mask(costs: &[Cost], mask: u32) -> Cost {
    costs
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| ((mask & (1u32 << i)) != 0).then_some(c))
        .min()
        .expect("non-empty subset mask")
}

fn cmp_subset_cost(
    a_cost: Cost,
    a_ids: &[String],
    b_cost: Cost,
    b_ids: &[String],
    tie_break: &TieBreak,
) -> std::cmp::Ordering {
    a_cost.cmp(&b_cost).then_with(|| match tie_break {
        TieBreak::Lexicographic => a_ids.cmp(b_ids),
        TieBreak::PreferDrive(pref) => {
            let a_has = a_ids.iter().any(|id| id == pref);
            let b_has = b_ids.iter().any(|id| id == pref);
            // `true` (has preferred drive) should sort BEFORE `false`.
            b_has.cmp(&a_has).then_with(|| a_ids.cmp(b_ids))
        }
    })
}

/// Run the **dense carrier** Pick Two survey (all `N` lanes descend every master directory;
/// lane `0` carries the joint postorder accumulator via `Walker`'s built-in `A = Option<Box<DirAcc>>`).
pub fn survey_dense(
    master: &Path,
    drives: &[DriveSpec],
    save: Save<'_>,
) -> Result<Survey, PickTwoError> {
    survey_dense_with_withhold(master, drives, save, |_, _| false)
}

/// Run the **dense carrier** Pick Two survey with a caller-supplied Round 1 withholding predicate
/// `withhold(drive_id, rel_path)` that omits `exact_bytes()` on selected equal-size regular pairs.
pub fn survey_dense_with_withhold<F>(
    master: &Path,
    drives: &[DriveSpec],
    save: Save<'_>,
    withhold: F,
) -> Result<Survey, PickTwoError>
where
    F: Fn(&str, &Path) -> bool + Sync,
{
    let prep = prepare_drives(drives)?;
    let mut spool = SpoolSession::begin(save, &prep.canonical_ids)?;

    let policy = PickTwoPolicy {
        lane_drive_ids: prep.input_order.clone(),
        withhold,
        dense_descend_missing: true,
    };

    let lane_specs: Vec<LaneSpec<(), Option<Box<DirAcc>>>> = drives
        .iter()
        .map(|d| LaneSpec::with_state(&d.root, (), None))
        .collect();
    let config = WalkerConfig {
        execution: Execution::Sequential,
        input: DirectoryInput::Physical,
        ..WalkerConfig::default()
    };

    let mut walker = Walker::bind_roots_with_config(policy, master, lane_specs, config)?;
    let n = prep.canonical_ids.len();
    const CARRIER: usize = 0;

    let mut scratch = CorrespondenceScratch::new();
    let mut base_possible = vec![false; n];
    let mut admitted_lane_entries = 0usize;
    let mut comparison_bytes = 0u64;
    let mut unknown_files: BTreeMap<PathBuf, FileUnknownRecord> = BTreeMap::new();
    let mut root_acc: Option<DirAcc> = None;
    let mut fatal: Option<PickTwoError> = None;

    loop {
        let mut abort_msg: Option<String> = None;
        match walker.next_step()? {
            None => break,
            Some(Step::Group(mut g)) => {
                if g.has_unwinding_lanes() {
                    let detail = g
                        .first_unwinding_error_message()
                        .unwrap_or_else(|| "lane failed during observation".to_owned());
                    abort_msg = Some(detail.clone());
                    fatal = Some(PickTwoError::LaneFailed {
                        lane: 0,
                        drive_id: prep.input_order[0].clone(),
                        detail,
                    });
                } else {
                    let participating = g.participating_lanes();
                    if participating.len() != n {
                        let detail =
                            format!("expected {n} participating lanes, got {participating:?}");
                        abort_msg = Some(detail.clone());
                        fatal = Some(PickTwoError::LaneFailed {
                            lane: 0,
                            drive_id: prep.input_order[0].clone(),
                            detail,
                        });
                    } else {
                        let rel = g.relative().to_path_buf();
                        let res = (|| -> Result<DirAcc, PickTwoError> {
                            for &lane_id in &participating {
                                let obs =
                                    g.lane(lane_id).ok_or_else(|| PickTwoError::LaneFailed {
                                        lane: lane_id,
                                        drive_id: prep.input_order[lane_id].clone(),
                                        detail: "missing expected dense lane".to_owned(),
                                    })?;
                                base_possible[lane_id] = obs.context().base_possible;
                            }

                            let mut local = DirAcc::new(n);
                            let project = project_of_relative(&rel);
                            let mut rows = g.correspondences_with(&participating, &mut scratch);

                            while let Some(row) = rows.next_row() {
                                if row.len() != n {
                                    return Err(PickTwoError::LaneFailed {
                                        lane: 0,
                                        drive_id: prep.input_order[0].clone(),
                                        detail: format!(
                                            "dense row {} exposed by {} lanes, expected {n}",
                                            row.relative().display(),
                                            row.len()
                                        ),
                                    });
                                }
                                admitted_lane_entries += row.len();
                                let entry_rel = row.relative();
                                let (_, e0) = row.members().next().expect("non-empty row");

                                let master_kind = match e0.source_kind() {
                                    SourceObservation::Observed(Available::Present(k)) => k,
                                    other => {
                                        return Err(PickTwoError::LaneFailed {
                                            lane: 0,
                                            drive_id: prep.input_order[0].clone(),
                                            detail: format!(
                                                "expected present master entry at {}, got {other:?}",
                                                entry_rel.display()
                                            ),
                                        });
                                    }
                                };

                                match master_kind {
                                    Kind::Directory => continue,
                                    Kind::File => {}
                                    other => {
                                        return Err(PickTwoError::UnsupportedMasterKind {
                                            rel: entry_rel.to_path_buf(),
                                            kind: other,
                                        });
                                    }
                                }

                                let bytes = e0
                                    .source
                                    .observed()
                                    .flatten()
                                    .and_then(|s| s.attributes.present())
                                    .map(|m| m.len())
                                    .ok_or_else(|| PickTwoError::MissingMasterMetadata {
                                        rel: entry_rel.to_path_buf(),
                                    })?;

                                let mut definite_mask = 0u32;
                                let mut possible_mask = 0u32;

                                for (lane_id, ej) in row.members() {
                                    comparison_bytes = comparison_bytes
                                        .saturating_add(exact_comparison_bytes(&ej));
                                    let state = classify_file_entry(
                                        base_possible[lane_id],
                                        bytes,
                                        &ej,
                                        &prep.input_order[lane_id],
                                    )?;
                                    let canon_bit = 1u32 << prep.lane_to_canon[lane_id];
                                    match state {
                                        CopyState::Good => {
                                            definite_mask |= canon_bit;
                                            possible_mask |= canon_bit;
                                        }
                                        CopyState::Unknown => {
                                            possible_mask |= canon_bit;
                                        }
                                        CopyState::Bad => {}
                                    }
                                }

                                local.record_file(bytes, definite_mask, possible_mask)?;
                                if definite_mask != possible_mask {
                                    unknown_files.insert(
                                        entry_rel.to_path_buf(),
                                        FileUnknownRecord {
                                            project: project.clone(),
                                            rel: entry_rel.to_path_buf(),
                                            bytes,
                                            definite_mask,
                                            possible_mask,
                                        },
                                    );
                                }
                                if let Some(sp) = spool.as_mut() {
                                    let proj_os = project.as_deref().unwrap_or(OsStr::new(""));
                                    sp.write_row(
                                        proj_os,
                                        entry_rel,
                                        bytes,
                                        definite_mask,
                                        possible_mask,
                                    )?;
                                }
                            }
                            Ok(local)
                        })();

                        match res {
                            Ok(local) => {
                                *g.lane_acc_mut(CARRIER).expect("carrier lane") =
                                    Some(Box::new(local));
                                g.commit_default();
                            }
                            Err(err) => {
                                abort_msg = Some(err.to_string());
                                fatal = Some(err);
                            }
                        }
                    }
                }
            }
            Some(Step::Finish(f)) if f.lane == CARRIER => {
                let subtotal = *f
                    .acc
                    .expect("carrier accumulator initialized on group entry");
                if let Some(parent) = f.parent_acc {
                    let parent_acc = parent.as_mut().expect("parent carrier accumulator");
                    if let Err(err) = parent_acc.absorb_child(&f.relative, subtotal) {
                        fatal = Some(err);
                    }
                } else {
                    root_acc = Some(subtotal);
                }
            }
            Some(Step::Finish(_)) => {}
            Some(Step::Cleanup(c)) => {
                if fatal.is_none() {
                    fatal = Some(PickTwoError::LaneFailed {
                        lane: c.lane,
                        drive_id: prep.input_order[c.lane].clone(),
                        detail: c.primary_error.to_string(),
                    });
                }
            }
        }
        if let Some(msg) = abort_msg {
            walker.abort_all(msg);
        }
    }

    if let Some(err) = fatal {
        if let Some(sp) = spool {
            sp.discard();
        }
        return Err(err);
    }

    verify_all_lanes_completed(&walker, &prep.input_order, spool.as_mut())?;
    let spooled_rows = match spool {
        Some(sp) => sp.publish()?,
        None => 0,
    };

    let final_acc = root_acc
        .ok_or_else(|| PickTwoError::InvalidInput("root frame never finished".to_owned()))?;
    let metrics = build_metrics(
        &walker,
        &prep.input_order,
        comparison_bytes,
        admitted_lane_entries,
        unknown_files
            .values()
            .map(|r| (r.possible_mask & !r.definite_mask).count_ones() as usize)
            .sum(),
        spooled_rows,
    );

    Ok(Survey {
        drive_ids: prep.canonical_ids,
        input_order: prep.input_order,
        definite_histogram: final_acc.definite_histogram,
        possible_histogram: final_acc.possible_histogram,
        projects: final_acc.projects,
        root_files_definite_missing: final_acc.definite_missing,
        root_files_possible_missing: final_acc.possible_missing,
        unknown_files,
        metrics,
    })
}

/// Run the **sparse base-retiring** Pick Two survey.
///
/// Whenever a candidate drive lacks (or blocks) a master subdirectory, that drive retires at
/// the parent and never descends into the missing subtree. When *no* candidate drive has a
/// master subdirectory (a wholly absent branch), only **one** inventory lane descends with
/// `Sides::SOURCE_ONLY` to account for the master bytes without paying `N` lanes to say "no".
/// Because lane `0` itself may retire on a branch another drive possesses, postorder folding
/// uses a small `O(depth)` coordinate fold stack in user code.
pub fn survey_sparse(
    master: &Path,
    drives: &[DriveSpec],
    save: Save<'_>,
) -> Result<Survey, PickTwoError> {
    survey_sparse_with_withhold(master, drives, save, |_, _| false)
}

/// Sparse base-retiring survey with caller-supplied Round 1 comparison withholding.
pub fn survey_sparse_with_withhold<F>(
    master: &Path,
    drives: &[DriveSpec],
    save: Save<'_>,
    withhold: F,
) -> Result<Survey, PickTwoError>
where
    F: Fn(&str, &Path) -> bool + Sync,
{
    let prep = prepare_drives(drives)?;
    let mut spool = SpoolSession::begin(save, &prep.canonical_ids)?;

    let policy = PickTwoPolicy {
        lane_drive_ids: prep.input_order.clone(),
        withhold,
        dense_descend_missing: false,
    };

    let lane_specs: Vec<LaneSpec<(), ()>> = drives.iter().map(|d| LaneSpec::new(&d.root)).collect();
    let config = WalkerConfig {
        execution: Execution::Sequential,
        input: DirectoryInput::Physical,
        ..WalkerConfig::default()
    };

    let mut walker = Walker::bind_roots_with_config(policy, master, lane_specs, config)?;
    let n = prep.canonical_ids.len();

    struct CoordFoldFrame {
        relative: PathBuf,
        remaining_lanes: usize,
        acc: DirAcc,
    }

    let mut fold_stack: Vec<CoordFoldFrame> = Vec::new();
    let mut scratch = CorrespondenceScratch::new();
    let mut base_possible = vec![false; n];
    let mut admitted_lane_entries = 0usize;
    let mut comparison_bytes = 0u64;
    let mut unknown_files: BTreeMap<PathBuf, FileUnknownRecord> = BTreeMap::new();
    let mut root_acc: Option<DirAcc> = None;
    let mut fatal: Option<PickTwoError> = None;

    loop {
        let mut abort_msg: Option<String> = None;
        match walker.next_step()? {
            None => break,
            Some(Step::Group(g)) => {
                if g.has_unwinding_lanes() {
                    let detail = g
                        .first_unwinding_error_message()
                        .unwrap_or_else(|| "lane failed during sparse observation".to_owned());
                    abort_msg = Some(detail.clone());
                    fatal = Some(PickTwoError::LaneFailed {
                        lane: 0,
                        drive_id: prep.input_order[0].clone(),
                        detail,
                    });
                } else {
                    let participating = g.participating_lanes();
                    let rel = g.relative().to_path_buf();

                    let res =
                        (|| -> Result<(DirAcc, CommitPlan<LaneCtx, (), ()>), PickTwoError> {
                            for &lane_id in &participating {
                                let obs =
                                    g.lane(lane_id).ok_or_else(|| PickTwoError::LaneFailed {
                                        lane: lane_id,
                                        drive_id: prep.input_order[lane_id].clone(),
                                        detail: "missing participating sparse lane".to_owned(),
                                    })?;
                                base_possible[lane_id] = obs.context().base_possible;
                            }

                            let mut local = DirAcc::new(n);
                            let project = project_of_relative(&rel);
                            let mut per_lane_descents: Vec<Vec<ChildChoice<LaneCtx, (), ()>>> =
                                (0..participating.len()).map(|_| Vec::new()).collect();
                            let mut rows = g.correspondences_with(&participating, &mut scratch);

                            while let Some(row) = rows.next_row() {
                                if row.len() != participating.len() {
                                    return Err(PickTwoError::LaneFailed {
                                        lane: participating[0],
                                        drive_id: prep.input_order[participating[0]].clone(),
                                        detail: format!(
                                            "sparse row {} exposed by {} lanes, expected {}",
                                            row.relative().display(),
                                            row.len(),
                                            participating.len()
                                        ),
                                    });
                                }
                                admitted_lane_entries += row.len();
                                let name = row.name();
                                let entry_rel = row.relative();
                                let (first_lane, e0) = row.members().next().expect("non-empty row");

                                let master_kind = match e0.source_kind() {
                                    SourceObservation::Observed(Available::Present(k)) => k,
                                    other => {
                                        return Err(PickTwoError::LaneFailed {
                                            lane: first_lane,
                                            drive_id: prep.input_order[first_lane].clone(),
                                            detail: format!(
                                                "expected present master entry at {}, got {other:?}",
                                                entry_rel.display()
                                            ),
                                        });
                                    }
                                };

                                match master_kind {
                                    Kind::Directory => {
                                        let mut any_contender = false;
                                        for (pos, (lane_id, ej)) in row.members().enumerate() {
                                            if base_possible[lane_id]
                                                && ej.target_kind()
                                                    == Available::Present(Kind::Directory)
                                            {
                                                any_contender = true;
                                                per_lane_descents[pos].push(ChildChoice {
                                                    name: name.to_os_string(),
                                                    sides: Sides::BOTH,
                                                    context: LaneCtx {
                                                        base_possible: true,
                                                    },
                                                    state: (),
                                                    acc: (),
                                                });
                                            }
                                        }
                                        if !any_contender {
                                            per_lane_descents[0].push(ChildChoice {
                                                name: name.to_os_string(),
                                                sides: Sides::SOURCE_ONLY,
                                                context: LaneCtx {
                                                    base_possible: false,
                                                },
                                                state: (),
                                                acc: (),
                                            });
                                        }
                                        continue;
                                    }
                                    Kind::File => {}
                                    other => {
                                        return Err(PickTwoError::UnsupportedMasterKind {
                                            rel: entry_rel.to_path_buf(),
                                            kind: other,
                                        });
                                    }
                                }

                                let bytes = e0
                                    .source
                                    .observed()
                                    .flatten()
                                    .and_then(|s| s.attributes.present())
                                    .map(|m| m.len())
                                    .ok_or_else(|| PickTwoError::MissingMasterMetadata {
                                        rel: entry_rel.to_path_buf(),
                                    })?;

                                let mut definite_mask = 0u32;
                                let mut possible_mask = 0u32;

                                for (lane_id, ej) in row.members() {
                                    comparison_bytes = comparison_bytes
                                        .saturating_add(exact_comparison_bytes(&ej));
                                    let state = classify_file_entry(
                                        base_possible[lane_id],
                                        bytes,
                                        &ej,
                                        &prep.input_order[lane_id],
                                    )?;
                                    let canon_bit = 1u32 << prep.lane_to_canon[lane_id];
                                    match state {
                                        CopyState::Good => {
                                            definite_mask |= canon_bit;
                                            possible_mask |= canon_bit;
                                        }
                                        CopyState::Unknown => {
                                            possible_mask |= canon_bit;
                                        }
                                        CopyState::Bad => {}
                                    }
                                }

                                local.record_file(bytes, definite_mask, possible_mask)?;
                                if definite_mask != possible_mask {
                                    unknown_files.insert(
                                        entry_rel.to_path_buf(),
                                        FileUnknownRecord {
                                            project: project.clone(),
                                            rel: entry_rel.to_path_buf(),
                                            bytes,
                                            definite_mask,
                                            possible_mask,
                                        },
                                    );
                                }
                                if let Some(sp) = spool.as_mut() {
                                    let proj_os = project.as_deref().unwrap_or(OsStr::new(""));
                                    sp.write_row(
                                        proj_os,
                                        entry_rel,
                                        bytes,
                                        definite_mask,
                                        possible_mask,
                                    )?;
                                }
                            }

                            let plan = CommitPlan {
                                lanes: participating
                                    .iter()
                                    .copied()
                                    .zip(per_lane_descents)
                                    .map(|(lane, child_descents)| LaneCommit {
                                        lane,
                                        child_descents,
                                        extra_pruned_children: 0,
                                    })
                                    .collect(),
                            };
                            Ok((local, plan))
                        })();

                    match res {
                        Ok((local, plan)) => {
                            fold_stack.push(CoordFoldFrame {
                                relative: rel,
                                remaining_lanes: participating.len(),
                                acc: local,
                            });
                            g.commit(plan);
                        }
                        Err(err) => {
                            abort_msg = Some(err.to_string());
                            fatal = Some(err);
                        }
                    }
                }
            }
            Some(Step::Finish(f)) => {
                if fatal.is_some() {
                    continue;
                }
                let top = fold_stack.last_mut().expect("active coordinate fold frame");
                debug_assert_eq!(top.relative, f.relative);
                top.remaining_lanes -= 1;
                if top.remaining_lanes == 0 {
                    let finished = fold_stack.pop().expect("finished coordinate fold frame");
                    if let Some(parent) = fold_stack.last_mut() {
                        if let Err(err) = parent.acc.absorb_child(&finished.relative, finished.acc)
                        {
                            fatal = Some(err);
                        }
                    } else {
                        root_acc = Some(finished.acc);
                    }
                }
            }
            Some(Step::Cleanup(c)) => {
                if fatal.is_none() {
                    fatal = Some(PickTwoError::LaneFailed {
                        lane: c.lane,
                        drive_id: prep.input_order[c.lane].clone(),
                        detail: c.primary_error.to_string(),
                    });
                }
            }
        }
        if let Some(msg) = abort_msg {
            walker.abort_all(msg);
        }
    }

    if let Some(err) = fatal {
        if let Some(sp) = spool {
            sp.discard();
        }
        return Err(err);
    }

    verify_all_lanes_completed(&walker, &prep.input_order, spool.as_mut())?;
    let spooled_rows = match spool {
        Some(sp) => sp.publish()?,
        None => 0,
    };

    let final_acc = root_acc
        .ok_or_else(|| PickTwoError::InvalidInput("root frame never finished".to_owned()))?;
    let metrics = build_metrics(
        &walker,
        &prep.input_order,
        comparison_bytes,
        admitted_lane_entries,
        unknown_files
            .values()
            .map(|r| (r.possible_mask & !r.definite_mask).count_ones() as usize)
            .sum(),
        spooled_rows,
    );

    Ok(Survey {
        drive_ids: prep.canonical_ids,
        input_order: prep.input_order,
        definite_histogram: final_acc.definite_histogram,
        possible_histogram: final_acc.possible_histogram,
        projects: final_acc.projects,
        root_files_definite_missing: final_acc.definite_missing,
        root_files_possible_missing: final_acc.possible_missing,
        unknown_files,
        metrics,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyState {
    Good,
    Bad,
    Unknown,
}

fn classify_file_entry(
    base_possible: bool,
    master_bytes: u64,
    entry: &diff_dirs_tree_api::EntryView<'_>,
    drive_id: &str,
) -> Result<CopyState, PickTwoError> {
    if !base_possible {
        return Ok(CopyState::Bad);
    }
    match entry.target_kind() {
        Available::Present(Kind::File) => {
            if entry.omitted {
                // Deliberately withheld comparison in Round 1: still reject on size mismatch if
                // target attributes were acquired, otherwise mark Unknown!
                if let Some(t_meta) = entry.target.and_then(|t| t.attributes.present())
                    && t_meta.len() != master_bytes
                {
                    return Ok(CopyState::Bad);
                }
                return Ok(CopyState::Unknown);
            }
            match entry.comparison {
                Comparison::Equal => Ok(CopyState::Good),
                Comparison::Different => Ok(CopyState::Bad),
                other => Err(PickTwoError::IndeterminateComparison {
                    drive_id: drive_id.to_owned(),
                    rel: entry.rel.to_path_buf(),
                    comparison: other,
                }),
            }
        }
        Available::Absent | Available::Present(_) | Available::NotRequested => Ok(CopyState::Bad),
        Available::Failed(stage) => Err(PickTwoError::LaneFailed {
            lane: 0,
            drive_id: drive_id.to_owned(),
            detail: format!("target entry failed at {stage} for {}", entry.rel.display()),
        }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LaneCtx {
    base_possible: bool,
}

struct PickTwoPolicy<F> {
    lane_drive_ids: Vec<String>,
    withhold: F,
    dense_descend_missing: bool,
}

impl<F> ObservationPolicy for PickTwoPolicy<F>
where
    F: Fn(&str, &Path) -> bool + Sync,
{
    type Context = LaneCtx;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
        if root.source_kind != Some(Kind::Directory) {
            return Err(PolicyError::new(format!(
                "master root {} must be a real directory (got {:?})",
                root.source_root.display(),
                root.source_kind
            )));
        }
        if root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new(format!(
                "drive root {} must be a real directory (got {:?})",
                root.target_root.display(),
                root.target_kind
            )));
        }
        Ok(RootAdmission::Enter {
            context: LaneCtx {
                base_possible: true,
            },
            sides: Sides::BOTH,
        })
    }

    fn names(
        &self,
        _ctx: &Self::Context,
        _parent: &Path,
        _name: &OsStr,
        presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        // Under DirectoryInput::Physical, admit every master name and drop drive-only extras.
        if presence.source {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let src_kind = match input.source_kind {
            SourceObservation::Observed(Available::Present(k)) => k,
            other => {
                return Err(PolicyError::new(format!(
                    "expected present master kind at {:?}/{:?}, got {other:?}",
                    input.parent_rel, input.name
                )));
            }
        };

        match src_kind {
            Kind::Directory => {
                let mut decision = ShapeDecision::omit();
                let target_is_dir =
                    ctx.base_possible && input.target_kind == Available::Present(Kind::Directory);
                if target_is_dir {
                    decision = decision.with_descent(
                        Sides::BOTH,
                        LaneCtx {
                            base_possible: true,
                        },
                    );
                } else if self.dense_descend_missing {
                    decision = decision.with_descent(
                        Sides::SOURCE_ONLY,
                        LaneCtx {
                            base_possible: false,
                        },
                    );
                }
                Ok(decision)
            }
            Kind::File => {
                let src_demand = Demand {
                    attributes: true,
                    literal_link: false,
                    xattrs: None,
                };
                if ctx.base_possible && input.target_kind == Available::Present(Kind::File) {
                    let rel = if input.parent_rel.as_os_str().is_empty() {
                        PathBuf::from(input.name)
                    } else {
                        input.parent_rel.join(input.name)
                    };
                    let drive_id = &self.lane_drive_ids[input.lane];
                    if (self.withhold)(drive_id, &rel) {
                        // Omit exact_bytes() comparison in Round 1, while still asking for attributes
                        // so size mismatches are rejected immediately without reading content bytes.
                        return Ok(ShapeDecision {
                            assessment: Assessment::Omit,
                            demands: SideDemands {
                                source: src_demand,
                                target: Demand {
                                    attributes: true,
                                    literal_link: false,
                                    xattrs: None,
                                },
                            },
                            default_descent: None,
                        });
                    }
                    Ok(ShapeDecision::compare(
                        ComparisonRecipe::exact_bytes(),
                        SideDemands {
                            source: src_demand,
                            target: Demand {
                                attributes: true,
                                literal_link: false,
                                xattrs: None,
                            },
                        },
                    ))
                } else {
                    Ok(ShapeDecision {
                        assessment: Assessment::Omit,
                        demands: SideDemands {
                            source: src_demand,
                            target: Demand::NONE,
                        },
                        default_descent: None,
                    })
                }
            }
            other => Err(PolicyError::new(format!(
                "unsupported master entry kind {other:?} at {:?}/{:?}",
                input.parent_rel, input.name
            ))),
        }
    }
}

struct Round2ExactPolicy {
    target_leaves: BTreeSet<PathBuf>,
}

impl ObservationPolicy for Round2ExactPolicy {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        if root.source_kind != Some(Kind::Directory) || root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new("Round 2 requires real directory roots"));
        }
        Ok(RootAdmission::Enter {
            context: (),
            sides: Sides::BOTH,
        })
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let rel = if input.parent_rel.as_os_str().is_empty() {
            PathBuf::from(input.name)
        } else {
            input.parent_rel.join(input.name)
        };
        let src_kind = match input.source_kind {
            SourceObservation::Observed(Available::Present(k)) => Some(k),
            _ => None,
        };
        match (src_kind, input.target_kind) {
            (Some(Kind::Directory), Available::Present(Kind::Directory)) => {
                Ok(ShapeDecision::omit().with_descent(Sides::BOTH, ()))
            }
            (Some(Kind::File), Available::Present(Kind::File))
                if self.target_leaves.contains(&rel) =>
            {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::exact_bytes(),
                    SideDemands {
                        source: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                        target: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                    },
                ))
            }
            _ => Ok(ShapeDecision::omit()),
        }
    }
}

#[derive(Clone, Debug)]
struct DirAcc {
    definite_histogram: Vec<Cost>,
    possible_histogram: Vec<Cost>,
    definite_missing: Vec<Cost>,
    possible_missing: Vec<Cost>,
    projects: Vec<ProjectTotals>,
}

impl DirAcc {
    fn new(drive_count: usize) -> Self {
        Self {
            definite_histogram: vec![Cost::ZERO; 1usize << drive_count],
            possible_histogram: vec![Cost::ZERO; 1usize << drive_count],
            definite_missing: vec![Cost::ZERO; drive_count],
            possible_missing: vec![Cost::ZERO; drive_count],
            projects: Vec::new(),
        }
    }

    fn record_file(
        &mut self,
        bytes: u64,
        definite_mask: u32,
        possible_mask: u32,
    ) -> Result<(), PickTwoError> {
        let cost = Cost { bytes, files: 1 };
        let def_idx = definite_mask as usize;
        let poss_idx = possible_mask as usize;
        self.definite_histogram[def_idx] = self.definite_histogram[def_idx].checked_add(cost)?;
        self.possible_histogram[poss_idx] = self.possible_histogram[poss_idx].checked_add(cost)?;

        for j in 0..self.definite_missing.len() {
            let bit = 1u32 << j;
            if (definite_mask & bit) == 0 {
                self.definite_missing[j] = self.definite_missing[j].checked_add(cost)?;
            }
            if (possible_mask & bit) == 0 {
                self.possible_missing[j] = self.possible_missing[j].checked_add(cost)?;
            }
        }
        Ok(())
    }

    fn absorb_child(&mut self, child_rel: &Path, child: DirAcc) -> Result<(), PickTwoError> {
        for (dst, src) in self
            .definite_histogram
            .iter_mut()
            .zip(child.definite_histogram.iter())
        {
            *dst = dst.checked_add(*src)?;
        }
        for (dst, src) in self
            .possible_histogram
            .iter_mut()
            .zip(child.possible_histogram.iter())
        {
            *dst = dst.checked_add(*src)?;
        }

        if is_top_level_project(child_rel) {
            // At a top-level project directory return, capture its per-drive missing vectors
            // as a distinct project boundary instead of collapsing them into root's file totals.
            self.projects.push(ProjectTotals {
                project: child_rel.as_os_str().to_os_string(),
                definite_missing: child.definite_missing,
                possible_missing: child.possible_missing,
            });
            self.projects.sort_by(|a, b| {
                a.project
                    .as_encoded_bytes()
                    .cmp(b.project.as_encoded_bytes())
            });
        } else {
            // Inside a project (or nested subdirs like `common/empty/`), sum into the enclosing
            // project's missing vectors.
            for (dst, src) in self
                .definite_missing
                .iter_mut()
                .zip(child.definite_missing.iter())
            {
                *dst = dst.checked_add(*src)?;
            }
            for (dst, src) in self
                .possible_missing
                .iter_mut()
                .zip(child.possible_missing.iter())
            {
                *dst = dst.checked_add(*src)?;
            }
            self.projects.extend(child.projects);
        }
        Ok(())
    }
}

fn is_top_level_project(rel: &Path) -> bool {
    let mut comps = rel.components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

fn project_of_relative(rel: &Path) -> Option<OsString> {
    match rel.components().next() {
        Some(Component::Normal(first)) => Some(first.to_os_string()),
        _ => None,
    }
}

struct PreparedDrives {
    canonical_ids: Vec<String>,
    input_order: Vec<String>,
    lane_to_canon: Vec<usize>,
}

fn prepare_drives(drives: &[DriveSpec]) -> Result<PreparedDrives, PickTwoError> {
    if drives.is_empty() {
        return Err(PickTwoError::InvalidInput(
            "at least one candidate drive is required".to_owned(),
        ));
    }
    if drives.len() > MAX_HISTOGRAM_DRIVES {
        return Err(PickTwoError::InvalidInput(format!(
            "dense mask histogram supports at most {MAX_HISTOGRAM_DRIVES} drives (got {})",
            drives.len()
        )));
    }
    let input_order: Vec<String> = drives.iter().map(|d| d.id.clone()).collect();
    let mut canonical_ids = input_order.clone();
    canonical_ids.sort();
    for pair in canonical_ids.windows(2) {
        if pair[0] == pair[1] {
            return Err(PickTwoError::InvalidInput(format!(
                "duplicate drive ID '{}'",
                pair[0]
            )));
        }
    }
    let lane_to_canon: Vec<usize> = input_order
        .iter()
        .map(|id| {
            canonical_ids
                .iter()
                .position(|c| c == id)
                .expect("canonical id")
        })
        .collect();
    Ok(PreparedDrives {
        canonical_ids,
        input_order,
        lane_to_canon,
    })
}

fn verify_all_lanes_completed<P: ObservationPolicy, S, A>(
    walker: &Walker<P, S, A>,
    input_order: &[String],
    spool: Option<&mut SpoolSession>,
) -> Result<(), PickTwoError> {
    for (lane, outcome) in walker.outcomes().iter().enumerate() {
        if !matches!(outcome, LaneOutcome::Completed) {
            if let Some(sp) = spool {
                sp.discard_in_place();
            }
            return Err(PickTwoError::LaneFailed {
                lane,
                drive_id: input_order[lane].clone(),
                detail: format!("required lane did not complete cleanly: {outcome:?}"),
            });
        }
    }
    Ok(())
}

fn build_metrics<P: ObservationPolicy, S, A>(
    walker: &Walker<P, S, A>,
    input_order: &[String],
    comparison_bytes: u64,
    admitted_lane_entries: usize,
    retained_names: usize,
    spooled_witness_rows: usize,
) -> SurveyMetrics {
    let wm = walker.metrics();
    let obs = &wm.observation;
    let mut target_listings_by_drive = BTreeMap::new();
    for (lane_idx, drive_id) in input_order.iter().enumerate() {
        let count = obs.lanes.get(lane_idx).map_or(0, |l| l.target_listings);
        target_listings_by_drive.insert(drive_id.clone(), count);
    }
    SurveyMetrics {
        donor_listings: obs.donor_listings,
        donor_paired_listings: obs.donor_paired_listings,
        donor_opaque_listings: obs.donor_opaque_listings,
        target_listings: obs.target_listings,
        target_listings_by_drive,
        donor_metadata_acquisitions: obs.donor_metadata_acquisitions,
        target_metadata_acquisitions: obs.target_metadata_acquisitions,
        comparisons_evaluated: obs.comparisons_evaluated,
        comparison_bytes,
        admitted_lane_entries,
        groups_presented: wm.groups_presented,
        retained_names,
        spooled_witness_rows,
    }
}

struct SpoolSession {
    final_path: PathBuf,
    tmp_path: PathBuf,
    writer: Option<BufWriter<File>>,
    rows: usize,
    published: bool,
}

impl SpoolSession {
    fn begin(save: Save<'_>, canonical_ids: &[String]) -> Result<Option<Self>, PickTwoError> {
        let Save::Witnesses(path) = save else {
            return Ok(None);
        };
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| PickTwoError::Io {
                operation: "create witness spool directory",
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let tmp_path = temp_spool_path(path);
        let file = File::create(&tmp_path).map_err(|source| PickTwoError::Io {
            operation: "create tentative witness spool",
            path: tmp_path.clone(),
            source,
        })?;
        let mut writer = BufWriter::new(file);
        writeln!(writer, "# format: diff-dirs-pick-two-witness-v1")
            .and_then(|()| {
                writeln!(writer, "# drives: {}", canonical_ids.join(","))?;
                writeln!(writer, "# predicate: exact_bytes")?;
                writeln!(writer, "# project_rule: top_level_dir")
            })
            .map_err(|source| PickTwoError::Io {
                operation: "write witness spool header",
                path: tmp_path.clone(),
                source,
            })?;
        Ok(Some(Self {
            final_path: path.to_path_buf(),
            tmp_path,
            writer: Some(writer),
            rows: 0,
            published: false,
        }))
    }

    fn write_row(
        &mut self,
        project: &OsStr,
        rel: &Path,
        bytes: u64,
        definite_mask: u32,
        possible_mask: u32,
    ) -> Result<(), PickTwoError> {
        let writer = self.writer.as_mut().expect("active spool writer");
        write_spool_row(writer, project, rel, bytes, definite_mask, possible_mask).map_err(
            |source| PickTwoError::Io {
                operation: "write witness spool row",
                path: self.tmp_path.clone(),
                source,
            },
        )?;
        self.rows += 1;
        Ok(())
    }

    fn publish(mut self) -> Result<usize, PickTwoError> {
        if let Some(mut writer) = self.writer.take() {
            writer.flush().map_err(|source| PickTwoError::Io {
                operation: "flush witness spool",
                path: self.tmp_path.clone(),
                source,
            })?;
        }
        fs::rename(&self.tmp_path, &self.final_path).map_err(|source| PickTwoError::Io {
            operation: "publish witness spool",
            path: self.final_path.clone(),
            source,
        })?;
        self.published = true;
        Ok(self.rows)
    }

    fn discard(mut self) {
        self.discard_in_place();
    }

    fn discard_in_place(&mut self) {
        self.writer = None;
        let _ = fs::remove_file(&self.tmp_path);
        self.published = true;
    }
}

impl Drop for SpoolSession {
    fn drop(&mut self) {
        if !self.published {
            self.discard_in_place();
        }
    }
}

fn temp_spool_path(final_path: &Path) -> PathBuf {
    let mut name = final_path
        .file_name()
        .unwrap_or_else(|| OsStr::new("witness"))
        .to_os_string();
    name.push(format!(".tmp.{}", std::process::id()));
    final_path.with_file_name(name)
}

fn write_spool_row(
    writer: &mut BufWriter<File>,
    project: &OsStr,
    rel: &Path,
    bytes: u64,
    definite_mask: u32,
    possible_mask: u32,
) -> std::io::Result<()> {
    writeln!(
        writer,
        "{}\t{}\t{}\t{}\t{}",
        encode_os_hex(project),
        encode_os_hex(rel.as_os_str()),
        bytes,
        definite_mask,
        possible_mask
    )
}

struct SpoolRow {
    project: OsString,
    rel: PathBuf,
    bytes: u64,
    definite_mask: u32,
    possible_mask: u32,
}

fn parse_spool_row(line: &str, line_no: usize) -> Result<SpoolRow, PickTwoError> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() != 5 {
        return Err(PickTwoError::CorruptSpool(format!(
            "line {line_no}: expected 5 fields, got {}",
            parts.len()
        )));
    }
    let project = decode_os_hex(parts[0])
        .map_err(|e| PickTwoError::CorruptSpool(format!("line {line_no} project: {e}")))?;
    let rel = PathBuf::from(
        decode_os_hex(parts[1])
            .map_err(|e| PickTwoError::CorruptSpool(format!("line {line_no} rel: {e}")))?,
    );
    let bytes = parts[2]
        .parse::<u64>()
        .map_err(|e| PickTwoError::CorruptSpool(format!("line {line_no} bytes: {e}")))?;
    let definite_mask = parts[3]
        .parse::<u32>()
        .map_err(|e| PickTwoError::CorruptSpool(format!("line {line_no} definite_mask: {e}")))?;
    let possible_mask = parts[4]
        .parse::<u32>()
        .map_err(|e| PickTwoError::CorruptSpool(format!("line {line_no} possible_mask: {e}")))?;
    Ok(SpoolRow {
        project,
        rel,
        bytes,
        definite_mask,
        possible_mask,
    })
}
