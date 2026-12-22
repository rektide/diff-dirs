//! Public convenience facades (`mirror`, `mirror_checked`, `mirror_in_pool`,
//! `mirror_checked_in_pool`, `update`, `clear`, `clear_with_policy`) wired
//! directly onto [`SyncStream`] and the unified [`Walker`](diff_dirs_tree_compare::Walker).

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_compare::{LaneOutcome, WalkerError};
use diff_dirs_tree_inspect::observation::{
    Available, EarlyHints, EntryView, NameAdmission, ObservationPolicy, ObserveAll, PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput,
    SidePresence, Sides, SourceObservation,
};
use diff_dirs_tree_inspect::{
    Check, Comparison, ComparisonRecipe, Demand, Entry, Error as InspectError, Kind, NoScope, Purpose, Scope, Side, SideDemands, Visit,
};

use crate::model::{EffectFailureCause, Issue, Policy};
use crate::stream::{
    EffectError, EffectErrorKind, EffectPolicy, FailureDisposition, FailureSide, MirrorEffectPolicy, ScopeOptions, SelectionBuilder, StreamLaneSpec,
    StreamSyncReport, SyncStream, SyncStreamConfig,
};
use crate::{CopyPolicy, Failure, Report};

fn donor_root_mode(path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::symlink_metadata(path).map(|m| m.permissions().mode() & 0o7777).unwrap_or(0o755)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        0o755
    }
}

fn check_entry<C: Check>(
    checker: &C,
    root: &Path,
    rel: &Path,
    side: Side,
    purpose: Purpose,
    metadata: &fs::Metadata,
    link_target: Option<&Path>,
) -> Result<(), String> {
    if !C::ENABLED {
        return Ok(());
    }
    let path = if rel.as_os_str().is_empty() { root.to_path_buf() } else { root.join(rel) };
    let name = path.file_name().unwrap_or(path.as_os_str());
    checker
        .check(Entry {
            root,
            path: &path,
            name,
            side,
            purpose,
            metadata,
            link_target,
        })
        .map_err(|e| e.to_string())
}

/// Neutral [`ObservationPolicy`] enforcing [`Check`] on roots and [`Scope`] on names
/// for convenience facade operations (`mirror_checked`, `clear`).
struct FacadeObservePolicy<C, S> {
    checker: C,
    scope: S,
    recipe: ComparisonRecipe,
    clear_mode: bool,
}

impl<C: Check, S: Scope> ObservationPolicy for FacadeObservePolicy<C, S> {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError> {
        if self.clear_mode {
            if root.target_kind != Some(Kind::Directory) {
                return Err(PolicyError::new("clear target root is not a real directory"));
            }
            if C::ENABLED
                && let Some(meta) = root.target_metadata
            {
                check_entry(&self.checker, root.target_root, Path::new(""), Side::Target, Purpose::Remove, meta, None)
                    .map_err(PolicyError::new)?;
            }
            if S::ENABLED && self.scope.at(Path::new("")) == Visit::PreserveTree {
                return Ok(RootAdmission::Prune);
            }
            return Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            });
        }

        let sides = Sides {
            source: root.source_kind == Some(Kind::Directory),
            target: root.target_kind == Some(Kind::Directory),
        };
        if !sides.any() {
            return Ok(RootAdmission::Prune);
        }
        if C::ENABLED {
            if sides.source
                && let Some(meta) = root.source_metadata
            {
                check_entry(&self.checker, root.source_root, Path::new(""), Side::Original, Purpose::Copy, meta, None)
                    .map_err(PolicyError::new)?;
            }
            if sides.target
                && let Some(meta) = root.target_metadata
            {
                check_entry(&self.checker, root.target_root, Path::new(""), Side::Target, Purpose::Compare, meta, None)
                    .map_err(PolicyError::new)?;
            }
        }
        if S::ENABLED && self.scope.at(Path::new("")) == Visit::PreserveTree {
            return Ok(RootAdmission::Prune);
        }
        Ok(RootAdmission::Enter { context: (), sides })
    }

    fn names(&self, _ctx: &(), parent_rel: &Path, name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
        if !S::ENABLED {
            return NameAdmission::Observe;
        }
        let rel = if parent_rel.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            parent_rel.join(name)
        };
        match self.scope.at(&rel) {
            Visit::Reconcile => NameAdmission::Observe,
            Visit::PreserveTree => NameAdmission::Prune,
        }
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let src_kind = input.source_kind.observed().and_then(|a| a.present());
        let tgt_kind = input.target_kind.present();

        if S::ENABLED {
            let rel = if input.parent_rel.as_os_str().is_empty() {
                PathBuf::from(input.name)
            } else {
                input.parent_rel.join(input.name)
            };
            if self.scope.at(&rel) == Visit::PreserveTree {
                return Ok(ShapeDecision::omit());
            }
        }

        if self.clear_mode {
            let tgt_present = tgt_kind.is_some();
            let demands = SideDemands {
                source: Demand::NONE,
                target: Demand {
                    attributes: C::ENABLED && tgt_present,
                    literal_link: C::ENABLED && tgt_kind == Some(Kind::Symlink),
                    xattrs: None,
                },
            };
            let mut decision = ShapeDecision::compare(self.recipe, demands);
            if tgt_kind == Some(Kind::Directory) {
                decision = decision.with_descent(Sides::TARGET_ONLY, ());
            }
            return Ok(decision);
        }

        let src_present = src_kind.is_some();
        let tgt_present = tgt_kind.is_some();
        let demands = SideDemands {
            source: Demand {
                attributes: src_present,
                literal_link: C::ENABLED && src_kind == Some(Kind::Symlink),
                xattrs: None,
            },
            target: Demand {
                attributes: tgt_present,
                literal_link: C::ENABLED && tgt_kind == Some(Kind::Symlink),
                xattrs: None,
            },
        };
        let mut decision = ShapeDecision::compare(self.recipe, demands);
        if src_kind == Some(Kind::Directory) && tgt_kind == Some(Kind::Directory) {
            decision = decision.with_descent(Sides::BOTH, ());
        }
        Ok(decision)
    }

    fn fixed_recipe(&self) -> Option<ComparisonRecipe> {
        Some(self.recipe)
    }
}

/// [`EffectPolicy`] wrapper applying [`Check`] and [`Scope`] (`Visit::Descend`
/// container preservation) before delegating to [`MirrorEffectPolicy`].
struct FacadeEffectPolicy<C, S> {
    checker: C,
    scope: S,
    source_root: PathBuf,
    target_root: PathBuf,
    inner: MirrorEffectPolicy,
    clear_mode: bool,
}

impl<C: Check, S: Scope> EffectPolicy<()> for FacadeEffectPolicy<C, S> {
    fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
        let len = builder.len();

        // Phase 1: Validate every entry in this directory with `Check` BEFORE selecting mutations.
        if C::ENABLED {
            for slot in 0..len {
                let (rel, src_kind, tgt_kind) = {
                    let s = builder.entry_summary(slot);
                    let rel = builder.entry(slot).rel.to_path_buf();
                    (rel, s.source_kind.observed().and_then(|a| a.present()), s.target_kind.present())
                };

                if let Some(sk) = src_kind
                    && !self.clear_mode
                {
                    let meta = builder
                        .enrich_donor_attributes(slot)?
                        .ok_or_else(|| EffectError::refused("check_source", &rel, "missing source attributes").on_donor())?;
                    let link = if sk == Kind::Symlink {
                        Some(builder.enrich_donor_link(slot)?)
                    } else {
                        None
                    };
                    let purpose = if tgt_kind.is_some() { Purpose::Compare } else { Purpose::Copy };
                    check_entry(&self.checker, &self.source_root, &rel, Side::Original, purpose, &meta, link.as_deref())
                        .map_err(|msg| EffectError::refused("check_source", &rel, msg).on_donor())?;
                }

                if let Some(tk) = tgt_kind {
                    let meta = builder
                        .enrich_target_attributes(slot)?
                        .ok_or_else(|| EffectError::refused("check_target", &rel, "missing target attributes"))?;
                    let link = if tk == Kind::Symlink {
                        Some(builder.enrich_target_link(slot)?)
                    } else {
                        None
                    };
                    let purpose = if self.clear_mode || src_kind.is_none() {
                        Purpose::Remove
                    } else {
                        Purpose::Compare
                    };
                    check_entry(&self.checker, &self.target_root, &rel, Side::Target, purpose, &meta, link.as_deref())
                        .map_err(|msg| EffectError::refused("check_target", &rel, msg))?;
                }
            }
        }

        // Phase 2: In clear mode without scope, remove every target entry explicitly.
        if self.clear_mode && !S::ENABLED {
            for slot in 0..len {
                let tgt_kind = builder.entry_summary(slot).target_kind;
                match tgt_kind {
                    Available::Present(Kind::File | Kind::Symlink) => builder.remove_leaf(slot)?,
                    Available::Present(Kind::Directory) => builder.remove_dir(slot, ())?,
                    Available::Absent => builder.keep(slot)?,
                    _ => {
                        let rel = builder.entry(slot).rel.to_path_buf();
                        return Err(EffectError::unsupported("clear", rel, "unsupported target kind"));
                    }
                }
            }
            return Ok(());
        }

        // Phase 3: Without scope filtering, delegate straight to `MirrorEffectPolicy`.
        if !S::ENABLED {
            return self.inner.select(builder);
        }

        // Phase 4: Scope-aware selection (`Visit::PreserveTree` keeps untouched;
        // `Visit::Reconcile` uses full mirror/clear semantics).
        for slot in 0..len {
            let (rel, summary) = {
                let s = builder.entry_summary(slot);
                let rel = builder.entry(slot).rel.to_path_buf();
                (rel, s)
            };
            match self.scope.at(&rel) {
                Visit::PreserveTree => {
                    builder.keep(slot)?;
                }
                Visit::Reconcile => {
                    if self.clear_mode {
                        match summary.target_kind {
                            Available::Present(Kind::File | Kind::Symlink) => builder.remove_leaf(slot)?,
                            Available::Present(Kind::Directory) => builder.remove_dir(slot, ())?,
                            Available::Absent => builder.keep(slot)?,
                            _ => return Err(EffectError::unsupported("clear", rel, "unsupported target kind")),
                        }
                    } else {
                        select_mirror_slot(&self.inner, builder, slot, summary, &rel)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn check_collapse_descendant(
        &self,
        lane: usize,
        ctx: &(),
        logical_rel: &Path,
        entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        if S::ENABLED && self.scope.at(logical_rel) == Visit::PreserveTree {
            return Err(EffectError::refused(
                "collapse_preflight",
                logical_rel,
                "collapse blocked by preserved descendant outside scope",
            ));
        }
        if C::ENABLED
            && let Some(tgt) = entry.target
        {
            let meta = tgt.attributes.present().ok_or_else(|| {
                EffectError::refused(
                    "collapse_preflight",
                    logical_rel,
                    "missing target attributes for collapse descendant check",
                )
            })?;
            let link = if tgt.kind == Available::Present(Kind::Symlink) {
                Some(tgt.literal_link.present().ok_or_else(|| {
                    EffectError::refused(
                        "collapse_preflight",
                        logical_rel,
                        "missing target symlink literal for collapse descendant check",
                    )
                })?)
            } else {
                None
            };
            check_entry(
                &self.checker,
                &self.target_root,
                logical_rel,
                Side::Target,
                Purpose::Remove,
                meta,
                link,
            )
            .map_err(|msg| EffectError::refused("collapse_preflight", logical_rel, msg))?;
        }
        self.inner.check_collapse_descendant(lane, ctx, logical_rel, entry)
    }
}

fn select_mirror_slot(
    policy: &MirrorEffectPolicy,
    builder: &mut SelectionBuilder<'_, ()>,
    slot: usize,
    summary: diff_dirs_tree_inspect::observation::EntrySummary,
    rel: &Path,
) -> Result<(), EffectError> {
    if summary.omitted {
        return builder.keep(slot);
    }
    if matches!(summary.source_kind, SourceObservation::Observed(Available::Present(Kind::Other))) {
        return Err(EffectError::unsupported("select", rel, "unsupported source kind"));
    }
    if summary.target_kind == Available::Present(Kind::Other) {
        return Err(EffectError::unsupported("select", rel, "unsupported target kind"));
    }
    match summary.source_kind {
        SourceObservation::NotRequested => builder.keep(slot),
        SourceObservation::Observed(Available::Absent) => {
            if !policy.remove_target_only {
                builder.keep(slot)
            } else {
                match summary.target_kind {
                    Available::Present(Kind::File | Kind::Symlink) => builder.remove_leaf(slot),
                    Available::Present(Kind::Directory) => builder.remove_dir(slot, ()),
                    Available::Absent => builder.keep(slot),
                    _ => Err(EffectError::unsupported("select", rel, "unsupported target kind")),
                }
            }
        }
        SourceObservation::Observed(Available::Present(Kind::Directory)) => match summary.target_kind {
            Available::Present(Kind::Directory) => builder.keep_dir(slot, (), None),
            Available::Absent => builder.create_dir(slot, policy.create_mode, ()),
            Available::Present(Kind::File | Kind::Symlink) => builder.expand(slot, ()),
            _ => Err(EffectError::unsupported("select", rel, "unsupported target kind")),
        },
        SourceObservation::Observed(Available::Present(sk @ (Kind::File | Kind::Symlink))) => match summary.target_kind {
            Available::Absent => builder.create_leaf(slot),
            Available::Present(tk @ (Kind::File | Kind::Symlink)) => {
                if sk == tk && summary.comparison == Comparison::Equal {
                    builder.keep(slot)
                } else {
                    builder.replace_leaf(slot, policy.replace_mode)
                }
            }
            Available::Present(Kind::Directory) => builder.collapse(slot, ()),
            _ => Err(EffectError::unsupported("select", rel, "unsupported target kind")),
        },
        _ => Err(EffectError::unsupported("select", rel, "unsupported source kind")),
    }
}

fn walker_err_to_failure(operation: &'static str, path: &Path, err: WalkerError) -> Failure {
    match err {
        WalkerError::Observe(inspect_err) => Failure::checked(inspect_err),
        WalkerError::Policy(policy_err) => Failure::checked(InspectError::Refused {
            path: path.to_path_buf(),
            source: policy_err.0.into(),
        }),
        WalkerError::InvalidLane(_) => Failure::invalid(operation, path, "invalid lane index"),
    }
}

fn effect_err_to_issue(source_root: &Path, target_root: &Path, err: &EffectError) -> Issue {
    let base = match err.side {
        FailureSide::Donor => source_root,
        FailureSide::Target => target_root,
    };
    let path = if err.relative.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(&err.relative)
    };
    let raw_cause: Box<dyn std::error::Error + Send + Sync> = match &err.kind {
        EffectErrorKind::Io { kind, raw_os_error } => {
            if let Some(code) = raw_os_error {
                Box::new(io::Error::from_raw_os_error(*code))
            } else {
                Box::new(io::Error::new(*kind, err.message.clone()))
            }
        }
        EffectErrorKind::Refused => Box::new(InspectError::Refused {
            path: path.clone(),
            source: err.message.clone().into(),
        }),
        EffectErrorKind::Collision => Box::new(io::Error::new(io::ErrorKind::AlreadyExists, err.message.clone())),
        EffectErrorKind::Unsupported => Box::new(io::Error::new(io::ErrorKind::Unsupported, err.message.clone())),
        _ => Box::new(io::Error::other(err.message.clone())),
    };
    let cause: Box<dyn std::error::Error + Send + Sync> = if err.disposition == FailureDisposition::PreRetirement {
        raw_cause
    } else {
        Box::new(EffectFailureCause::new(err.disposition, raw_cause))
    };
    Issue {
        operation: err.stage,
        path,
        cause,
    }
}

fn single_lane_report(source_root: &Path, target_root: &Path, report: StreamSyncReport) -> Result<Report, Failure> {
    let lane = report
        .lanes
        .into_iter()
        .next()
        .ok_or_else(|| Failure::invalid("sync", target_root, "stream reported no lane"))?;
    match lane.outcome {
        LaneOutcome::Completed | LaneOutcome::PrunedAtRoot => Ok(Report {
            planned: lane.accounting.planned,
            completed: lane.accounting.progress,
            policy: lane.accounting.policy,
            observed: lane.observed,
        }),
        LaneOutcome::Active => Err(Failure::invalid("sync", target_root, "stream lane remained active")),
        LaneOutcome::Failed {
            primary,
            secondary_cleanup,
            ..
        } => {
            let mut secondary: Vec<Issue> = Vec::with_capacity(secondary_cleanup.len());
            let mut skip_prefix = 0usize;
            if let Some(eff) = &lane.primary_effect_error
                && !eff.secondary.is_empty()
                && secondary_cleanup.len() >= eff.secondary.len()
            {
                for sec in &eff.secondary {
                    secondary.push(effect_err_to_issue(source_root, target_root, sec));
                }
                skip_prefix = eff.secondary.len();
            }
            for e in secondary_cleanup.into_iter().skip(skip_prefix) {
                secondary.push(Issue {
                    operation: e.stage,
                    path: target_root.join(&e.relative),
                    cause: Box::new(io::Error::other(e.message)),
                });
            }
            let primary_issue = if let Some(eff) = &lane.primary_effect_error {
                Box::new(effect_err_to_issue(source_root, target_root, eff))
            } else if let Some(src) = primary.source {
                let err = match Arc::try_unwrap(src) {
                    Ok(e) => e,
                    Err(shared) => InspectError::Refused {
                        path: target_root.join(&primary.relative),
                        source: shared.to_string().into(),
                    },
                };
                Failure::checked(err).primary
            } else {
                Box::new(Issue {
                    operation: primary.stage,
                    path: target_root.join(&primary.relative),
                    cause: Box::new(InspectError::Refused {
                        path: target_root.join(&primary.relative),
                        source: primary.message.into(),
                    }),
                })
            };
            Err(Failure {
                planned: lane.accounting.planned,
                completed: lane.accounting.progress,
                policy: Box::new(Policy {
                    satisfied: false,
                    ..lane.accounting.policy
                }),
                observed: lane.observed.map(Box::new),
                primary: primary_issue,
                secondary: Box::new(secondary),
            })
        }
    }
}

/// Mirror `original` onto `target` using the unified streaming [`SyncStream`] engine.
pub fn mirror(original: impl AsRef<Path>, target: impl AsRef<Path>, policy: CopyPolicy) -> Result<Report, Failure> {
    mirror_impl(
        original.as_ref(),
        target.as_ref(),
        policy,
        #[cfg(feature = "phase-diagnostics")]
        None,
    )
}

/// Mirror `original` onto `target` with an explicit [`PhaseRunRecorder`] attached to
/// both observation and physical effect primitives.
#[cfg(feature = "phase-diagnostics")]
pub fn mirror_diagnosed(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    policy: CopyPolicy,
    recorder: &crate::PhaseRunRecorder,
) -> Result<Report, Failure> {
    mirror_impl(original.as_ref(), target.as_ref(), policy, Some(recorder.context()))
}

fn mirror_impl(
    original: &Path,
    target: &Path,
    policy: CopyPolicy,
    #[cfg(feature = "phase-diagnostics")] phases: Option<diff_dirs_tree_inspect::PhaseContext>,
) -> Result<Report, Failure> {
    let mut spec = StreamLaneSpec::writer(
        target,
        ScopeOptions {
            copy_policy: policy,
            ..ScopeOptions::default()
        },
    );
    spec.absent_root_mode = donor_root_mode(original);
    let config = SyncStreamConfig::default().with_collect_observed_summary(true);
    #[cfg(feature = "phase-diagnostics")]
    let config = match phases {
        Some(ctx) => config.with_phases(ctx),
        None => config,
    };
    let stream = SyncStream::bind(ObserveAll::paired_only(), MirrorEffectPolicy::default(), original, vec![spec], config)
        .map_err(|e| walker_err_to_failure("bind mirror", target, e))?;
    let report = stream
        .run_to_completion()
        .map_err(|e| walker_err_to_failure("run mirror", target, e))?;
    single_lane_report(original, target, report)
}

/// Mirror `original` onto `target` with a pre-effect [`Check`] guard on [`SyncStream`].
pub fn mirror_checked<C: Check>(original: impl AsRef<Path>, target: impl AsRef<Path>, policy: CopyPolicy, check: C) -> Result<Report, Failure> {
    mirror_checked_impl(
        original.as_ref(),
        target.as_ref(),
        policy,
        check,
        #[cfg(feature = "phase-diagnostics")]
        None,
    )
}

/// Checked mirror with an explicit [`PhaseRunRecorder`] attached to both observation and
/// physical effect primitives.
#[cfg(feature = "phase-diagnostics")]
pub fn mirror_checked_diagnosed<C: Check>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    policy: CopyPolicy,
    check: C,
    recorder: &crate::PhaseRunRecorder,
) -> Result<Report, Failure> {
    mirror_checked_impl(original.as_ref(), target.as_ref(), policy, check, Some(recorder.context()))
}

fn mirror_checked_impl<C: Check>(
    original: &Path,
    target: &Path,
    policy: CopyPolicy,
    check: C,
    #[cfg(feature = "phase-diagnostics")] phases: Option<diff_dirs_tree_inspect::PhaseContext>,
) -> Result<Report, Failure> {
    if !C::ENABLED {
        return mirror_impl(
            original,
            target,
            policy,
            #[cfg(feature = "phase-diagnostics")]
            phases,
        );
    }
    let mut spec = StreamLaneSpec::writer(
        target,
        ScopeOptions {
            copy_policy: policy,
            ..ScopeOptions::default()
        },
    );
    spec.absent_root_mode = donor_root_mode(original);
    let obs = FacadeObservePolicy {
        checker: check.borrowed(),
        scope: NoScope,
        recipe: ComparisonRecipe::stat_key(),
        clear_mode: false,
    };
    let eff = FacadeEffectPolicy {
        checker: check.borrowed(),
        scope: NoScope,
        source_root: original.to_path_buf(),
        target_root: target.to_path_buf(),
        inner: MirrorEffectPolicy::default(),
        clear_mode: false,
    };
    let config = SyncStreamConfig::default().with_collect_observed_summary(true);
    #[cfg(feature = "phase-diagnostics")]
    let config = match phases {
        Some(ctx) => config.with_phases(ctx),
        None => config,
    };
    let stream = SyncStream::bind(obs, eff, original, vec![spec], config)
        .map_err(|e| walker_err_to_failure("bind mirror_checked", target, e))?;
    let report = stream
        .run_to_completion()
        .map_err(|e| walker_err_to_failure("run mirror_checked", target, e))?;
    single_lane_report(original, target, report)
}

/// Update `target` from `original` without removing target-only entries (`SyncStream`).
pub fn update(original: impl AsRef<Path>, target: impl AsRef<Path>, policy: CopyPolicy) -> Result<Report, Failure> {
    let original = original.as_ref();
    let target = target.as_ref();
    let mut spec = StreamLaneSpec::writer(
        target,
        ScopeOptions {
            copy_policy: policy,
            ..ScopeOptions::default()
        },
    );
    spec.absent_root_mode = donor_root_mode(original);
    let stream = SyncStream::bind(
        ObserveAll::paired_only(),
        MirrorEffectPolicy::default().with_remove_target_only(false),
        original,
        vec![spec],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .map_err(|e| walker_err_to_failure("bind update", target, e))?;
    let report = stream
        .run_to_completion()
        .map_err(|e| walker_err_to_failure("run update", target, e))?;
    single_lane_report(original, target, report)
}

/// Mirror `original` onto `target` using a caller-owned Rayon pool on [`SyncStream`].
#[cfg(feature = "parallel")]
pub fn mirror_in_pool(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    policy: CopyPolicy,
    pool: &rayon::ThreadPool,
    limits: diff_dirs_tree_compare::ParallelLimits,
) -> Result<Report, Failure> {
    mirror_in_pool_impl(
        original.as_ref(),
        target.as_ref(),
        policy,
        pool,
        limits,
        #[cfg(feature = "phase-diagnostics")]
        None,
    )
}

/// Parallel mirror with an explicit [`PhaseRunRecorder`] attached to both observation and
/// physical effect primitives.
#[cfg(all(feature = "parallel", feature = "phase-diagnostics"))]
pub fn mirror_in_pool_diagnosed(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    policy: CopyPolicy,
    pool: &rayon::ThreadPool,
    limits: diff_dirs_tree_compare::ParallelLimits,
    recorder: &crate::PhaseRunRecorder,
) -> Result<Report, Failure> {
    mirror_in_pool_impl(
        original.as_ref(),
        target.as_ref(),
        policy,
        pool,
        limits,
        Some(recorder.context()),
    )
}

#[cfg(feature = "parallel")]
fn mirror_in_pool_impl(
    original: &Path,
    target: &Path,
    policy: CopyPolicy,
    pool: &rayon::ThreadPool,
    _limits: diff_dirs_tree_compare::ParallelLimits,
    #[cfg(feature = "phase-diagnostics")] phases: Option<diff_dirs_tree_inspect::PhaseContext>,
) -> Result<Report, Failure> {
    let mut spec = StreamLaneSpec::writer(
        target,
        ScopeOptions {
            copy_policy: policy,
            ..ScopeOptions::default()
        },
    );
    spec.absent_root_mode = donor_root_mode(original);
    let config = SyncStreamConfig {
        walker: diff_dirs_tree_compare::WalkerConfig {
            execution: diff_dirs_tree_inspect::Execution::Parallel,
            ..diff_dirs_tree_compare::WalkerConfig::default()
        },
        collect_observed_summary: true,
        ..SyncStreamConfig::default()
    };
    #[cfg(feature = "phase-diagnostics")]
    let config = match phases {
        Some(ctx) => config.with_phases(ctx),
        None => config,
    };
    let stream = SyncStream::bind(ObserveAll::paired_only(), MirrorEffectPolicy::default(), original, vec![spec], config)
        .map_err(|e| walker_err_to_failure("bind mirror_in_pool", target, e))?;
    let report = pool
        .install(|| stream.run_to_completion_in_pool(pool))
        .map_err(|e| walker_err_to_failure("run mirror_in_pool", target, e))?;
    single_lane_report(original, target, report)
}

/// Checked mirror using a caller-owned Rayon pool on [`SyncStream`].
#[cfg(feature = "parallel")]
pub fn mirror_checked_in_pool<C: Check>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    policy: CopyPolicy,
    check: C,
    pool: &rayon::ThreadPool,
    limits: diff_dirs_tree_compare::ParallelLimits,
) -> Result<Report, Failure> {
    mirror_checked_in_pool_impl(
        original.as_ref(),
        target.as_ref(),
        policy,
        check,
        pool,
        limits,
        #[cfg(feature = "phase-diagnostics")]
        None,
    )
}

/// Checked parallel mirror with an explicit [`PhaseRunRecorder`] attached to both observation
/// and physical effect primitives.
#[cfg(all(feature = "parallel", feature = "phase-diagnostics"))]
pub fn mirror_checked_in_pool_diagnosed<C: Check>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    policy: CopyPolicy,
    check: C,
    pool: &rayon::ThreadPool,
    limits: diff_dirs_tree_compare::ParallelLimits,
    recorder: &crate::PhaseRunRecorder,
) -> Result<Report, Failure> {
    mirror_checked_in_pool_impl(
        original.as_ref(),
        target.as_ref(),
        policy,
        check,
        pool,
        limits,
        Some(recorder.context()),
    )
}

#[cfg(feature = "parallel")]
fn mirror_checked_in_pool_impl<C: Check>(
    original: &Path,
    target: &Path,
    policy: CopyPolicy,
    check: C,
    pool: &rayon::ThreadPool,
    limits: diff_dirs_tree_compare::ParallelLimits,
    #[cfg(feature = "phase-diagnostics")] phases: Option<diff_dirs_tree_inspect::PhaseContext>,
) -> Result<Report, Failure> {
    if !C::ENABLED {
        return mirror_in_pool_impl(
            original,
            target,
            policy,
            pool,
            limits,
            #[cfg(feature = "phase-diagnostics")]
            phases,
        );
    }
    let mut spec = StreamLaneSpec::writer(
        target,
        ScopeOptions {
            copy_policy: policy,
            ..ScopeOptions::default()
        },
    );
    spec.absent_root_mode = donor_root_mode(original);
    let obs = FacadeObservePolicy {
        checker: check.borrowed(),
        scope: NoScope,
        recipe: ComparisonRecipe::stat_key(),
        clear_mode: false,
    };
    let eff = FacadeEffectPolicy {
        checker: check.borrowed(),
        scope: NoScope,
        source_root: original.to_path_buf(),
        target_root: target.to_path_buf(),
        inner: MirrorEffectPolicy::default(),
        clear_mode: false,
    };
    let config = SyncStreamConfig {
        walker: diff_dirs_tree_compare::WalkerConfig {
            execution: diff_dirs_tree_inspect::Execution::Parallel,
            ..diff_dirs_tree_compare::WalkerConfig::default()
        },
        collect_observed_summary: true,
        ..SyncStreamConfig::default()
    };
    #[cfg(feature = "phase-diagnostics")]
    let config = match phases {
        Some(ctx) => config.with_phases(ctx),
        None => config,
    };
    let stream = SyncStream::bind(obs, eff, original, vec![spec], config)
        .map_err(|e| walker_err_to_failure("bind mirror_checked_in_pool", target, e))?;
    let report = pool
        .install(|| stream.run_to_completion_in_pool(pool))
        .map_err(|e| walker_err_to_failure("run mirror_checked_in_pool", target, e))?;
    single_lane_report(original, target, report)
}

/// Explicit selected removal of an existing real directory's contents on [`SyncStream`].
pub fn clear<S: Scope, C: Check>(target: impl AsRef<Path>, scope: S, check: C) -> Result<Report, Failure> {
    let target = target.as_ref();
    let obs = FacadeObservePolicy {
        checker: check.borrowed(),
        scope: scope.borrowed(),
        recipe: ComparisonRecipe::stat_key(),
        clear_mode: true,
    };
    let eff = FacadeEffectPolicy {
        checker: check.borrowed(),
        scope: scope.borrowed(),
        source_root: target.to_path_buf(),
        target_root: target.to_path_buf(),
        inner: MirrorEffectPolicy::default(),
        clear_mode: true,
    };
    clear_with_policy(target, obs, eff)
}

/// Explicit removal of an existing real directory's contents driven by caller-supplied
/// [`ObservationPolicy`] and [`EffectPolicy`] on [`SyncStream`].
pub fn clear_with_policy<P, E>(target: impl AsRef<Path>, obs_policy: P, effect_policy: E) -> Result<Report, Failure>
where
    P: ObservationPolicy,
    E: EffectPolicy<P::Context>,
{
    let target = target.as_ref();
    let spec = StreamLaneSpec::clear(target, ScopeOptions::default());
    let stream = SyncStream::bind(obs_policy, effect_policy, target, vec![spec], SyncStreamConfig::default())
        .map_err(|e| walker_err_to_failure("bind clear", target, e))?;
    let report = stream
        .run_to_completion()
        .map_err(|e| walker_err_to_failure("run clear", target, e))?;
    single_lane_report(target, target, report)
}
