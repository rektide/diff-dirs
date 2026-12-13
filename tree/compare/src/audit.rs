//! Read-only, one-tree-at-a-time coverage, including opaque diff interiors.

use std::ffi::OsStr;
use std::fmt;
use std::fs::Metadata;
use std::path::{Path, PathBuf};

use diff_dirs_tree_inspect::observation::{
    Available as ObsAvailable, EarlyHints, NameAdmission, ObservationPolicy, PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput,
    SidePresence, Sides, SourceObservation as ObsSource,
};

use crate::{Check, Demand, Entry, Error, Facts, Kind, LaneSpec, NoScope, Purpose, Scope, Side, SideDemands, Step, Visit, Visitor, Walker};

/// Successfully checked observations, including the root. Not diff counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Audit {
    pub excluded: u64,
    /// Actual special-kind observations retained late, outside normal file/link/
    /// directory comparison and mutation support. No special contents are read.
    pub retained_specials: u64,
    pub directories: u64,
    pub files: u64,
    pub symlinks: u64,
}

#[derive(Debug)]
pub struct AuditFailure {
    pub error: Error,
    /// Successfully finalized directory batches in the DFS prefix. A refused
    /// batch contributes no children, even if some of its facts were observed;
    /// an accepted directory is counted if reading its contents later fails.
    pub inspected: Audit,
}

impl fmt::Display for AuditFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for AuditFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Inspect every entry of one existing tree in native-name DFS order, without
/// writing or constructing a diff/operation plan. A root symlink is observed as
/// a leaf, never followed. The caller owns ancestor confinement and stability.
/// This is an explicit audit, not an implicit phase of checked synchronization.
pub fn audit<C: Check>(root: impl AsRef<Path>, side: Side, check: &C) -> Result<Audit, AuditFailure> {
    audit_scoped(root, side, check, &NoScope)
}

/// Read-only [`audit`] with the same pre-observation scope as paired comparison.
/// Includes participating one-sided interiors; excluded boundaries increment
/// [`Audit::excluded`] without inspecting hidden descendants. Root observation
/// still runs. This is entry validation, not a deletion plan or a certificate
/// authorizing later writes after writers resume. Callers own ancestor stability.
pub fn audit_scoped<C: Check, S: Scope>(root: impl AsRef<Path>, side: Side, check: &C, scope: &S) -> Result<Audit, AuditFailure> {
    struct AuditPolicy<'a, S: Scope> {
        side: Side,
        scope: &'a S,
    }

    impl<S: Scope> ObservationPolicy for AuditPolicy<'_, S> {
        type Context = ();

        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            let sides = match self.side {
                Side::Original => Sides::SOURCE_ONLY,
                Side::Target => Sides::TARGET_ONLY,
            };
            Ok(RootAdmission::Enter { context: (), sides })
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
            let active_kind = match self.side {
                Side::Original => match input.source_kind {
                    ObsSource::Observed(ObsAvailable::Present(k)) => Some(k),
                    _ => None,
                },
                Side::Target => input.target_kind.present(),
            };
            let demand = Demand {
                attributes: active_kind.is_some(),
                literal_link: active_kind == Some(Kind::Symlink),
            };
            let demands = match self.side {
                Side::Original => SideDemands {
                    source: demand,
                    target: Demand::NONE,
                },
                Side::Target => SideDemands {
                    source: Demand::NONE,
                    target: demand,
                },
            };
            let mut decision = ShapeDecision::omit();
            decision.demands = demands;
            if active_kind == Some(Kind::Directory) {
                let sides = match self.side {
                    Side::Original => Sides::SOURCE_ONLY,
                    Side::Target => Sides::TARGET_ONLY,
                };
                decision = decision.with_descent(sides, ());
            }
            Ok(decision)
        }
    }

    fn count_meta(meta: &Metadata, inspected: &mut Audit) {
        if meta.is_dir() {
            inspected.directories += 1;
        } else if meta.is_file() {
            inspected.files += 1;
        } else if meta.is_symlink() {
            inspected.symlinks += 1;
        } else {
            inspected.retained_specials += 1;
        }
    }

    let root = root.as_ref();
    let mut inspected = Audit::default();

    // Observe the root entry first without following symlinks.
    let root_meta = match std::fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(source) => {
            return Err(AuditFailure {
                error: Error::Io {
                    path: root.to_owned(),
                    operation: "inspect entry",
                    source,
                },
                inspected,
            });
        }
    };
    let root_link = if root_meta.is_symlink() {
        match std::fs::read_link(root) {
            Ok(p) => Some(p),
            Err(source) => {
                return Err(AuditFailure {
                    error: Error::Io {
                        path: root.to_owned(),
                        operation: "read symlink",
                        source,
                    },
                    inspected,
                });
            }
        }
    } else {
        None
    };
    if C::ENABLED
        && let Err(error) = (Entry {
            root,
            path: root,
            name: root.file_name().unwrap_or(root.as_os_str()),
            side,
            purpose: Purpose::Audit,
            metadata: &root_meta,
            link_target: root_link.as_deref(),
        })
        .check(check)
    {
        return Err(AuditFailure { error, inspected });
    }
    count_meta(&root_meta, &mut inspected);
    if !root_meta.is_dir() {
        return Ok(inspected);
    }

    let mut walker = match Walker::bind_roots(AuditPolicy { side, scope }, root, vec![LaneSpec::new(root)]) {
        Ok(w) => w,
        Err(err) => {
            return Err(AuditFailure {
                error: match err {
                    crate::WalkerError::Observe(e) => e,
                    crate::WalkerError::Policy(e) => Error::Refused {
                        path: root.to_owned(),
                        source: Box::new(e),
                    },
                    crate::WalkerError::InvalidLane(i) => Error::Io {
                        path: root.to_owned(),
                        operation: "audit",
                        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("invalid lane {i}")),
                    },
                },
                inspected,
            });
        }
    };

    loop {
        match walker.next_step() {
            Ok(None) => return Ok(inspected),
            Err(err) => {
                return Err(AuditFailure {
                    error: match err {
                        crate::WalkerError::Observe(e) => e,
                        crate::WalkerError::Policy(e) => Error::Refused {
                            path: root.to_owned(),
                            source: Box::new(e),
                        },
                        crate::WalkerError::InvalidLane(i) => Error::Io {
                            path: root.to_owned(),
                            operation: "audit",
                            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("invalid lane {i}")),
                        },
                    },
                    inspected,
                });
            }
            Ok(Some(Step::Finish(_))) => {}
            Ok(Some(Step::Cleanup(cleanup))) => {
                let error = cleanup
                    .primary_error
                    .source
                    .as_deref()
                    .map(crate::walk::clone_inspect_error)
                    .unwrap_or_else(|| Error::Io {
                        path: root.join(&cleanup.relative),
                        operation: cleanup.primary_error.stage,
                        source: std::io::Error::other(cleanup.primary_error.message.clone()),
                    });
                return Err(AuditFailure { error, inspected });
            }
            Ok(Some(Step::Group(visit))) => {
                let obs = visit.lane(0).expect("single audit lane");
                if C::ENABLED {
                    let mut refused = None;
                    for entry in obs.entries() {
                        let side_view = match side {
                            Side::Original => match entry.source {
                                ObsSource::Observed(s) => s,
                                ObsSource::NotRequested => None,
                            },
                            Side::Target => entry.target,
                        };
                        if let Some(sv) = side_view
                            && let ObsAvailable::Present(meta) = sv.attributes
                        {
                            let path = root.join(entry.rel);
                            if let Err(error) = (Entry {
                                root,
                                path: &path,
                                name: entry.name,
                                side,
                                purpose: Purpose::Audit,
                                metadata: meta,
                                link_target: sv.literal_link.present(),
                            })
                            .check(check)
                            {
                                refused = Some(error);
                                break;
                            }
                        }
                    }
                    if let Some(error) = refused {
                        drop(visit);
                        return Err(AuditFailure { error, inspected });
                    }
                }
                inspected.excluded += obs.pruned_names() as u64;
                for entry in obs.entries() {
                    let side_view = match side {
                        Side::Original => match entry.source {
                            ObsSource::Observed(s) => s,
                            ObsSource::NotRequested => None,
                        },
                        Side::Target => entry.target,
                    };
                    if let Some(sv) = side_view
                        && let ObsAvailable::Present(meta) = sv.attributes
                    {
                        count_meta(meta, &mut inspected);
                    }
                }
                visit.commit_default();
            }
        }
    }
}

/// Read-only recursive coverage using the exact early/late action contexts.
/// Actions are never applied; finalized descent determines coverage, including
/// explicit PreserveTree. Audit deliberately supplies literal link text on both
/// sides. Counts describe successfully finalized batches, not predicted work or
/// a certificate authorizing future writes. A refused batch contributes no child
/// observations; earlier completed directory batches remain in the prefix.
pub fn audit_with_visitor<V: Visitor>(root: impl AsRef<Path>, side: Side, visitor: &V) -> Result<Audit, AuditFailure> {
    fn count(facts: &Facts, inspected: &mut Audit) {
        if facts.metadata().is_dir() {
            inspected.directories += 1;
        } else if facts.metadata().is_file() {
            inspected.files += 1;
        } else if facts.metadata().is_symlink() {
            inspected.symlinks += 1;
        } else {
            inspected.retained_specials += 1;
        }
    }
    fn visit<V: Visitor>(root: &Path, relative: &Path, side: Side, visitor: &V, inspected: &mut Audit) -> Result<(), Error> {
        let path = root.join(relative);
        let plan = crate::inspect_directory(
            root,
            root,
            relative,
            (side == Side::Original).then_some(path.as_path()),
            (side == Side::Target).then_some(path.as_path()),
            Purpose::Audit,
            visitor,
        )?;
        inspected.excluded += plan.excluded();
        for entry in plan.operations().entries() {
            count(
                if side == Side::Original {
                    entry.source().unwrap()
                } else {
                    entry.target().unwrap()
                },
                inspected,
            );
            if entry.descends() {
                visit(root, entry.relative_path(), side, visitor, inspected)?;
            }
        }
        Ok(())
    }

    let root = root.as_ref();
    let mut inspected = Audit::default();
    let result = (|| {
        let plan = crate::inspect_single_root(root, side, Purpose::Audit, visitor)?;
        let entry = plan.operations().entries().get(0).expect("root entry");
        count(
            if side == Side::Original {
                entry.source().unwrap()
            } else {
                entry.target().unwrap()
            },
            &mut inspected,
        );
        inspected.excluded += plan.excluded();
        if entry.descends() {
            visit(root, Path::new(""), side, visitor, &mut inspected)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(inspected),
        Err(error) => Err(AuditFailure { error, inspected }),
    }
}
