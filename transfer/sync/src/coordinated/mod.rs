//! Legacy source-to-many reconciliation with a current-group decision barrier.
//!
//! Deprecated for Slice 5 deletion: new consumers should use [`crate::stream::SyncStream`]
//! and [`crate::stream::QuiescentSync`] (`PartsV6`) over the unified `Walker`.

mod decision;
mod state;

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_compare::coordinated::{
    self as compare, Bindings, Compared, ComparedGroup, Coordinated, GroupToken, LaneStatus, TargetBinding, TargetId, TargetOutcome, TargetPolicy,
};
use diff_dirs_tree_inspect::{
    Comparator, DirectoryAdmission, DirectoryRequest, Execution, InspectionEpoch, Policy, PreparedDirectory, Purpose, StatKey, TargetInspection, inspect_group,
};

use crate::{Applier, CopyPolicy, Failure, FullPolicy, PhysicalExecutionDemand, Report, paths};
pub use decision::{DirectoryDecision, EntryDecision};
pub use diff_dirs_tree_inspect::Kind;
pub use state::{Application, ApplicationState, Barrier, End, LaneTotals, SyncParts, WorkTotals};

#[derive(Debug)]
pub enum RefreshIssue {
    Changed {
        target: TargetId,
        relative: PathBuf,
    },
    Inspection {
        target: TargetId,
        error: Arc<diff_dirs_tree_inspect::Error>,
    },
    Route {
        target: TargetId,
        failure: Box<Failure>,
    },
    Inputs {
        target: TargetId,
        failure: Box<Failure>,
    },
}

#[derive(Debug)]
pub enum Error {
    InvalidState(&'static str),
    InvalidControl(&'static str),
    Comparison(compare::Error),
    Binding(Box<Failure>),
    RuntimeMismatch(TargetId),
    PendingApplications,
    NotBound,
    /// All refresh decisions were checked before any refreshed application. Bad
    /// lanes are terminal; other freshly validated lanes remain pending.
    Refresh(Vec<RefreshIssue>),
    Application {
        target: TargetId,
        failure: Box<Failure>,
    },
    Observed {
        target: TargetId,
        error: Arc<diff_dirs_tree_inspect::Error>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidState(r) => write!(f, "invalid sync state: {r}"),
            Self::InvalidControl(r) => write!(f, "invalid sync control: {r}"),
            Self::Comparison(e) => e.fmt(f),
            Self::Binding(e) => e.fmt(f),
            Self::RuntimeMismatch(t) => write!(f, "missing, duplicate or incompatible sync runtime for {:?}", t.0),
            Self::PendingApplications => f.write_str("dispose current applications before advancing comparison"),
            Self::NotBound => f.write_str("bind sync runtime before filesystem work"),
            Self::Refresh(issues) => write!(f, "resumed decision refresh refused {} lane(s): {issues:?}", issues.len()),
            Self::Application { target, failure } => write!(f, "apply {:?}: {failure}", target.0),
            Self::Observed { target, error } => write!(f, "compare {:?}: {error}", target.0),
        }
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Comparison(e) => Some(e),
            Self::Binding(e) | Self::Application { failure: e, .. } => Some(e.as_ref()),
            Self::Observed { error, .. } => Some(error.as_ref()),
            _ => None,
        }
    }
}

pub(super) fn require(ok: bool, reason: &'static str) -> Result<(), Error> {
    if ok { Ok(()) } else { Err(Error::InvalidState(reason)) }
}

pub(super) fn disjoint<C>(bindings: &Bindings<C>) -> Result<(), Error> {
    let roots: Vec<_> = std::iter::once(&bindings.source).chain(bindings.targets.iter().map(|t| &t.root)).collect();
    for (i, root) in roots.iter().enumerate() {
        for other in &roots[..i] {
            require(
                !root.starts_with(other) && !other.starts_with(root),
                "source/target or cross-target roots overlap",
            )?;
        }
    }
    Ok(())
}

/// A production binding plus its frozen callback identity/version/parameters.
/// The descriptor is a caller promise, not executable policy introspection.
pub struct SyncTarget<P = FullPolicy, M = StatKey> {
    pub id: TargetId,
    pub descriptor: String,
    pub applier: Applier<P, M>,
}

/// Owns executable policies, not traversal. Temporary Steering loans exist only
/// during each call; neither this object nor SyncCursor is self-referential.
pub struct SyncRuntime<P = FullPolicy, M = StatKey> {
    targets: Vec<SyncTarget<P, M>>,
}

impl<P: Policy, M: Comparator> SyncRuntime<P, M> {
    pub fn new(targets: Vec<SyncTarget<P, M>>) -> Self {
        Self { targets }
    }

    fn target(&self, id: &TargetId) -> Result<&SyncTarget<P, M>, Error> {
        self.targets.iter().find(|t| t.id == *id).ok_or_else(|| Error::RuntimeMismatch(id.clone()))
    }

    fn bindings(&self) -> Result<Bindings<P::Context>, Error> {
        let first = self.targets.first().ok_or(Error::InvalidState("fresh sync needs targets"))?;
        require(
            self.targets.iter().all(|t| t.applier.original() == first.applier.original()),
            "runtime sources differ",
        )?;
        let bindings = Bindings {
            source: first.applier.original().to_owned(),
            targets: self
                .targets
                .iter()
                .map(|t| TargetBinding {
                    id: t.id.clone(),
                    root: t.applier.target().to_owned(),
                    policy: t.descriptor.clone(),
                    policy_id: t.applier.selection.identity().clone(),
                    context_schema: t.applier.selection.context_schema().clone(),
                    comparator: t.applier.comparator.identity().clone(),
                    initial_context: t.applier.selection.initial_context(),
                })
                .collect(),
        };
        bindings.validate().map_err(Error::Comparison)?;
        disjoint(&bindings)?;
        Ok(bindings)
    }

    fn with_policies<T>(&self, call: impl FnOnce(&[TargetPolicy<'_, &P, &M>]) -> T) -> T {
        let policies: Vec<_> = self
            .targets
            .iter()
            .map(|t| TargetPolicy {
                target: &t.id,
                descriptor: &t.descriptor,
                policy: &t.applier.selection,
                comparator: &t.applier.comparator,
            })
            .collect();
        call(&policies)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneReport {
    pub target: TargetId,
    pub totals: LaneTotals,
    pub observed: diff_dirs_tree_compare::Summary,
    pub retained: u128,
    pub deviated: u128,
    pub satisfied: bool,
}

/// Joined, independent application outcomes in frozen target-binding order.
/// A returned failure disposes only that lane; no opaque interior is resumable.
#[derive(Debug)]
pub struct ApplicationsReport {
    pub outcomes: Vec<ApplicationOutcome>,
}
#[derive(Debug)]
pub struct ApplicationOutcome {
    pub target: TargetId,
    pub outcome: Result<Report, Failure>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub groups: u64,
    pub applications: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Budget,
    Done,
}

#[derive(Debug)]
pub struct Drive {
    pub groups: u64,
    /// Application requests, including a refused restored refresh. One request
    /// can recursively copy/remove a whole one-sided subtree.
    pub applications: u64,
    pub stop: Stop,
    pub failures: Vec<Error>,
}

/// Owned traversal and decisions. Full plans are an expendable runtime cache;
/// parts()/into_parts() never contain them. Do not resume forked old parts while
/// also advancing this lineage: effects/publication are not exactly-once.
pub struct SyncCursor<C = ()> {
    comparison: Coordinated<C>,
    copy_policies: Vec<CopyPolicy>,
    postchecks: Vec<crate::Postcheck>,
    lanes: Vec<LaneTotals>,
    current: Option<Barrier<C>>,
    plans: Vec<Option<PreparedDirectory<C>>>,
    execution: Execution,
    bound: bool,
}

impl<C: Clone + Eq + fmt::Debug + Send + Sync> SyncCursor<C> {
    /// All roots must already be real directories. No whole-root initialization
    /// or replacement is introduced by this coordinated composition.
    pub fn new<P: Policy<Context = C>, M: Comparator>(runtime: &SyncRuntime<P, M>, execution: Execution) -> Result<Self, Error> {
        let bindings = runtime.bindings()?;
        let n = bindings.targets.len();
        let parts = SyncParts {
            version: 5,
            comparison: compare::Parts::fresh(bindings).map_err(Error::Comparison)?,
            copy_policies: runtime.targets.iter().map(|t| t.applier.policy).collect(),
            postchecks: runtime.targets.iter().map(|t| t.applier.postcheck).collect(),
            lanes: vec![LaneTotals::default(); n],
            current: None,
        };
        let mut cursor = Self::from_parts(parts, execution)?;
        cursor.bind(runtime)?;
        Ok(cursor)
    }

    /// Strictly data-only, including terminal states whose roots no longer exist.
    pub fn from_parts(parts: SyncParts<C>, execution: Execution) -> Result<Self, Error> {
        parts.validate()?;
        let n = parts.lanes.len();
        Ok(Self {
            comparison: Coordinated::from_parts(parts.comparison, execution).map_err(Error::Comparison)?,
            copy_policies: parts.copy_policies,
            postchecks: parts.postchecks,
            lanes: parts.lanes,
            current: parts.current,
            plans: (0..n).map(|_| None).collect(),
            execution,
            bound: false,
        })
    }

    pub fn parts(&self) -> SyncParts<C> {
        SyncParts {
            version: 5,
            comparison: self.comparison.parts().clone(),
            copy_policies: self.copy_policies.clone(),
            postchecks: self.postchecks.clone(),
            lanes: self.lanes.clone(),
            current: self.current.clone(),
        }
    }
    pub fn into_parts(self) -> SyncParts<C> {
        SyncParts {
            version: 5,
            comparison: self.comparison.into_parts(),
            copy_policies: self.copy_policies,
            postchecks: self.postchecks,
            lanes: self.lanes,
            current: self.current,
        }
    }
    pub fn current(&self) -> Option<&Barrier<C>> {
        self.current.as_ref()
    }
    pub fn source_session(&self) -> Option<&Arc<diff_dirs_tree_inspect::SourceSession>> {
        self.comparison.source_session()
    }
    pub fn current_token(&self) -> Option<GroupToken> {
        self.comparison.current_token()
    }
    pub fn heads(&self) -> Vec<(TargetId, compare::Head)> {
        self.comparison.heads()
    }
    pub fn is_terminal(&self) -> bool {
        self.comparison.parts().lanes.iter().all(|l| l.status != LaneStatus::Active)
    }

    /// Pure traversal returns after every current application is disposed. This
    /// invalidates the old control token but never starts another inspection.
    pub fn settle(&mut self) -> Result<(), Error> {
        if !self.pending().is_empty() {
            return Err(Error::PendingApplications);
        }
        self.comparison.settle();
        self.current = None;
        self.plans.iter_mut().for_each(|p| *p = None);
        Ok(())
    }

    fn validate_runtime<P: Policy<Context = C>, M: Comparator>(&self, runtime: &SyncRuntime<P, M>) -> Result<(), Error> {
        let bindings = &self.comparison.parts().bindings;
        let mut seen = HashSet::new();
        for t in &runtime.targets {
            let i = bindings
                .targets
                .iter()
                .position(|b| b.id == t.id)
                .ok_or_else(|| Error::RuntimeMismatch(t.id.clone()))?;
            let b = &bindings.targets[i];
            if !seen.insert(&t.id)
                || b.policy != t.descriptor
                || t.applier.original() != bindings.source
                || t.applier.target() != b.root
                || t.applier.policy != self.copy_policies[i]
                || t.applier.postcheck != self.postchecks[i]
            {
                return Err(Error::RuntimeMismatch(t.id.clone()));
            }
        }
        for (i, lane) in self.comparison.parts().lanes.iter().enumerate() {
            if lane.status == LaneStatus::Active && !seen.contains(&bindings.targets[i].id) {
                return Err(Error::RuntimeMismatch(bindings.targets[i].id.clone()));
            }
        }
        runtime.with_policies(|p| self.comparison.validate_policies(p)).map_err(Error::Comparison)?;
        for app in self
            .current
            .iter()
            .flat_map(|b| &b.applications)
            .filter(|a| a.state == ApplicationState::Unstarted)
        {
            let id = &bindings.targets[app.target].id;
            let policy = &runtime.target(id)?.applier.selection;
            for entry in app.decision.entries() {
                if let Some(interior) = &entry.interior {
                    let relative = if app.decision.is_root() {
                        app.decision.relative().to_owned()
                    } else {
                        app.decision.relative().join(entry.name())
                    };
                    policy
                        .validate_context(
                            diff_dirs_tree_inspect::ContextSite {
                                relative: &relative,
                                structural_root: app.decision.is_root(),
                                role: Some(interior.role),
                            },
                            &interior.context,
                        )
                        .map_err(|cause| {
                            Error::Comparison(compare::Error::Context {
                                target: id.clone(),
                                relative,
                                cause,
                            })
                        })?;
                }
            }
        }
        Ok(())
    }

    /// Reconstruct execution separately. Descriptor checks precede tree access;
    /// existing ancestors must be real, all resolved roots remain disjoint, and
    /// no root/ancestor visitor decision is replayed.
    pub fn bind<P: Policy<Context = C>, M: Comparator>(&mut self, runtime: &SyncRuntime<P, M>) -> Result<(), Error> {
        self.bind_with_source(
            runtime,
            Arc::new(diff_dirs_tree_inspect::SourceSession::new(&self.comparison.parts().bindings.source)),
        )
    }

    /// Bind an actual caller-owned observation/resource lifetime. No handle or
    /// route observation enters saved Parts; rebind clears all live preparations.
    pub fn bind_with_source<P: Policy<Context = C>, M: Comparator>(
        &mut self,
        runtime: &SyncRuntime<P, M>,
        source: Arc<diff_dirs_tree_inspect::SourceSession>,
    ) -> Result<(), Error> {
        self.validate_runtime(runtime)?;
        require(source.root() == self.comparison.parts().bindings.source, "source session root mismatch")?;
        self.bound = false;
        self.plans.iter_mut().for_each(|p| *p = None);
        if !self.is_terminal() {
            let b = &self.comparison.parts().bindings;
            let source = paths::root(&b.source, false).map_err(|f| Error::Binding(Box::new(f)))?;
            require(source == b.source, "source root no longer has its frozen resolved coordinate")?;
            let mut resolved = Bindings { source, targets: Vec::new() };
            for (i, lane) in self.comparison.parts().lanes.iter().enumerate() {
                if lane.status != LaneStatus::Active {
                    continue;
                }
                let t = &b.targets[i];
                let root = paths::root(&t.root, false).map_err(|f| Error::Binding(Box::new(f)))?;
                require(root == t.root, "target root no longer has its frozen resolved coordinate")?;
                resolved.targets.push(TargetBinding { root, ..t.clone() });
            }
            disjoint(&resolved)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let mut identities = HashSet::new();
                for root in std::iter::once(&resolved.source).chain(resolved.targets.iter().map(|t| &t.root)) {
                    let m = paths::directory(root).map_err(|f| Error::Binding(Box::new(f)))?;
                    require(identities.insert((m.dev(), m.ino())), "physical source or cross-target root alias")?;
                }
            }
        }
        runtime
            .with_policies(|p| self.comparison.bind_with_source(p, source))
            .map_err(Error::Comparison)?;
        self.bound = true;
        Ok(())
    }

    pub fn reports(&self) -> Vec<LaneReport> {
        self.comparison
            .prefix_summaries()
            .into_iter()
            .enumerate()
            .map(|(i, (target, observed))| LaneReport {
                target,
                retained: self.lanes[i].additional_retained + u128::from(observed.retained),
                deviated: self.lanes[i].opaque_deviated + u128::from(observed.deviated),
                satisfied: self.comparison.parts().lanes[i].status == LaneStatus::Complete && self.lanes[i].end.is_none() && !self.lanes[i].pruned,
                totals: self.lanes[i].clone(),
                observed,
            })
            .collect()
    }

    pub fn pending(&self) -> Vec<TargetId> {
        self.current
            .iter()
            .flat_map(|b| &b.applications)
            .filter(|a| a.state == ApplicationState::Unstarted)
            .map(|a| self.comparison.parts().bindings.targets[a.target].id.clone())
            .collect()
    }

    pub fn next_group<P: Policy<Context = C>, M: Comparator>(
        &mut self,
        runtime: &SyncRuntime<P, M>,
    ) -> Result<Option<ComparedGroup<DirectoryDecision<C>>>, Error> {
        self.validate_runtime(runtime)?;
        if !self.pending().is_empty() {
            return Err(Error::PendingApplications);
        }
        if !self.bound && !self.is_terminal() {
            return Err(Error::NotBound);
        }
        self.current = None;
        self.plans.iter_mut().for_each(|p| *p = None);
        let Some(group) = runtime
            .with_policies(|p| self.comparison.next_group_prepared(p, &PhysicalExecutionDemand, |_, plan| plan))
            .map_err(Error::Comparison)?
        else {
            return Ok(None);
        };
        let mut applications = Vec::new();
        let mut outcomes = Vec::new();
        for lane in group.outcomes {
            let i = self
                .comparison
                .parts()
                .bindings
                .targets
                .iter()
                .position(|t| t.id == lane.target)
                .expect("published target");
            let outcome = match lane.outcome {
                Err(error) => {
                    self.lanes[i].end = Some(End::ComparisonFailed);
                    Err(error)
                }
                Ok(compared) => {
                    let decision = Arc::clone(compared.value.selection());
                    let state = if decision.coverage().application_need == diff_dirs_tree_inspect::ApplicationNeed::None {
                        ApplicationState::Accepted
                    } else {
                        self.plans[i] = Some(compared.value);
                        ApplicationState::Unstarted
                    };
                    applications.push(Application {
                        target: i,
                        decision: decision.clone(),
                        state,
                    });
                    Ok(Compared {
                        diff: compared.diff,
                        coverage: compared.coverage,
                        structural_root: compared.structural_root,
                        value: decision,
                    })
                }
            };
            outcomes.push(TargetOutcome { target: lane.target, outcome });
        }
        self.current = Some(Barrier {
            sequence: self.comparison.parts().window.as_ref().expect("new group window").sequence,
            applications,
        });
        Ok(Some(ComparedGroup {
            token: group.token,
            relative: group.relative,
            outcomes,
        }))
    }

    pub fn prune_here(&mut self, token: &GroupToken, targets: &[TargetId]) -> Result<(), Error> {
        self.comparison.prune_here(token, targets).map_err(Error::Comparison)?;
        for id in targets {
            let i = self.index(id)?;
            self.lanes[i].pruned = true;
        }
        Ok(())
    }
    pub fn stop_lanes(&mut self, targets: &[TargetId]) -> Result<(), Error> {
        self.comparison.stop_lanes(targets).map_err(Error::Comparison)?;
        for id in targets {
            let i = self.index(id)?;
            self.lanes[i].end = Some(End::Abandoned);
            if let Some(app) = self.current.as_mut().and_then(|b| b.applications.iter_mut().find(|a| a.target == i))
                && app.state == ApplicationState::Unstarted
            {
                app.state = ApplicationState::Abandoned;
            }
            self.plans[i] = None;
        }
        Ok(())
    }
    fn index(&self, id: &TargetId) -> Result<usize, Error> {
        self.comparison
            .parts()
            .bindings
            .targets
            .iter()
            .position(|b| b.id == *id)
            .ok_or(Error::InvalidControl("unknown target"))
    }

    fn fail(&mut self, index: usize, end: End) {
        let id = self.comparison.parts().bindings.targets[index].id.clone();
        self.comparison.stop_lanes(&[id]).expect("failing active application lane");
        self.lanes[index].end = Some(end);
        self.current
            .as_mut()
            .expect("application barrier")
            .applications
            .iter_mut()
            .find(|a| a.target == index)
            .expect("current application")
            .state = ApplicationState::Failed;
        self.plans[index] = None;
    }

    /// Restore only unstarted decisions, in a single source-sharing epoch. Check
    /// every refreshed decision before permitting any refreshed effect. Failed
    /// lanes become terminal; valid peers retain their fresh plans for dispatch.
    pub fn refresh<P: Policy<Context = C>, M: Comparator>(&mut self, runtime: &SyncRuntime<P, M>) -> Result<(), Error> {
        self.refresh_with(runtime, &InspectionEpoch::new())
    }

    fn refresh_with<P: Policy<Context = C>, M: Comparator>(&mut self, runtime: &SyncRuntime<P, M>, epoch: &InspectionEpoch) -> Result<(), Error> {
        self.validate_runtime(runtime)?;
        if !self.bound && !self.is_terminal() {
            return Err(Error::NotBound);
        }
        let pending: Vec<_> = self
            .current
            .iter()
            .flat_map(|b| &b.applications)
            .filter(|a| a.state == ApplicationState::Unstarted)
            .map(|a| a.target)
            .collect();
        if pending.is_empty() || pending.iter().all(|&i| self.plans[i].is_some()) {
            return Ok(());
        }
        // Never mix a saved plan cache with freshly reconstructed peers.
        for &i in &pending {
            self.plans[i] = None;
        }
        let relative = self
            .current
            .as_ref()
            .expect("pending barrier")
            .applications
            .iter()
            .find(|a| a.state == ApplicationState::Unstarted)
            .expect("pending application")
            .decision
            .relative()
            .to_owned();
        let mut issues = Vec::new();
        let mut ready = Vec::new();
        for i in pending {
            match self.route(i, &relative, epoch) {
                Ok(()) => ready.push(i),
                Err(failure) => {
                    issues.push(RefreshIssue::Route {
                        target: self.comparison.parts().bindings.targets[i].id.clone(),
                        failure: Box::new(failure),
                    });
                    self.fail(i, End::RefreshFailed);
                }
            }
        }
        if !ready.is_empty() {
            let b = &self.comparison.parts().bindings;
            let source = Arc::clone(self.comparison.source_session().ok_or(Error::NotBound)?);
            let directories: Vec<_> = ready.iter().map(|&i| b.targets[i].root.join(&relative)).collect();
            let requests: Vec<_> = ready
                .iter()
                .zip(&directories)
                .map(|(&i, path)| {
                    let target = runtime.target(&b.targets[i].id)?;
                    let decision = &self
                        .current
                        .as_ref()
                        .expect("barrier")
                        .applications
                        .iter()
                        .find(|a| a.target == i)
                        .expect("pending")
                        .decision;
                    Ok(TargetInspection {
                        target: i,
                        logical_root: &b.targets[i].root,
                        physical_directory: Some(path),
                        context: decision.input_context(),
                        policy: &target.applier.selection,
                        comparator: &target.applier.comparator,
                    })
                })
                .collect::<Result<_, Error>>()?;
            let outcomes = inspect_group(
                &source,
                DirectoryRequest {
                    relative: &relative,
                    source_directory: Some(&b.source.join(&relative)),
                    purpose: Purpose::Compare,
                    admission: DirectoryAdmission::AlreadyAdmitted,
                },
                &requests,
                &PhysicalExecutionDemand,
                epoch,
                self.execution,
            )
            .map_err(|e| Error::Comparison(compare::Error::Inspection(e)))?;
            for outcome in outcomes {
                let i = outcome.target;
                match outcome.outcome {
                    Err(error) => {
                        issues.push(RefreshIssue::Inspection {
                            target: self.comparison.parts().bindings.targets[i].id.clone(),
                            error,
                        });
                        self.fail(i, End::RefreshFailed);
                    }
                    Ok(plan) => {
                        if let Err(failure) = crate::apply::require_execution_inputs(&plan) {
                            issues.push(RefreshIssue::Inputs {
                                target: self.comparison.parts().bindings.targets[i].id.clone(),
                                failure: Box::new(failure),
                            });
                            self.fail(i, End::RefreshFailed);
                            continue;
                        }
                        let expected = &self
                            .current
                            .as_ref()
                            .expect("barrier")
                            .applications
                            .iter()
                            .find(|a| a.target == i)
                            .expect("pending application")
                            .decision;
                        if plan.selection() != expected {
                            issues.push(RefreshIssue::Changed {
                                target: self.comparison.parts().bindings.targets[i].id.clone(),
                                relative: relative.clone(),
                            });
                            self.fail(i, End::DecisionChanged);
                        } else {
                            self.plans[i] = Some(plan.share_selection(Arc::clone(expected)).expect("complete fresh selection was compared"));
                        }
                    }
                }
            }
        }
        if issues.is_empty() { Ok(()) } else { Err(Error::Refresh(issues)) }
    }

    fn route(&self, target: usize, relative: &Path, epoch: &InspectionEpoch) -> Result<(), Failure> {
        let b = &self.comparison.parts().bindings;
        for root in [&b.source, &b.targets[target].root] {
            crate::kernel::route(epoch, &root.join(relative))?;
        }
        Ok(())
    }

    /// Consume the cursor's own pending plan, never a caller-supplied diff. A
    /// returned kernel failure is accepted once and terminates this lane. No
    /// operation-internal progress is retained for retry.
    pub fn apply<P: Policy<Context = C>, M: Comparator>(
        &mut self,
        runtime: &SyncRuntime<P, M>,
        token: &GroupToken,
        target: &TargetId,
    ) -> Result<Report, Error> {
        let result = self
            .apply_many(runtime, token, std::slice::from_ref(target))?
            .outcomes
            .pop()
            .expect("one selected application")
            .outcome;
        result.map_err(|failure| Error::Application {
            target: target.clone(),
            failure: Box::new(failure),
        })
    }

    /// Validate the entire subset before filesystem work. Restored pending
    /// decisions ALL refresh before any resumed effect, including unselected
    /// peers. Source-owning opaque children are joined before child inspection;
    /// local failures do not stop healthy lanes. The ordinary drive helper stays
    /// ordered apply-one, so consumer fail-fast/budget policy is unchanged.
    pub fn apply_many<P: Policy<Context = C>, M: Comparator>(
        &mut self,
        runtime: &SyncRuntime<P, M>,
        token: &GroupToken,
        targets: &[TargetId],
    ) -> Result<ApplicationsReport, Error> {
        if self.current_token().as_ref() != Some(token) {
            return Err(Error::InvalidControl("stale or foreign group token"));
        }
        if targets.is_empty() {
            return Err(Error::InvalidControl("empty application subset"));
        }
        let mut indices = Vec::with_capacity(targets.len());
        for target in targets {
            let i = self.index(target)?;
            if indices.contains(&i) {
                return Err(Error::InvalidControl("duplicate application target"));
            }
            let app = self
                .current
                .as_ref()
                .and_then(|b| b.applications.iter().find(|a| a.target == i))
                .ok_or(Error::InvalidControl("target not in current group"))?;
            if app.state != ApplicationState::Unstarted {
                return Err(Error::InvalidControl("application already disposed"));
            }
            if self.lanes[i].applications == u64::MAX {
                return Err(Error::InvalidState("application count overflow"));
            }
            indices.push(i);
        }
        indices.sort_unstable();
        let epoch = InspectionEpoch::new();
        #[cfg(feature = "route-experiment")]
        let epoch = epoch.with_route_role("coordinated-effect");
        self.refresh_with(runtime, &epoch)?;
        let source = Arc::clone(self.comparison.source_session().ok_or(Error::NotBound)?);
        let mut results: Vec<_> = indices.iter().map(|_| None).collect();
        let mut dispatched = Vec::new();
        let mut applications = Vec::new();
        for (position, &i) in indices.iter().enumerate() {
            let app = self
                .current
                .as_ref()
                .unwrap()
                .applications
                .iter()
                .find(|a| a.target == i)
                .expect("validated pending application");
            let relative = app.decision.relative().to_owned();
            if let Err(failure) = self.route(i, &relative, &epoch) {
                self.fail(i, End::ApplicationFailed);
                results[position] = Some(Err(failure));
                continue;
            }
            self.lanes[i].applications += 1;
            let target = &self.comparison.parts().bindings.targets[i].id;
            applications.push((&runtime.target(target)?.applier, self.plans[i].take().expect("fresh validated plan")));
            dispatched.push((position, i));
        }
        let parallel = !matches!(self.execution, Execution::Sequential);
        for ((position, i), (applier, plan)) in dispatched.into_iter().zip(applications) {
            let result = applier.apply_ready_accounted(&source, &epoch, plan, parallel);
            self.record_application(i, result.additions, &result.result);
            results[position] = Some(result.result);
        }
        Ok(ApplicationsReport {
            outcomes: indices
                .into_iter()
                .zip(results)
                .map(|(i, outcome)| ApplicationOutcome {
                    target: self.comparison.parts().bindings.targets[i].id.clone(),
                    outcome: outcome.expect("joined selected application"),
                })
                .collect(),
        })
    }

    // Isolated accounting boundary: policy deviation/retention correction can
    // change this contract independently of the runtime cohort/cache scheduler.
    fn record_application(&mut self, i: usize, additions: crate::opaque::Additions, result: &Result<Report, Failure>) {
        let totals = &mut self.lanes[i];
        let (planned, completed, policy) = match result {
            Ok(r) => (r.planned, &r.completed, &r.policy),
            Err(f) => (f.planned, &f.completed, f.policy.as_ref()),
        };
        totals.planned += u128::from(planned);
        totals.completed.add(completed);
        totals.excluded += u128::from(policy.excluded);
        totals.opaque_deviated += u128::from(additions.deviated);
        totals.additional_retained += u128::from(additions.retained);
        match result {
            Ok(_) => {
                self.current
                    .as_mut()
                    .expect("barrier")
                    .applications
                    .iter_mut()
                    .find(|a| a.target == i)
                    .expect("application")
                    .state = ApplicationState::Accepted;
            }
            Err(_) => {
                self.fail(i, End::ApplicationFailed);
            }
        }
    }

    fn future_group(&self) -> bool {
        let p = self.comparison.parts();
        (p.root_pending && p.lanes.iter().any(|l| l.status == LaneStatus::Active))
            || p.frames.iter().enumerate().any(|(depth, f)| {
                f.remaining
                    .iter()
                    .enumerate()
                    .any(|(position, e)| !(position == 0 && depth + 1 < p.frames.len()) && !e.members.is_empty())
            })
    }

    /// Budgets count joined groups and application requests, not bytes, syscalls,
    /// memory or latency. Pure returns can drain with a zero group budget.
    /// Lane failures are returned as events while healthy lanes keep advancing.
    pub fn drive<P: Policy<Context = C>, M: Comparator>(&mut self, runtime: &SyncRuntime<P, M>, limits: Limits) -> Result<Drive, Error> {
        let mut progress = Drive {
            groups: 0,
            applications: 0,
            stop: Stop::Budget,
            failures: Vec::new(),
        };
        loop {
            if self.is_terminal() {
                progress.stop = Stop::Done;
                return Ok(progress);
            }
            if let Some(target) = self.pending().first() {
                if progress.applications == limits.applications {
                    return Ok(progress);
                }
                let token = self.current_token().expect("pending window");
                progress.applications += 1;
                match self.apply(runtime, &token, target) {
                    Ok(_) => {}
                    Err(e @ (Error::Application { .. } | Error::Refresh(_))) => progress.failures.push(e),
                    Err(e) => return Err(e),
                }
            } else {
                self.settle()?;
                if self.is_terminal() {
                    progress.stop = Stop::Done;
                    return Ok(progress);
                }
                if progress.groups == limits.groups && self.future_group() {
                    return Ok(progress);
                }
                match self.next_group(runtime)? {
                    None => {
                        progress.stop = Stop::Done;
                        return Ok(progress);
                    }
                    Some(group) => {
                        progress.groups += 1;
                        for lane in group.outcomes {
                            if let Err(error) = lane.outcome {
                                progress.failures.push(Error::Observed { target: lane.target, error });
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
