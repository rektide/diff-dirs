use std::ffi::OsStr;
use std::iter::FusedIterator;
use std::path::{Path, PathBuf};

use diff_dirs_tree_inspect::observation::{
    Available as ObsAvailable, EarlyHints, NameAdmission, ObservationPolicy, ObservedLane,
    PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides,
    SourceObservation as ObsSource,
};

use crate::{
    Check, Comparator, Comparison, ComparisonRecipe, Demand, DirDiff, Entry, Error, Kind, LaneSpec,
    NoCheck, NoScope, Purpose, ScanState, Scope, Side, SideDemands, StatKey, Step, Summary, Visit,
    WalkOptions, Walker, WalkerConfig, WalkerError,
};

/// Construct a lazy default comparison of two existing real directory roots.
/// Source-only and target-only directories remain opaque comparison boundaries.
pub fn walk(original: impl AsRef<Path>, target: impl AsRef<Path>) -> Result<Walk, Error> {
    walk_with_options(original, target, WalkOptions::default())
}
/// Default comparison with explicit execution; contents remain lazy.
pub fn walk_with_options(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    options: WalkOptions,
) -> Result<Walk, Error> {
    walk_with_options_checked(original, target, options, NoCheck)
}
/// Legacy late-fact refusal adapter, including equal entries and structural
/// roots.
pub fn walk_checked<C: Check>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    check: C,
) -> Result<Walk<C>, Error> {
    walk_with_options_checked(original, target, WalkOptions::default(), check)
}
/// Checked compatibility comparison with explicit execution.
pub fn walk_with_options_checked<C: Check>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    options: WalkOptions,
    check: C,
) -> Result<Walk<C>, Error> {
    walk_with_options_scoped(original, target, options, check, NoScope)
}
/// Compatibility projection of early scope and late side-local checks. Public
/// differences remain baseline observations, not edited work catalogs.
pub fn walk_scoped<C: Check, S: Scope>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    check: C,
    scope: S,
) -> Result<Walk<C, S>, Error> {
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

    #[allow(unused_mut)]
    let mut config = WalkerConfig {
        execution: options.execution,
        ..WalkerConfig::default()
    };
    #[cfg(feature = "parallel")]
    if options.execution == crate::Execution::Parallel {
        config.prefetch = Some(crate::ParallelLimits::for_threads(
            rayon::current_num_threads(),
        ));
    }
    walk_with_walker_config(original, target, check, scope, config)
}

#[cfg(feature = "parallel")]
pub(crate) fn walk_with_prefetch_limits<C: Check, S: Scope>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    check: C,
    scope: S,
    limits: crate::ParallelLimits,
) -> Result<Walk<C, S>, Error> {
    let original = original.as_ref().to_path_buf();
    let target = target.as_ref().to_path_buf();
    bind_walk_root(&original, Side::Original, &check)?;
    bind_walk_root(&target, Side::Target, &check)?;
    let config = WalkerConfig {
        execution: crate::Execution::Parallel,
        prefetch: Some(limits),
        ..WalkerConfig::default()
    };
    walk_with_walker_config(original, target, check, scope, config)
}

fn walk_with_walker_config<C: Check, S: Scope>(
    original: PathBuf,
    target: PathBuf,
    check: C,
    scope: S,
    config: WalkerConfig,
) -> Result<Walk<C, S>, Error> {
    let policy = WalkPolicy {
        check,
        scope,
        original: original.clone(),
        target: target.clone(),
    };
    let walker = Walker::bind_roots_with_config(
        policy,
        &original,
        vec![LaneSpec::with_state(&target, (), WalkAcc::default())],
        config,
    )
    .map_err(walker_error_to_inspect)?;

    let summary = Summary {
        scoped: S::ENABLED,
        excluded: u64::from(matches!(
            walker.lane_outcome(0),
            Some(crate::LaneOutcome::PrunedAtRoot)
        )),
        comparator: Some(StatKey.identity().clone()),
        ..Summary::default()
    };

    Ok(Walk {
        walker,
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
        return Err(Error::NotDirectory {
            path: path.to_owned(),
        });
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
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("invalid lane {i}"),
            ),
        },
    }
}

struct WalkPolicy<C: Check, S: Scope> {
    check: C,
    scope: S,
    original: PathBuf,
    target: PathBuf,
}

impl<C: Check, S: Scope> ObservationPolicy for WalkPolicy<C, S> {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        if root.source_kind != Some(Kind::Directory) || root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new("walk requires real directory roots"));
        }
        if S::ENABLED && self.scope.at(Path::new("")) == Visit::PreserveTree {
            return Ok(RootAdmission::Prune);
        }
        Ok(RootAdmission::Enter {
            context: (),
            sides: Sides::BOTH,
        })
    }

    fn names(
        &self,
        _ctx: &(),
        parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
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

        let demands = if C::ENABLED {
            SideDemands {
                source: Demand {
                    attributes: src_k.is_some(),
                    literal_link: src_k == Some(Kind::Symlink),
                    xattrs: None,
                },
                target: Demand {
                    attributes: tgt_k.is_some(),
                    literal_link: tgt_k == Some(Kind::Symlink),
                    xattrs: None,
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

    fn validate_lane(&self, obs: &ObservedLane<'_, ()>) -> Result<(), Error> {
        // 1. Run compatibility Check callbacks original-first before unsupported failure.
        if C::ENABLED {
            for entry in obs.entries() {
                if let ObsSource::Observed(Some(src)) = entry.source
                    && let ObsAvailable::Present(meta) = src.attributes
                {
                    let path = self.original.join(entry.rel);
                    (Entry {
                        root: &self.original,
                        path: &path,
                        name: entry.name,
                        side: Side::Original,
                        purpose: Purpose::Compare,
                        metadata: meta,
                        link_target: src.literal_link.present(),
                    })
                    .check(&self.check)?;
                }
                if let Some(tgt) = entry.target
                    && let ObsAvailable::Present(meta) = tgt.attributes
                {
                    let path = self.target.join(entry.rel);
                    (Entry {
                        root: &self.target,
                        path: &path,
                        name: entry.name,
                        side: Side::Target,
                        purpose: Purpose::Compare,
                        metadata: meta,
                        link_target: tgt.literal_link.present(),
                    })
                    .check(&self.check)?;
                }
            }
        }

        // 2. Fail closed on unsupported special files in deterministic name-then-original order.
        for entry in obs.entries() {
            if matches!(
                entry.source_kind(),
                ObsSource::Observed(ObsAvailable::Present(Kind::Other))
            ) {
                return Err(Error::UnsupportedEntry {
                    path: self.original.join(entry.rel),
                });
            }
            if entry.target_kind() == ObsAvailable::Present(Kind::Other) {
                return Err(Error::UnsupportedEntry {
                    path: self.target.join(entry.rel),
                });
            }
        }
        Ok(())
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
    walker: Walker<WalkPolicy<C, S>, (), WalkAcc>,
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

                    // Classify DirDiff and Summary counters (checks + Kind::Other already validated in `WalkPolicy::validate_lane`).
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
        Error::Io {
            path,
            operation,
            source,
        } => Error::Io {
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
