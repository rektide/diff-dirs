//! Borrowed receiver readout over a returned [`StreamSyncReport`].
//!
//! Implements the 1.0 readout contract from `design/roadmap/explain1.gpt63ax.md`
//! purely as a consumer view over existing `diff-dirs` public report types:
//! - One cohort donor line from `report.metrics.observation` (charged once for the batch).
//! - One borrowed row per bound lane, pairing caller identity and [`LaneMode`] with
//!   `report.lanes` and `report.metrics.observation.lanes[lane.lane]`.
//! - Cold-path [`project_lane_failure_receipt`] conversion only on failed lanes.
//! - Zero extra walks, zero forced `collect_observed_summary`, zero `report_snapshot()` polling.

use std::fmt;
use std::path::Path;

use diff_dirs_transfer_sync::{
    FailureDisposition, FailureSide, IssueReceipt, LaneFailureReceipt, LaneMode, Progress,
    ReadOnlyCounts, StreamLaneReport, StreamSyncReport, project_lane_failure_receipt,
};
use diff_dirs_tree_compare::{Coverage, LaneOutcome, ScanState, Summary, WalkerError};
use diff_dirs_tree_inspect::observation::{LaneCountersSnapshot, ObservationCountersSnapshot};

/// Caller-supplied binding metadata for one lane in a [`StreamSyncReport`].
#[derive(Clone, Copy, Debug)]
pub struct LaneBinding<'a> {
    pub name: &'a str,
    pub mode: &'a LaneMode,
    pub target_root: &'a Path,
}

/// Top-level result wrapper distinguishing a bind/run error without a report
/// from a borrowed cohort readout over a returned [`StreamSyncReport`].
#[derive(Clone, Debug)]
pub enum SyncReadout<'a> {
    Report(CohortReadout<'a>),
    RunError(&'a WalkerError),
}

impl<'a> SyncReadout<'a> {
    pub fn from_result(
        source_root: &'a Path,
        bindings: &'a [LaneBinding<'a>],
        result: &'a Result<StreamSyncReport, WalkerError>,
    ) -> Self {
        match result {
            Ok(report) => Self::Report(CohortReadout::from_report(source_root, bindings, report)),
            Err(err) => Self::RunError(err),
        }
    }
}

impl fmt::Display for SyncReadout<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Report(cohort) => cohort.fmt(f),
            Self::RunError(err) => write!(f, "sync error (no report returned): {err}"),
        }
    }
}

/// Cohort-wide donor observation counters, charged once for the entire batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DonorReadout {
    pub listings: u64,
    pub paired_listings: u64,
    pub opaque_listings: u64,
    pub metadata_acquisitions: u64,
    pub link_acquisitions: u64,
    pub xattr_acquisitions: u64,
}

impl DonorReadout {
    pub fn from_observation(obs: &ObservationCountersSnapshot) -> Self {
        Self {
            listings: obs.donor_listings,
            paired_listings: obs.donor_paired_listings,
            opaque_listings: obs.donor_opaque_listings,
            metadata_acquisitions: obs.donor_metadata_acquisitions,
            link_acquisitions: obs.donor_link_acquisitions,
            xattr_acquisitions: obs.donor_xattr_acquisitions,
        }
    }
}

/// Control-plane terminal or provisional state derived strictly from [`LaneOutcome`],
/// kept separate from `accounting.policy.satisfied`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlState {
    /// Live `Active` snapshot — provisional, never terminal.
    ActiveProvisional,
    PrunedAtRoot,
    Completed,
    /// Failed because the lane was aborted (`LaneError::is_abort() == true`).
    Aborted,
    /// Failed with a non-abort primary error (`LaneError::is_abort() == false`).
    Failed,
}

impl ControlState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ActiveProvisional => "active(provisional)",
            Self::PrunedAtRoot => "pruned_at_root",
            Self::Completed => "completed",
            Self::Aborted => "aborted",
            Self::Failed => "failed",
        }
    }
}

/// Independent reasons why an observed [`Summary`] is not complete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IncompleteSummaryReasons {
    pub non_complete_state: Option<ScanState>,
    pub scoped: bool,
    pub excluded: u64,
    pub pruned: usize,
    pub stopped_paired: u64,
    pub not_assessed: u64,
    pub unsupported: u64,
    pub unresolved: u64,
}

impl IncompleteSummaryReasons {
    pub fn from_summary(summary: &Summary) -> Self {
        Self {
            non_complete_state: (summary.state != ScanState::Complete).then_some(summary.state),
            scoped: summary.scoped,
            excluded: summary.excluded,
            pruned: summary.pruned.len(),
            stopped_paired: summary.stopped_paired,
            not_assessed: summary.not_assessed,
            unsupported: summary.unsupported,
            unresolved: summary.unresolved,
        }
    }

    pub const fn any(&self) -> bool {
        self.non_complete_state.is_some()
            || self.scoped
            || self.excluded > 0
            || self.pruned > 0
            || self.stopped_paired > 0
            || self.not_assessed > 0
            || self.unsupported > 0
            || self.unresolved > 0
    }
}

/// Pre-application comparison readout derived from `lane.observed` (`Option<Summary>`).
///
/// Only `is_clean == true` supports claiming "clean under this recipe", and only before
/// application. When `lane.observed` is absent, stays strictly [`Self::Unavailable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComparisonSummaryReadout<'a> {
    Unavailable,
    Available {
        summary: &'a Summary,
        has_differences: bool,
        is_complete: bool,
        is_clean: bool,
        incomplete_reasons: IncompleteSummaryReasons,
    },
}

impl<'a> ComparisonSummaryReadout<'a> {
    pub fn from_optional_summary(summary: Option<&'a Summary>) -> Self {
        match summary {
            None => Self::Unavailable,
            Some(summary) => Self::Available {
                summary,
                has_differences: summary.has_differences(),
                is_complete: summary.is_complete(),
                is_clean: summary.is_clean(),
                incomplete_reasons: IncompleteSummaryReasons::from_summary(summary),
            },
        }
    }
}

/// Coverage status reported by `lane.last_coverage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverageKind {
    Complete,
    /// Partial coverage, preserved even when `pruned_children == 0`.
    Partial { pruned_children: usize },
    /// No `Step::Finish` completed on this lane.
    NoneRecorded,
}

/// Coverage and boundary/abandonment accounting kept as independent facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoverageReadout {
    pub kind: CoverageKind,
    /// True on failed lanes that still carry an earlier directory's `last_coverage`.
    pub may_reflect_earlier_finish: bool,
    /// Known intentional policy exclusions (`accounting.policy.excluded`).
    pub excluded_boundaries: u64,
    /// Caller-abandoned required child obligations (`accounting.caller_pruned_children`).
    pub abandoned_obligations: usize,
}

/// Choices made on this lane: writer namespace plans vs reader observation tallies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceReadout<'a> {
    Writer {
        planned: u64,
        lazy_ancestors_materialized: usize,
        policy_retained: u64,
        policy_deviated: u64,
    },
    Reader {
        counts: &'a ReadOnlyCounts,
    },
}

/// Visible filesystem effects credited to a writer lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleEffectsReadout<'a> {
    pub visible_completed: usize,
    pub progress: &'a Progress,
    pub retained_permissions_set: u64,
    pub xattrs_conformed: u64,
    pub published_roots: usize,
    pub unpublished_aborted: usize,
    /// True ONLY for a satisfied, non-provisional, measured zero across all visible effects
    /// (progress kinds, retained permission updates, and xattr conformance).
    pub no_reported_effects: bool,
}

impl VisibleEffectsReadout<'_> {
    pub const fn has_any_visible_effect(&self) -> bool {
        let p = self.progress;
        self.visible_completed > 0
            || p.files_reflinked > 0
            || p.files_copied > 0
            || p.symlinks_created > 0
            || p.directories_created > 0
            || p.files_removed > 0
            || p.symlinks_removed > 0
            || p.directories_removed > 0
            || p.directory_permissions_set > 0
            || self.retained_permissions_set > 0
            || self.xattrs_conformed > 0
    }
}

/// Cold-path failure and survival readout for a failed or aborted lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureReadout {
    pub is_abort: bool,
    pub published_roots: usize,
    pub unpublished_aborted: usize,
    pub receipt: LaneFailureReceipt,
}

/// Borrowed per-lane readout answering all six questions from the 1.0 contract.
#[derive(Clone, Debug)]
pub struct LaneReadout<'a> {
    pub lane: usize,
    pub name: &'a str,
    pub is_writer: bool,
    pub target_root: &'a Path,
    pub control: ControlState,
    pub is_provisional: bool,
    pub policy_satisfied: bool,
    pub caller_pruned_children: usize,
    pub comparison_summary: ComparisonSummaryReadout<'a>,
    pub coverage: CoverageReadout,
    pub choice: ChoiceReadout<'a>,
    pub visible: Option<VisibleEffectsReadout<'a>>,
    pub failure: Option<FailureReadout>,
    pub target_observation: LaneCountersSnapshot,
}

impl<'a> LaneReadout<'a> {
    pub fn from_lane_report(
        source_root: &'a Path,
        binding: &'a LaneBinding<'a>,
        lane: &'a StreamLaneReport,
        obs: &'a ObservationCountersSnapshot,
    ) -> Self {
        let is_writer = matches!(binding.mode, LaneMode::Writer(_));
        let (control, is_provisional) = match &lane.outcome {
            LaneOutcome::Active => (ControlState::ActiveProvisional, true),
            LaneOutcome::PrunedAtRoot => (ControlState::PrunedAtRoot, false),
            LaneOutcome::Completed => (ControlState::Completed, false),
            LaneOutcome::Failed { primary, .. } => {
                if primary.is_abort() {
                    (ControlState::Aborted, false)
                } else {
                    (ControlState::Failed, false)
                }
            }
        };

        let policy_satisfied = lane.accounting.policy.satisfied;
        let caller_pruned_children = lane.accounting.caller_pruned_children;
        let comparison_summary =
            ComparisonSummaryReadout::from_optional_summary(lane.observed.as_ref());

        let coverage_kind = match lane.last_coverage {
            Some(Coverage::Complete) => CoverageKind::Complete,
            Some(Coverage::Partial { pruned_children }) => {
                CoverageKind::Partial { pruned_children }
            }
            None => CoverageKind::NoneRecorded,
        };
        let may_reflect_earlier_finish =
            matches!(lane.outcome, LaneOutcome::Failed { .. }) && lane.last_coverage.is_some();

        let coverage = CoverageReadout {
            kind: coverage_kind,
            may_reflect_earlier_finish,
            excluded_boundaries: lane.accounting.policy.excluded,
            abandoned_obligations: caller_pruned_children,
        };

        let choice = if is_writer {
            ChoiceReadout::Writer {
                planned: lane.accounting.planned,
                lazy_ancestors_materialized: lane.accounting.lazy_ancestors_materialized,
                policy_retained: lane.accounting.policy.retained,
                policy_deviated: lane.accounting.policy.deviated,
            }
        } else {
            ChoiceReadout::Reader {
                counts: &lane.read_only_counts,
            }
        };

        let visible = if is_writer {
            let mut view = VisibleEffectsReadout {
                visible_completed: lane.accounting.visible_completed,
                progress: &lane.accounting.progress,
                retained_permissions_set: lane.accounting.retained_permissions_set,
                xattrs_conformed: lane.accounting.xattrs_conformed,
                published_roots: lane.accounting.published_roots,
                unpublished_aborted: lane.accounting.unpublished_aborted,
                no_reported_effects: false,
            };
            view.no_reported_effects =
                policy_satisfied && !is_provisional && !view.has_any_visible_effect();
            Some(view)
        } else {
            None
        };

        let failure = match &lane.outcome {
            LaneOutcome::Failed { primary, .. } => {
                let receipt = project_lane_failure_receipt(lane, source_root, binding.target_root)
                    .expect("failed lane always projects a LaneFailureReceipt");
                Some(FailureReadout {
                    is_abort: primary.is_abort(),
                    published_roots: lane.accounting.published_roots,
                    unpublished_aborted: lane.accounting.unpublished_aborted,
                    receipt,
                })
            }
            LaneOutcome::Active | LaneOutcome::PrunedAtRoot | LaneOutcome::Completed => None,
        };

        let target_observation = obs.lanes.get(lane.lane).copied().unwrap_or_default();

        Self {
            lane: lane.lane,
            name: binding.name,
            is_writer,
            target_root: binding.target_root,
            control,
            is_provisional,
            policy_satisfied,
            caller_pruned_children,
            comparison_summary,
            coverage,
            choice,
            visible,
            failure,
            target_observation,
        }
    }
}

/// Complete borrowed cohort readout over one returned [`StreamSyncReport`].
#[derive(Clone, Debug)]
pub struct CohortReadout<'a> {
    pub donor: DonorReadout,
    pub lanes: Vec<LaneReadout<'a>>,
}

impl<'a> CohortReadout<'a> {
    pub fn from_report(
        source_root: &'a Path,
        bindings: &'a [LaneBinding<'a>],
        report: &'a StreamSyncReport,
    ) -> Self {
        assert_eq!(
            bindings.len(),
            report.lanes.len(),
            "caller lane bindings must match StreamSyncReport lane count"
        );
        let donor = DonorReadout::from_observation(&report.metrics.observation);
        let lanes = report
            .lanes
            .iter()
            .map(|lane| {
                let binding = &bindings[lane.lane];
                LaneReadout::from_lane_report(
                    source_root,
                    binding,
                    lane,
                    &report.metrics.observation,
                )
            })
            .collect();
        Self { donor, lanes }
    }
}

fn format_side(side: Option<FailureSide>) -> &'static str {
    match side {
        Some(s) => s.as_str(),
        None => "unknown",
    }
}

fn format_disposition(disposition: Option<FailureDisposition>) -> &'static str {
    match disposition {
        Some(d) => d.as_str(),
        None => "unknown",
    }
}

fn format_scan_state(state: ScanState) -> &'static str {
    match state {
        ScanState::Incomplete => "incomplete",
        ScanState::Complete => "complete",
        ScanState::Failed => "failed",
    }
}

fn format_visible_effects(v: &VisibleEffectsReadout<'_>) -> String {
    if v.no_reported_effects {
        return "no reported effects".to_owned();
    }
    let p = v.progress;
    let mut parts = Vec::new();
    if p.files_reflinked > 0 {
        let noun = if p.files_reflinked == 1 {
            "reflink"
        } else {
            "reflinks"
        };
        parts.push(format!(
            "{} {noun} [{} logical B]",
            p.files_reflinked, p.bytes_reflinked
        ));
    }
    if p.files_copied > 0 {
        let noun = if p.files_copied == 1 {
            "copy"
        } else {
            "copies"
        };
        parts.push(format!(
            "{} {noun} [{} logical B]",
            p.files_copied, p.bytes_copied
        ));
    }
    if p.symlinks_created > 0 {
        let noun = if p.symlinks_created == 1 {
            "symlink"
        } else {
            "symlinks"
        };
        parts.push(format!("{} {noun} created", p.symlinks_created));
    }
    if p.directories_created > 0 {
        let noun = if p.directories_created == 1 {
            "dir"
        } else {
            "dirs"
        };
        parts.push(format!("{} {noun} created", p.directories_created));
    }
    if p.files_removed > 0 {
        let noun = if p.files_removed == 1 {
            "file"
        } else {
            "files"
        };
        parts.push(format!("{} {noun} removed", p.files_removed));
    }
    if p.symlinks_removed > 0 {
        let noun = if p.symlinks_removed == 1 {
            "symlink"
        } else {
            "symlinks"
        };
        parts.push(format!("{} {noun} removed", p.symlinks_removed));
    }
    if p.directories_removed > 0 {
        let noun = if p.directories_removed == 1 {
            "dir"
        } else {
            "dirs"
        };
        parts.push(format!("{} {noun} removed", p.directories_removed));
    }
    if p.directory_permissions_set > 0 {
        let noun = if p.directory_permissions_set == 1 {
            "dir chmod"
        } else {
            "dir chmods"
        };
        parts.push(format!("{} {noun}", p.directory_permissions_set));
    }
    if v.retained_permissions_set > 0 {
        let noun = if v.retained_permissions_set == 1 {
            "retained chmod"
        } else {
            "retained chmods"
        };
        parts.push(format!("{} {noun}", v.retained_permissions_set));
    }
    if v.xattrs_conformed > 0 {
        let noun = if v.xattrs_conformed == 1 {
            "xattr"
        } else {
            "xattrs"
        };
        parts.push(format!("{} {noun} conformed", v.xattrs_conformed));
    }
    if parts.is_empty() {
        if v.visible_completed > 0 {
            format!("{} visible op(s)", v.visible_completed)
        } else {
            "none credited".to_owned()
        }
    } else {
        parts.join(", ")
    }
}

fn format_issue_receipt(prefix: &str, issue: &IssueReceipt, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(
        f,
        "  {prefix}: stage={}  category={}  side={}  disposition={}  relative={:?}  path={:?}",
        issue.stage,
        issue.category,
        format_side(issue.side),
        format_disposition(issue.disposition),
        issue.relative,
        issue.path,
    )?;
    if let Some(code) = issue.raw_os_error {
        write!(f, "  raw_os_error={code}")?;
    }
    writeln!(f, "  message={}", issue.message)
}

impl fmt::Display for LaneReadout<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let role = if self.is_writer { "writer" } else { "reader" };
        writeln!(
            f,
            "lane {} ({}, {}, target={:?}):",
            self.lane, self.name, role, self.target_root
        )?;

        let policy_str = if self.policy_satisfied {
            "satisfied"
        } else {
            "unsatisfied"
        };
        let earlier_suffix = if self.coverage.may_reflect_earlier_finish {
            ",earlier_finish_only"
        } else {
            ""
        };
        let coverage_str = match self.coverage.kind {
            CoverageKind::Complete => {
                if self.coverage.may_reflect_earlier_finish {
                    "complete(earlier_finish_only)".to_owned()
                } else {
                    "complete".to_owned()
                }
            }
            CoverageKind::Partial { pruned_children } => {
                format!("partial(pruned_children={pruned_children}{earlier_suffix})")
            }
            CoverageKind::NoneRecorded => "none".to_owned(),
        };
        let summary_str = match self.comparison_summary {
            ComparisonSummaryReadout::Unavailable => "unavailable".to_owned(),
            ComparisonSummaryReadout::Available {
                summary,
                has_differences,
                is_complete,
                is_clean,
                ..
            } => {
                if is_clean {
                    format!(
                        "clean_under_this_recipe(has_differences=false,complete=true,examined_dirs={})",
                        summary.examined_directories
                    )
                } else {
                    format!(
                        "assessed(has_differences={has_differences},complete={is_complete},examined_dirs={})",
                        summary.examined_directories
                    )
                }
            }
        };

        writeln!(
            f,
            "  control={}  provisional={}  policy={}  coverage={}  comparison_summary={}",
            self.control.as_str(),
            self.is_provisional,
            policy_str,
            coverage_str,
            summary_str
        )?;

        // Independent reasons line: coverage exclusions, caller abandonment, zero-pruned partiality,
        // and all independent Summary non-complete reasons.
        let mut reasons = Vec::new();
        if self.coverage.excluded_boundaries > 0 {
            reasons.push(format!(
                "excluded_boundaries={}",
                self.coverage.excluded_boundaries
            ));
        }
        if self.coverage.abandoned_obligations > 0 || self.caller_pruned_children > 0 {
            reasons.push(format!(
                "abandoned_obligations={}",
                self.coverage.abandoned_obligations
            ));
        }
        if matches!(
            self.coverage.kind,
            CoverageKind::Partial { pruned_children: 0 }
        ) {
            reasons.push("partial_with_zero_pruned_children=true".to_owned());
        }
        if let ComparisonSummaryReadout::Available {
            incomplete_reasons, ..
        } = self.comparison_summary
            && incomplete_reasons.any()
        {
            if let Some(st) = incomplete_reasons.non_complete_state {
                reasons.push(format!("summary_scan_state={}", format_scan_state(st)));
            }
            if incomplete_reasons.scoped {
                reasons.push("summary_scoped=true".to_owned());
            }
            if incomplete_reasons.excluded > 0 {
                reasons.push(format!("summary_excluded={}", incomplete_reasons.excluded));
            }
            if incomplete_reasons.pruned > 0 {
                reasons.push(format!("summary_pruned={}", incomplete_reasons.pruned));
            }
            if incomplete_reasons.stopped_paired > 0 {
                reasons.push(format!(
                    "summary_stopped_paired={}",
                    incomplete_reasons.stopped_paired
                ));
            }
            if incomplete_reasons.not_assessed > 0 {
                reasons.push(format!(
                    "summary_not_assessed={}",
                    incomplete_reasons.not_assessed
                ));
            }
            if incomplete_reasons.unsupported > 0 {
                reasons.push(format!(
                    "summary_unsupported={}",
                    incomplete_reasons.unsupported
                ));
            }
            if incomplete_reasons.unresolved > 0 {
                reasons.push(format!(
                    "summary_unresolved={}",
                    incomplete_reasons.unresolved
                ));
            }
        }
        if !reasons.is_empty() {
            writeln!(f, "  reasons: {}", reasons.join("  "))?;
        }

        match self.choice {
            ChoiceReadout::Writer {
                planned,
                lazy_ancestors_materialized,
                policy_retained,
                policy_deviated,
            } => {
                let v = self
                    .visible
                    .as_ref()
                    .expect("writer lane always has VisibleEffectsReadout");
                let effects_desc = format_visible_effects(v);
                write!(
                    f,
                    "  writer: planned={planned}  visible={} ({effects_desc})  retained_permissions_set={}  xattrs_conformed={}",
                    v.visible_completed, v.retained_permissions_set, v.xattrs_conformed,
                )?;
                if lazy_ancestors_materialized > 0 {
                    write!(f, "  lazy_routes={lazy_ancestors_materialized}")?;
                }
                if policy_retained > 0 {
                    write!(f, "  policy_retained={policy_retained}")?;
                }
                if policy_deviated > 0 {
                    write!(f, "  policy_deviated={policy_deviated}")?;
                }
                if self.failure.is_none() && (v.published_roots > 0 || v.unpublished_aborted > 0) {
                    write!(
                        f,
                        "  published_roots={}  unpublished_aborted={}",
                        v.published_roots, v.unpublished_aborted
                    )?;
                }
                writeln!(f)?;
            }
            ChoiceReadout::Reader { counts } => {
                writeln!(
                    f,
                    "  reader (no install obligation): dirs_finished={}  entries_observed={}  equal={}  different={}  source_only={}  target_only={}",
                    counts.dirs_finished,
                    counts.entries_observed,
                    counts.equal,
                    counts.different,
                    counts.source_only,
                    counts.target_only,
                )?;
            }
        }

        if let Some(fail) = &self.failure {
            writeln!(
                f,
                "  survival: abort={}  published_roots={}  unpublished_aborted={}  receipt_planned={}  receipt_visible={}  receipt_retained_permissions_set={}  receipt_xattrs_conformed={}",
                fail.is_abort,
                fail.published_roots,
                fail.unpublished_aborted,
                fail.receipt.planned,
                fail.receipt.visible_completed,
                fail.receipt.retained_permissions_set,
                fail.receipt.xattrs_conformed,
            )?;
            format_issue_receipt("failure", &fail.receipt.primary, f)?;
            for (idx, sec) in fail.receipt.secondary.iter().enumerate() {
                format_issue_receipt(&format!("secondary[{idx}]"), sec, f)?;
            }
        }

        let t = self.target_observation;
        writeln!(
            f,
            "  target: listings={}  metadata={}  links={}  xattrs={}  comparisons={}",
            t.target_listings,
            t.target_metadata_acquisitions,
            t.target_link_acquisitions,
            t.target_xattr_acquisitions,
            t.comparisons_evaluated,
        )
    }
}

impl fmt::Display for CohortReadout<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "cohort donor (once for batch): listings={} (paired={}, opaque={})  metadata={}  links={}  xattrs={}",
            self.donor.listings,
            self.donor.paired_listings,
            self.donor.opaque_listings,
            self.donor.metadata_acquisitions,
            self.donor.link_acquisitions,
            self.donor.xattr_acquisitions,
        )?;
        for lane in &self.lanes {
            lane.fmt(f)?;
        }
        Ok(())
    }
}
