use std::ffi::OsStr;
use std::iter::FusedIterator;
use std::path::{Path, PathBuf};

use diff_dirs_tree_inspect::observation::{
    Available as ObsAvailable, EarlyHints, NameAdmission, ObservationPolicy, PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput,
    SidePresence, Sides, SourceObservation as ObsSource,
};

use crate::pair::{Child, Roots};
use crate::{
    Check, Comparator, Comparison, ComparisonRecipe, Demand, DirDiff, DirectoryPlan, Entry, Error, ExecutionDemand, FullVisitor, Kind, LaneSpec, NoCheck,
    NoExecutionDemand, NoScope, NoVisitor, Policy, PreparedDirectory, Purpose, ScanState, Scope, Side, SideDemands, StatKey, Step, Summary, Visit, Visitor,
    WalkOptions, Walker, WalkerConfig, WalkerError,
};

/// Construct a lazy default comparison of two existing real directory roots.
/// Source-only and target-only directories remain opaque comparison boundaries.
pub fn walk(original: impl AsRef<Path>, target: impl AsRef<Path>) -> Result<Walk, Error> {
    walk_with_options(original, target, WalkOptions::default())
}
/// Default comparison with explicit execution; contents remain lazy.
pub fn walk_with_options(original: impl AsRef<Path>, target: impl AsRef<Path>, options: WalkOptions) -> Result<Walk, Error> {
    walk_with_options_checked(original, target, options, NoCheck)
}
/// Legacy late-fact refusal adapter, including equal entries and structural
/// roots. Checks do not edit work; use [`walk_with_visitor`] for that authority.
pub fn walk_checked<C: Check>(original: impl AsRef<Path>, target: impl AsRef<Path>, check: C) -> Result<Walk<C>, Error> {
    walk_with_options_checked(original, target, WalkOptions::default(), check)
}
/// Checked compatibility comparison with explicit execution.
pub fn walk_with_options_checked<C: Check>(original: impl AsRef<Path>, target: impl AsRef<Path>, options: WalkOptions, check: C) -> Result<Walk<C>, Error> {
    walk_with_options_scoped(original, target, options, check, NoScope)
}
/// Compatibility projection of early scope and late side-local checks. Public
/// differences remain baseline observations, not edited work catalogs.
pub fn walk_scoped<C: Check, S: Scope>(original: impl AsRef<Path>, target: impl AsRef<Path>, check: C, scope: S) -> Result<Walk<C, S>, Error> {
    walk_with_options_scoped(original, target, WalkOptions::default(), check, scope)
}
/// Scoped compatibility comparison with explicit execution, driven by the
/// unified [`Walker`] pull engine.
pub fn walk_with_options_scoped<C: Check, S: Scope>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    options: WalkOptions,
    check: C,
    scope: S,
) -> Result<Walk<C, S>, Error> {
    let original = original.as_ref().to_path_buf();
    let target = target.as_ref().to_path_buf();
    bind_walk_root(&original, Side::Original, &check)?;
    bind_walk_root(&target, Side::Target, &check)?;

    let policy = WalkPolicy {
        scope,
        check_enabled: C::ENABLED,
    };
    #[allow(unused_mut)]
    let mut config = WalkerConfig {
        execution: options.execution,
        ..WalkerConfig::default()
    };
    #[cfg(feature = "parallel")]
    if options.execution == crate::Execution::Parallel {
        config.prefetch = Some(crate::ParallelLimits::for_threads(rayon::current_num_threads()));
    }
    let walker = Walker::bind_roots_with_config(policy, &original, vec![LaneSpec::with_state(&target, (), WalkAcc::default())], config)
        .map_err(walker_error_to_inspect)?;

    let summary = Summary {
        scoped: S::ENABLED,
        comparator: Some(StatKey.identity().clone()),
        ..Summary::default()
    };

    Ok(Walk {
        walker,
        check,
        original,
        target,
        summary,
        prune_eligible: false,
        last_dir: None,
    })
}

fn bind_walk_root<C: Check>(path: &Path, side: Side, check: &C) -> Result<(), Error> {
    let metadata = std::fs::symlink_metadata(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        operation: "inspect root",
        source,
    })?;
    if C::ENABLED {
        Entry {
            root: path,
            path,
            name: path.file_name().unwrap_or(path.as_os_str()),
            side,
            purpose: Purpose::Compare,
            metadata: &metadata,
            link_target: None,
        }
        .check(check)?;
    }
    if !metadata.is_dir() {
        return Err(Error::NotDirectory { path: path.to_owned() });
    }
    Ok(())
}

fn walker_error_to_inspect(err: WalkerError) -> Error {
    match err {
        WalkerError::Observe(e) => e,
        WalkerError::Policy(e) => Error::Refused {
            path: PathBuf::new(),
            source: Box::new(e),
        },
        WalkerError::InvalidLane(i) => Error::Io {
            path: PathBuf::new(),
            operation: "walk",
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("invalid lane {i}")),
        },
    }
}

struct WalkPolicy<S: Scope> {
    scope: S,
    check_enabled: bool,
}

impl<S: Scope> ObservationPolicy for WalkPolicy<S> {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        if root.source_kind != Some(Kind::Directory) || root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new("walk requires real directory roots"));
        }
        Ok(RootAdmission::Enter {
            context: (),
            sides: Sides::BOTH,
        })
    }

    fn names(&self, _ctx: &(), parent: &Path, name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
        if S::ENABLED {
            let rel = if parent.as_os_str().is_empty() {
                PathBuf::from(name)
            } else {
                parent.join(name)
            };
            if self.scope.at(&rel) == Visit::PreserveTree {
                return NameAdmission::Prune;
            }
        }
        NameAdmission::Observe
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let src_k = match input.source_kind {
            ObsSource::Observed(ObsAvailable::Present(k)) => Some(k),
            _ => None,
        };
        let tgt_k = input.target_kind.present();

        let demands = if self.check_enabled {
            SideDemands {
                source: Demand {
                    attributes: src_k.is_some(),
                    literal_link: src_k == Some(Kind::Symlink),
                },
                target: Demand {
                    attributes: tgt_k.is_some(),
                    literal_link: tgt_k == Some(Kind::Symlink),
                },
            }
        } else {
            SideDemands::default()
        };

        let mut decision = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
        if src_k == Some(Kind::Directory) && tgt_k == Some(Kind::Directory) {
            decision = decision.with_descent(Sides::BOTH, ());
        }
        Ok(decision)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct WalkAcc {
    direct_ancestor: bool,
    subtree_changed: bool,
}

/// Deterministic paired comparison projection driven by [`Walker`]. Both roots
/// must be real directories. One-sided directory interiors remain opaque here.
pub struct Walk<C: Check = NoCheck, S: Scope = NoScope> {
    walker: Walker<WalkPolicy<S>, (), WalkAcc>,
    check: C,
    original: PathBuf,
    target: PathBuf,
    summary: Summary,
    prune_eligible: bool,
    last_dir: Option<PathBuf>,
}

impl<C: Check, S: Scope> std::fmt::Debug for Walk<C, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Walk")
            .field("original", &self.original)
            .field("target", &self.target)
            .field("summary", &self.summary)
            .finish()
    }
}

impl<C: Check, S: Scope> Walk<C, S> {
    /// Stop pending paired descent once immediately after a successful record.
    pub fn prune_here(&mut self) -> bool {
        if !self.prune_eligible {
            return false;
        }
        self.prune_eligible = false;
        let _ = self.walker.prune_top_children(0);
        if let Some(dir) = self.last_dir.take() {
            self.summary.pruned.push(dir);
        }
        true
    }
    /// Consume committed-prefix coverage without further I/O or callbacks.
    pub fn into_summary(mut self) -> Summary {
        let mut propagated = false;
        for (rel, acc) in self.walker.open_frame_accs(0).rev() {
            if acc.subtree_changed || propagated {
                self.summary.changed_dirs.push(rel.to_path_buf());
                propagated = true;
            }
        }
        self.summary
    }
}

impl<C: Check, S: Scope> Iterator for Walk<C, S> {
    type Item = Result<DirDiff, Error>;
    fn next(&mut self) -> Option<Self::Item> {
        self.prune_eligible = false;
        self.last_dir = None;
        if self.summary.state != ScanState::Incomplete {
            return None;
        }
        loop {
            match self.walker.next_step() {
                Err(err) => {
                    self.summary.state = ScanState::Failed;
                    return Some(Err(walker_error_to_inspect(err)));
                }
                Ok(None) => {
                    self.summary.state = ScanState::Complete;
                    return None;
                }
                Ok(Some(Step::Finish(finish))) => {
                    if finish.acc.subtree_changed {
                        self.summary.changed_dirs.push(finish.relative);
                        if let Some(parent_acc) = finish.parent_acc {
                            parent_acc.subtree_changed = true;
                        }
                    }
                }
                Ok(Some(Step::Cleanup(cleanup))) => {
                    self.summary.state = ScanState::Failed;
                    let err = cleanup
                        .primary_error
                        .source
                        .as_deref()
                        .map(clone_inspect_error)
                        .unwrap_or_else(|| Error::Io {
                            path: self.original.join(&cleanup.relative),
                            operation: cleanup.primary_error.stage,
                            source: std::io::Error::other(cleanup.primary_error.message.clone()),
                        });
                    return Some(Err(err));
                }
                Ok(Some(Step::Group(mut visit))) => {
                    let dir = visit.relative().to_path_buf();
                    let obs = visit.lane(0).expect("single walk lane");

                    // 1. Run compatibility Check callbacks original-first before unsupported failure.
                    let mut early_err: Option<Error> = None;
                    if C::ENABLED {
                        'check: for entry in obs.entries() {
                            if let ObsSource::Observed(Some(src)) = entry.source
                                && let ObsAvailable::Present(meta) = src.attributes
                            {
                                let path = self.original.join(entry.rel);
                                if let Err(err) = (Entry {
                                    root: &self.original,
                                    path: &path,
                                    name: entry.name,
                                    side: Side::Original,
                                    purpose: Purpose::Compare,
                                    metadata: meta,
                                    link_target: src.literal_link.present(),
                                })
                                .check(&self.check)
                                {
                                    early_err = Some(err);
                                    break 'check;
                                }
                            }
                            if let Some(tgt) = entry.target
                                && let ObsAvailable::Present(meta) = tgt.attributes
                            {
                                let path = self.target.join(entry.rel);
                                if let Err(err) = (Entry {
                                    root: &self.target,
                                    path: &path,
                                    name: entry.name,
                                    side: Side::Target,
                                    purpose: Purpose::Compare,
                                    metadata: meta,
                                    link_target: tgt.literal_link.present(),
                                })
                                .check(&self.check)
                                {
                                    early_err = Some(err);
                                    break 'check;
                                }
                            }
                        }
                    }

                    // 2. Fail closed on unsupported special files in deterministic name-then-original order.
                    if early_err.is_none() {
                        for entry in obs.entries() {
                            if matches!(entry.source_kind(), ObsSource::Observed(ObsAvailable::Present(Kind::Other))) {
                                early_err = Some(Error::UnsupportedEntry {
                                    path: self.original.join(entry.rel),
                                });
                                break;
                            }
                            if entry.target_kind() == ObsAvailable::Present(Kind::Other) {
                                early_err = Some(Error::UnsupportedEntry {
                                    path: self.target.join(entry.rel),
                                });
                                break;
                            }
                        }
                    }

                    if let Some(err) = early_err {
                        drop(visit);
                        self.summary.state = ScanState::Failed;
                        return Some(Err(err));
                    }

                    // 3. Classify DirDiff and Summary counters.
                    let mut diff = DirDiff {
                        dir: dir.clone(),
                        ..DirDiff::default()
                    };
                    let mut equal = 0u64;
                    let mut different = 0u64;
                    let mut planned = 0u64;
                    let excluded = obs.pruned_names() as u64;
                    let mut children = Vec::new();

                    for i in 0..obs.len() {
                        let entry = obs.entry(i);
                        match entry.comparison {
                            Comparison::Equal => equal += 1,
                            Comparison::Different => {
                                different += 1;
                                planned += 1;
                                let s = match entry.source_kind() {
                                    ObsSource::Observed(ObsAvailable::Present(k)) => Some(k),
                                    _ => None,
                                };
                                let t = entry.target_kind().present();
                                if s.is_some_and(Kind::is_leaf) && t.is_some_and(Kind::is_leaf) {
                                    diff.files.changed.push(entry.name.to_os_string());
                                } else {
                                    if let Some(sk) = s {
                                        if sk == Kind::Directory {
                                            diff.dirs.added.push(entry.name.to_os_string());
                                        } else {
                                            diff.files.added.push(entry.name.to_os_string());
                                        }
                                    }
                                    if let Some(tk) = t {
                                        if tk == Kind::Directory {
                                            diff.dirs.removed.push(entry.name.to_os_string());
                                        } else {
                                            diff.files.removed.push(entry.name.to_os_string());
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                        if let Some(descent) = obs.default_descent(i) {
                            children.push((entry.name.to_os_string(), descent.sides));
                        }
                    }

                    let changed = !diff.is_empty();
                    let direct_ancestor = visit.lane_acc(0).is_some_and(|a| a.direct_ancestor);
                    if let Some(acc) = visit.lane_acc_mut(0) {
                        acc.subtree_changed |= changed;
                    }
                    let child_direct_ancestor = direct_ancestor || changed;

                    self.summary.examined_directories += 1;
                    self.summary.excluded += excluded;
                    self.summary.equal += equal;
                    self.summary.different += different;
                    self.summary.planned += planned;
                    self.summary.counts.add(&diff);
                    if changed && !direct_ancestor {
                        self.summary.topmost_divergent.push(dir.clone());
                    }

                    let child_descents = children
                        .into_iter()
                        .map(|(name, sides)| crate::ChildChoice {
                            name,
                            sides,
                            context: (),
                            state: (),
                            acc: WalkAcc {
                                direct_ancestor: child_direct_ancestor,
                                subtree_changed: false,
                            },
                        })
                        .collect();
                    visit.commit(crate::CommitPlan {
                        lanes: vec![crate::LaneCommit {
                            lane: 0,
                            child_descents,
                            extra_pruned_children: 0,
                        }],
                    });

                    if changed {
                        self.prune_eligible = true;
                        self.last_dir = Some(dir);
                        return Some(Ok(diff));
                    }
                }
            }
        }
    }
}
impl<C: Check, S: Scope> FusedIterator for Walk<C, S> {}

pub(crate) fn clone_inspect_error(err: &Error) -> Error {
    match err {
        Error::Io { path, operation, source } => Error::Io {
            path: path.clone(),
            operation,
            source: source
                .raw_os_error()
                .map(std::io::Error::from_raw_os_error)
                .unwrap_or_else(|| std::io::Error::new(source.kind(), source.to_string())),
        },
        Error::NotDirectory { path } => Error::NotDirectory { path: path.clone() },
        Error::UnsupportedEntry { path } => Error::UnsupportedEntry { path: path.clone() },
        Error::Refused { path, source } => Error::Refused {
            path: path.clone(),
            source: source.to_string().into(),
        },
    }
}

/// Compare with compiled early/late steering. Every admitted immediate entry,
/// including equal leaves, reaches late before finalized descent is published.
/// The iterator yields finalized batches only at observed divergent directories;
/// clean batches still invoke the visitor and govern child admission. No mutation
/// occurs here. The baseline [`DirDiff`] and summary remain observation, while
/// [`DirectoryPlan::work`] describes finalized work, not completed operations.
pub fn walk_with_visitor<V: Visitor>(original: impl AsRef<Path>, target: impl AsRef<Path>, visitor: V) -> Result<PlanWalk<V>, Error> {
    walk_with_options_visitor(original, target, WalkOptions::default(), visitor)
}
/// Rich visitor walk with explicit execution. Normal callbacks are lazy except
/// mandatory structural binding; each next call joins its admitted epoch.
pub fn walk_with_options_visitor<V: Visitor>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    options: WalkOptions,
    visitor: V,
) -> Result<PlanWalk<V>, Error> {
    Ok(PlanWalk::new(Roots::new(original, target)?, options, visitor))
}

/// Deterministic DFS plan projection. Parallel epochs join before every return;
/// finalized discarded descent cannot create speculative descendant jobs. J/K,
/// demand reservation and observed-divergence seals are shared with plain walks.
#[derive(Debug)]
pub struct PlanWalk<V: Visitor = NoVisitor> {
    pub(crate) inner: PolicyWalk<FullVisitor<V>, StatKey, NoExecutionDemand>,
}

impl<V: Visitor> PlanWalk<V> {
    fn new(roots: Roots, options: WalkOptions, visitor: V) -> Self {
        Self {
            inner: PolicyWalk::new(roots, options, FullVisitor(visitor), StatKey, NoExecutionDemand),
        }
    }
    pub fn prune_here(&mut self) -> bool {
        self.inner.prune_here()
    }
    pub fn into_summary(self) -> Summary {
        self.inner.into_summary()
    }
    #[cfg(feature = "parallel")]
    pub(crate) fn next_in_pool(&mut self, pool: &rayon::ThreadPool) -> Option<Result<DirectoryPlan, Error>> {
        self.inner
            .next_in_pool(pool)
            .map(|r| r.map(|p| p.into_full_plan().expect("full-visitor walker")))
    }
}
impl<V: Visitor> Iterator for PlanWalk<V> {
    type Item = Result<DirectoryPlan, Error>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|r| r.map(|p| p.into_full_plan().expect("full-visitor walker")))
    }
}
impl<V: Visitor> FusedIterator for PlanWalk<V> {}

/// Typed contextual plans over the same DFS and joined parallel frontier used by
/// full visitors. Work-only publications retain their prepared facts and seal
/// paired descendants just like divergent publications.
pub fn walk_with_policy<P: Policy, M: Comparator, E: ExecutionDemand>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    options: WalkOptions,
    policy: P,
    comparator: M,
    demand: E,
) -> Result<PolicyWalk<P, M, E>, Error> {
    Ok(PolicyWalk::new(Roots::new(original, target)?, options, policy, comparator, demand))
}

pub fn walk_with_source<P: Policy, M: Comparator, E: ExecutionDemand>(
    source: std::sync::Arc<crate::SourceSession>,
    target: impl AsRef<Path>,
    options: WalkOptions,
    policy: P,
    comparator: M,
    demand: E,
) -> Result<PolicyWalk<P, M, E>, Error> {
    Ok(PolicyWalk::new(Roots::with_source(source, target)?, options, policy, comparator, demand))
}

#[derive(Debug)]
pub struct PolicyWalk<P: Policy, M = StatKey, E = NoExecutionDemand> {
    roots: Roots,
    policy: P,
    comparator: M,
    demand: E,
    frames: Vec<Frame<P::Context>>,
    start: bool,
    prune_eligible: bool,
    summary: Summary,
    options: WalkOptions,
    #[cfg(feature = "parallel")]
    pub(crate) frontier: Option<Box<crate::frontier::Frontier<P::Context>>>,
    #[cfg(feature = "parallel")]
    use_frontier: bool,
}
#[derive(Debug)]
struct Frame<C> {
    dir: PathBuf,
    children: std::vec::IntoIter<Child<C>>,
    direct_ancestor: bool,
    subtree_changed: bool,
}

impl<P: Policy, M: Comparator, E: ExecutionDemand> PolicyWalk<P, M, E> {
    pub fn source_session(&self) -> &std::sync::Arc<crate::SourceSession> {
        self.roots.source_session()
    }
    #[cfg(feature = "parallel")]
    pub(crate) fn initial_context(&self) -> P::Context {
        self.policy.initial_context()
    }
    #[cfg(feature = "parallel")]
    pub(crate) fn comparator_id(&self) -> &crate::SemanticId {
        self.comparator.identity()
    }
    #[cfg(feature = "parallel")]
    pub(crate) fn next_in_pool(&mut self, pool: &rayon::ThreadPool) -> Option<Result<PreparedDirectory<P::Context>, Error>> {
        let roots = &self.roots;
        let policy = &self.policy;
        let comparator = &self.comparator;
        let demand = &self.demand;
        let frontier = self.frontier.as_mut().expect("explicit pool frontier");
        pool.install(|| frontier.next_plan_with(|dir, context| roots.inspect_policy(dir, context, crate::Execution::Sequential, policy, comparator, demand)))
    }
    fn new(roots: Roots, options: WalkOptions, policy: P, comparator: M, demand: E) -> Self {
        let summary = Summary {
            comparator: Some(comparator.identity().clone()),
            ..Summary::default()
        };
        Self {
            roots,
            policy,
            comparator,
            demand,
            frames: Vec::new(),
            start: true,
            prune_eligible: false,
            summary,
            options,
            #[cfg(feature = "parallel")]
            frontier: None,
            #[cfg(feature = "parallel")]
            use_frontier: options.execution == crate::Execution::Parallel,
        }
    }
    /// Suppress remaining paired child descent once immediately after a yield.
    /// There are no outstanding jobs; differing batches seal their children.
    pub fn prune_here(&mut self) -> bool {
        #[cfg(feature = "parallel")]
        if self.use_frontier {
            return self.frontier.as_mut().is_some_and(|f| f.prune_here());
        }
        if !self.prune_eligible {
            return false;
        }
        self.prune_eligible = false;
        let frame = self.frames.last_mut().expect("yielded frame");
        frame.children = Vec::new().into_iter();
        self.summary.pruned.push(frame.dir.clone());
        true
    }
    /// Consume committed-prefix coverage without additional I/O or callbacks.
    pub fn into_summary(mut self) -> Summary {
        #[cfg(feature = "parallel")]
        if self.use_frontier {
            return self.frontier.map_or(self.summary, |f| f.into_summary());
        }
        while !self.frames.is_empty() {
            self.finish_frame();
        }
        self.summary
    }
    fn finish_frame(&mut self) {
        let frame = self.frames.pop().expect("nonempty frames");
        if frame.subtree_changed {
            self.summary.changed_dirs.push(frame.dir);
            if let Some(parent) = self.frames.last_mut() {
                parent.subtree_changed = true;
            }
        }
    }
    fn advance(&mut self) -> Result<Option<PreparedDirectory<P::Context>>, Error> {
        loop {
            let (dir, context, direct_ancestor) = if self.start {
                self.start = false;
                (PathBuf::new(), self.policy.initial_context(), false)
            } else if let Some(frame) = self.frames.last_mut() {
                if let Some(child) = frame.children.next() {
                    (frame.dir.join(child.name), child.context, frame.direct_ancestor)
                } else {
                    self.finish_frame();
                    continue;
                }
            } else {
                self.summary.state = ScanState::Complete;
                return Ok(None);
            };
            let pair = self
                .roots
                .inspect_policy(&dir, &context, self.options.execution, &self.policy, &self.comparator, &self.demand)?;
            let changed = !pair.diff.is_empty();
            self.summary.examined_directories += 1;
            self.summary.add_coverage(pair.coverage, &pair.comparator);
            self.summary.counts.add(&pair.diff);
            if changed && !direct_ancestor {
                self.summary.topmost_divergent.push(pair.diff.dir.clone());
            }
            self.frames.push(Frame {
                dir: pair.diff.dir,
                children: pair.children.into_iter(),
                direct_ancestor: direct_ancestor || changed,
                subtree_changed: changed,
            });
            if let Some(plan) = pair.plan {
                return Ok(Some(plan));
            }
        }
    }
}
impl<P: Policy, M: Comparator, E: ExecutionDemand> Iterator for PolicyWalk<P, M, E> {
    type Item = Result<PreparedDirectory<P::Context>, Error>;
    fn next(&mut self) -> Option<Self::Item> {
        #[cfg(feature = "parallel")]
        if self.use_frontier {
            let frontier = self.frontier.get_or_insert_with(|| {
                Box::new(crate::frontier::Frontier::with_context(
                    crate::ParallelLimits::for_threads(rayon::current_num_threads()),
                    self.policy.initial_context(),
                    self.comparator.identity().clone(),
                ))
            });
            return frontier.next_plan_with(|dir, context| {
                self.roots
                    .inspect_policy(dir, context, crate::Execution::Sequential, &self.policy, &self.comparator, &self.demand)
            });
        }
        self.prune_eligible = false;
        if self.summary.state != ScanState::Incomplete {
            return None;
        }
        match self.advance() {
            Ok(Some(plan)) => {
                self.prune_eligible = true;
                Some(Ok(plan))
            }
            Ok(None) => None,
            Err(error) => {
                self.summary.state = ScanState::Failed;
                Some(Err(error))
            }
        }
    }
}
impl<P: Policy, M: Comparator, E: ExecutionDemand> FusedIterator for PolicyWalk<P, M, E> {}

#[doc(hidden)]
#[cfg(feature = "parallel-bench")]
pub fn walk_per_frame(original: impl AsRef<Path>, target: impl AsRef<Path>) -> Result<Walk, Error> {
    walk_with_options(
        original,
        target,
        WalkOptions {
            execution: crate::Execution::Parallel,
        },
    )
}
