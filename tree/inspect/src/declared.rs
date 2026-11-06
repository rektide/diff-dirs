//! Inspect-owned direct declarations and complete target-only censuses. Pure
//! selectors lend authority; they cannot construct facts or executable batches.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use crate::acquire::{Acquire, AcquisitionCell, EntryRuntime};
use crate::prepared::LiveBinding;
use crate::selection::{native_name, normal_relative};
use crate::visitor::refusal;
use crate::*;

#[derive(Clone, Copy, Debug)]
pub struct DeclaredName<'a> {
    pub name: &'a OsStr,
    pub desired: Option<DesiredInput>,
}
#[derive(Clone, Copy, Debug)]
pub enum DeclaredNames<'a> {
    Exact(&'a [DeclaredName<'a>]),
    /// Every actual immediate target child, never a source query. A missing or
    /// non-directory containing route fails rather than becoming an empty census.
    TargetCensus,
}
#[derive(Clone, Copy, Debug)]
pub struct DeclaredRequest<'a> {
    pub relative: &'a Path,
    pub purpose: Purpose,
}
pub struct DeclaredInspection<'a, L: DeclaredSelection> {
    pub target: usize,
    pub logical_root: &'a Path,
    pub physical_directory: Option<&'a Path>,
    pub desired: ManifestId,
    pub owned: ManifestId,
    pub context: &'a L::Context,
    pub names: DeclaredNames<'a>,
    pub selection: &'a L,
}
#[derive(Clone, Copy, Debug)]
pub struct DeclaredEntryCandidate<'a> {
    pub info: BatchInfo<'a>,
    pub domain: SelectionDomain,
    pub coordinate: Coordinate<'a>,
    pub desired: Option<DesiredInput>,
    pub shape: Shape,
    /// Original observation if present. Shape distinguishes absent and NotRequested.
    pub source_early: Option<EarlyFacts>,
    /// Original target observation if present; no accessor performs I/O.
    pub target_early: Option<EarlyFacts>,
    /// NotAssessed during guard/demand; selected compatible-leaf assessment at select.
    pub comparison: Comparison,
}
#[derive(Clone, Copy, Debug)]
pub struct DeclaredRouteCandidate<'a> {
    pub info: BatchInfo<'a>,
    pub side: Side,
    pub relative: &'a Path,
    pub kind: Kind,
}
#[derive(Clone, Copy, Debug)]
pub enum DeclaredCandidate<'a> {
    Route(DeclaredRouteCandidate<'a>),
    Entry(DeclaredEntryCandidate<'a>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredChoice<C> {
    pub action: Action,
    pub install: Option<InstallAuthority>,
    pub removal: Option<RemovalAuthority>,
    pub interior: Option<Interior<C>>,
}
pub trait DeclaredSelection: Sync {
    fn comparison_recipe(&self, _: &Self::Context, at: DeclaredEntryCandidate<'_>) -> Option<crate::ComparisonRecipe> {
        self.comparator().and_then(|c| c.recipe(at.shape))
    }
    type Context: Clone + Eq + std::fmt::Debug + Send + Sync;
    fn identity(&self) -> &SemanticId;
    /// Optional compatible desired-leaf comparison; never confers ownership.
    fn comparator(&self) -> Option<&dyn Comparator> {
        None
    }
    fn context_schema(&self) -> &SemanticId {
        self.identity()
    }
    fn validate_context(&self, at: ContextSite<'_>, context: &Self::Context) -> Result<(), CheckError>;
    fn demand(&self, context: &Self::Context, at: DeclaredCandidate<'_>) -> SideDemands;
    fn check(&self, context: &Self::Context, at: DeclaredCandidate<'_>, facts: EntryFacts<'_>) -> Result<(), CheckError>;
    fn select(&self, context: &Self::Context, at: DeclaredEntryCandidate<'_>) -> Result<DeclaredChoice<Self::Context>, CheckError>;
}
static OMITTED: LazyLock<SemanticId> = LazyLock::new(|| SemanticId::new("diff-dirs.listed.not-assessed", 1, Vec::new()));

/// Finite route/lookup, guard/expectation, selection and execution-input stages.
/// All lanes return before any caller can dispatch an effect. Source positive
/// cells and original causes share within the group even with retention disabled.
pub fn inspect_declared_group<L: DeclaredSelection, E: ExecutionDemand>(
    source: &SourceSession,
    at: DeclaredRequest<'_>,
    lanes: &[DeclaredInspection<'_, L>],
    demand: &E,
    epoch: &InspectionEpoch,
    execution: Execution,
) -> Result<Vec<TargetComparison<PreparedDirectory<L::Context>>>, SharedInputError> {
    inspect_using(source, at, lanes, demand, epoch, execution, &source.physical())
}

struct Slot {
    name: OsString,
    desired: Option<DesiredInput>,
    source: Option<Arc<AcquisitionCell>>,
    target: Option<Arc<AcquisitionCell>>,
    shape: Shape,
}
impl Slot {
    fn candidate<'a>(&'a self, info: BatchInfo<'a>, domain: SelectionDomain) -> DeclaredEntryCandidate<'a> {
        DeclaredEntryCandidate {
            info,
            domain,
            coordinate: Coordinate {
                parent: info.relative,
                name: &self.name,
                structural_root: false,
            },
            desired: self.desired,
            shape: self.shape,
            source_early: self.source.as_ref().map(|side| side.hints()),
            target_early: self.target.as_ref().map(|side| side.hints()),
            comparison: Comparison::NotAssessed,
        }
    }
    fn acquire(&self, demand: SideDemands, acquire: &impl Acquire) -> Result<EntryRuntime, Arc<Error>> {
        if self.desired.is_none() && demand.source != Demand::NONE {
            return Err(Arc::new(refusal(Path::new(&self.name), "source demand for NotRequested declared input".into())));
        }
        Ok(EntryRuntime {
            terminal_comparison: None,
            paired_comparison: None,
            source: self.source.as_ref().map(|s| s.acquire(demand.source, acquire)).transpose()?,
            target: self.target.as_ref().map(|s| s.acquire(demand.target, acquire)).transpose()?,
            demand,
        })
    }
}
type Lookup = Result<Option<Arc<AcquisitionCell>>, Arc<Error>>;

#[allow(clippy::too_many_arguments)]
fn inspect_using<L: DeclaredSelection, E: ExecutionDemand>(
    source: &SourceSession,
    at: DeclaredRequest<'_>,
    lanes: &[DeclaredInspection<'_, L>],
    demand: &E,
    epoch: &InspectionEpoch,
    execution: Execution,
    acquire: &impl Acquire,
) -> Result<Vec<TargetComparison<PreparedDirectory<L::Context>>>, SharedInputError> {
    if !normal_relative(at.relative) {
        return Err(SharedInputError::InvalidDirectory(at.relative.to_owned()));
    }
    if lanes.windows(2).any(|w| w[0].target >= w[1].target) {
        return Err(SharedInputError::UnorderedTargets);
    }
    for lane in lanes {
        if !manifest_valid(lane.desired) || !manifest_valid(lane.owned) {
            return Err(SharedInputError::InvalidDeclared("unsupported manifest version or platform"));
        }
        if let DeclaredNames::Exact(names) = lane.names
            && (names.iter().any(|n| !native_name(n.name)) || names.windows(2).any(|w| w[0].name.as_encoded_bytes() >= w[1].name.as_encoded_bytes()))
        {
            return Err(SharedInputError::InvalidDeclared("declared names must be ordered distinct native basenames"));
        }
        if let DeclaredNames::Exact(names) = lane.names
            && names.iter().any(|n| matches!(n.desired, Some(DesiredInput::Leaf { expected: LeafExpectation::Exact { kind, executable: Some(_) }, .. }) if kind != LeafKind::RegularFile || !cfg!(unix))) {
            return Err(SharedInputError::InvalidDeclared("unsupported executable expectation"));
        }
    }
    // Lazy checkout: an O-only/census group does not even enter the source cache.
    let needs_source = lanes
        .iter()
        .any(|l| matches!(l.names, DeclaredNames::Exact(n) if n.iter().any(|n| n.desired.is_some())));
    let lease = needs_source.then(|| source.checkout(at.relative, SourceWork::Declared));
    let mut shared: HashMap<OsString, Lookup> = HashMap::new();
    let scratch = crate::recipe_acquire::Scratch::default();
    let mut staged = Vec::with_capacity(lanes.len());
    for lane in lanes {
        let info = BatchInfo {
            source_root: source.root(),
            target_root: lane.logical_root,
            relative: at.relative,
            structural_root: false,
            purpose: at.purpose,
        };
        let error = |cause| Arc::new(refusal(&lane.logical_root.join(at.relative), cause));
        let slots = (|| {
            lane.selection
                .validate_context(
                    ContextSite {
                        relative: at.relative,
                        structural_root: false,
                        role: None,
                    },
                    lane.context,
                )
                .map_err(error)?;
            let requested = matches!(lane.names, DeclaredNames::Exact(n) if n.iter().any(|n| n.desired.is_some()));
            if requested {
                guard_routes(source.root(), &source.root().join(at.relative), Side::Original, false, info, lane, epoch)?;
            }
            let target_present = if let Some(path) = lane.physical_directory {
                guard_routes(
                    lane.logical_root,
                    path,
                    Side::Target,
                    matches!(lane.names, DeclaredNames::Exact(_)),
                    info,
                    lane,
                    epoch,
                )?
            } else {
                if matches!(lane.names, DeclaredNames::TargetCensus) {
                    return Err(error("census requires a real target route".into()));
                }
                false
            };
            let target_parent = lane.physical_directory.filter(|_| target_present);
            let mut slots = Vec::new();
            match lane.names {
                DeclaredNames::Exact(names) => {
                    for name in names {
                        let s = if name.desired.is_some() {
                            shared
                                .entry(name.name.to_owned())
                                .or_insert_with(|| lease.as_ref().unwrap().lookup(&source.root().join(at.relative), name.name, acquire, epoch))
                                .clone()?
                        } else {
                            None
                        };
                        let sk = s.as_ref().map(|s| s.kind(acquire).map(|(k, _)| k)).transpose()?;
                        let t = target_parent
                            .map(|parent| lookup(&parent.join(name.name), acquire, epoch))
                            .transpose()?
                            .flatten();
                        let tk = t.as_ref().map(|s| s.kind(acquire).map(|(k, _)| k)).transpose()?;
                        slots.push(Slot {
                            name: name.name.to_owned(),
                            desired: name.desired,
                            source: s,
                            target: t,
                            shape: Shape {
                                source: if name.desired.is_some() {
                                    sk.map_or(SourceObservation::Absent, SourceObservation::Present)
                                } else {
                                    SourceObservation::NotRequested
                                },
                                target: tk,
                            },
                        });
                    }
                }
                DeclaredNames::TargetCensus => {
                    let parent = target_parent.expect("census route admitted");
                    let mut entries = acquire.list(parent).map_err(Arc::new)?;
                    entries.sort_unstable_by(|a, b| a.name().as_encoded_bytes().cmp(b.name().as_encoded_bytes()));
                    if entries.windows(2).any(|w| w[0].name() == w[1].name()) {
                        return Err(error("duplicate target census name".into()));
                    }
                    for entry in entries {
                        let name = entry.file_name();
                        let target = Arc::new(AcquisitionCell::listed(entry));
                        let kind = target.kind(acquire)?.0;
                        slots.push(Slot {
                            name,
                            desired: None,
                            source: None,
                            target: Some(target),
                            shape: Shape {
                                source: SourceObservation::NotRequested,
                                target: Some(kind),
                            },
                        });
                    }
                }
            }
            Ok(slots)
        })();
        staged.push(slots);
    }
    // No per-lane combined FULL acquisition: optional peer failures must remain
    // independently masked. Shared cells intern each individual fact outcome.
    let mut selected = Vec::with_capacity(lanes.len());
    for (lane, slots) in lanes.iter().zip(staged) {
        let info = BatchInfo {
            source_root: source.root(),
            target_root: lane.logical_root,
            relative: at.relative,
            structural_root: false,
            purpose: at.purpose,
        };
        let domain = SelectionDomain::Listed {
            desired: lane.desired,
            owned: lane.owned,
        };
        let error = |cause| Arc::new(refusal(&lane.logical_root.join(at.relative), cause));
        let result = slots.and_then(|slots| {
            let recipes: Vec<_> = slots
                .iter()
                .map(|s| {
                    if comparable(s) {
                        lane.selection.comparison_recipe(lane.context, s.candidate(info, domain))
                    } else {
                        None
                    }
                })
                .collect();
            let masks: Vec<_> = slots
                .iter()
                .map(|s| lane.selection.demand(lane.context, DeclaredCandidate::Entry(s.candidate(info, domain))))
                .collect();
            let mut facts =
                crate::visitor::shared::indexed_map(&slots.iter().zip(&masks).zip(&recipes).collect::<Vec<_>>(), execution, |((s, mask), recipe)| {
                    s.acquire(
                        mask.union(expectation_demand(s.desired))
                            .union(recipe.map_or_else(|| comparison_demand(lane.selection.comparator(), s), |r| r.demand(s.shape))),
                        acquire,
                    )
                })
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?;
            let mut entries = Vec::with_capacity(slots.len());
            for (((slot, mask), facts), recipe) in slots.iter().zip(&masks).zip(&mut facts).zip(&recipes) {
                let mut candidate = slot.candidate(info, domain);
                let entry_error = |cause: CheckError| match cause.downcast::<Error>() {
                    Ok(error) => Arc::new(*error),
                    Err(cause) => Arc::new(refusal(&lane.logical_root.join(at.relative).join(&slot.name), cause)),
                };
                check_expectation(slot.desired, facts, &source.root().join(at.relative).join(&slot.name))?;
                lane.selection
                    .check(lane.context, DeclaredCandidate::Entry(candidate), facts.masked(*mask))
                    .map_err(entry_error)?;
                if let Some(recipe) = recipe {
                    candidate.comparison = crate::recipe_acquire::assess(
                        *recipe,
                        slot.shape,
                        facts,
                        slot.source.as_ref().unwrap(),
                        slot.target.as_ref().unwrap(),
                        &scratch,
                        &source.root().join(at.relative).join(&slot.name),
                        &lane.logical_root.join(at.relative).join(&slot.name),
                        acquire,
                    )?;
                } else if let Some(comparator) = lane.selection.comparator()
                    && comparable(slot)
                {
                    let input = ComparisonInput {
                        shape: slot.shape,
                        facts: facts.masked(comparator.demand(slot.shape)),
                        source_path: &source.root().join(at.relative).join(&slot.name),
                        target_path: &lane.logical_root.join(at.relative).join(&slot.name),
                    };
                    #[cfg(feature = "phase-diagnostics")]
                    let compared = crate::phase::worker(source.phases())
                        .map(|phases| {
                            crate::phase::dispatch_denominators(&phases, slot.shape);
                            comparator.compare_with_phases(input, &phases)
                        })
                        .unwrap_or_else(|| comparator.compare(input));
                    #[cfg(not(feature = "phase-diagnostics"))]
                    let compared = comparator.compare(input);
                    candidate.comparison = compared.map_err(entry_error)?;
                    if candidate.comparison == Comparison::NotAssessed {
                        return Err(entry_error("comparator returned NotAssessed for requested comparison".into()));
                    }
                } else {
                    #[cfg(feature = "phase-diagnostics")]
                    if let Some(phases) = source.phases() {
                        phases.denominator_omitted_comparison();
                    }
                }
                let choice = lane.selection.select(lane.context, candidate).map_err(entry_error)?;
                if let Some(interior) = &choice.interior {
                    lane.selection
                        .validate_context(
                            ContextSite {
                                relative: &at.relative.join(&slot.name),
                                structural_root: false,
                                role: Some(interior.role),
                            },
                            &interior.context,
                        )
                        .map_err(entry_error)?;
                }
                entries.push(EntryParts {
                    name: slot.name.clone(),
                    entry: EntrySelection {
                        comparison_recipe: *recipe,
                        source: slot.shape.source,
                        target: slot.shape.target,
                        comparison: candidate.comparison,
                        baseline: crate::selection::baseline_at(slot.shape, candidate.comparison, false),
                        desired: slot.desired,
                        action: choice.action,
                        install: choice.install,
                        removal: choice.removal,
                        interior: choice.interior,
                    },
                });
            }
            let selection = DirectorySelection::from_parts(SelectionParts {
                relative: at.relative.to_owned(),
                purpose: at.purpose,
                structural_root: false,
                domain,
                input_context: lane.context.clone(),
                policy: lane.selection.identity().clone(),
                context_schema: lane.selection.context_schema().clone(),
                comparator: lane.selection.comparator().map_or_else(|| OMITTED.clone(), |c| c.identity().clone()),
                scoped: true,
                root_excluded: false,
                excluded_names: Vec::new(),
                entries,
            })
            .map_err(|e| error(Box::new(e)))?;
            Ok((slots, facts, Arc::new(selection)))
        });
        selected.push(result);
    }
    Ok(lanes
        .iter()
        .zip(selected)
        .map(|(lane, result)| TargetComparison {
            target: lane.target,
            outcome: result.and_then(|(slots, mut facts, selected)| {
                for (i, slot) in slots.iter().enumerate() {
                    let extra = demand.for_entry(selected.entry(SlotId(i)));
                    let mut enriched = slot.acquire(facts[i].demand.union(extra), acquire)?;
                    enriched.retain_comparison(&facts[i]);
                    facts[i] = enriched;
                    // Current lookup/listing observations may seed target routes. A
                    // retained source fact cannot certify a later call's route.
                    if let (Some(parent), Some(target)) = (lane.physical_directory, &facts[i].target)
                        && let Some(metadata) = &target.attributes
                    {
                        epoch.acquired_directory(&parent.join(&slot.name), metadata)?;
                    }
                }
                Ok(PreparedDirectory {
                    selected,
                    facts,
                    binding: LiveBinding {
                        source: source.root().to_owned(),
                        target: lane.logical_root.to_owned(),
                        generation: source.generation(),
                    },
                })
            }),
        })
        .collect())
}

fn comparable(slot: &Slot) -> bool {
    matches!(slot.desired, Some(DesiredInput::Leaf { .. }))
        && slot.shape.source.kind().is_some_and(Kind::is_leaf)
        && slot.shape.source.kind() == slot.shape.target
}
fn comparison_demand(comparator: Option<&dyn Comparator>, slot: &Slot) -> SideDemands {
    comparator
        .filter(|_| comparable(slot))
        .map_or_else(SideDemands::default, |c| c.demand(slot.shape))
}

pub(crate) fn manifest_valid(id: ManifestId) -> bool {
    cfg!(any(unix, windows)) && id.version == 1 && id.platform == if cfg!(windows) { NativePlatform::Windows } else { NativePlatform::Unix }
}
fn lookup(path: &Path, acquire: &impl Acquire, epoch: &InspectionEpoch) -> Lookup {
    match acquire.path_metadata(path) {
        Ok(metadata) => {
            epoch.acquired_directory(path, &metadata)?;
            Ok(Some(Arc::new(AcquisitionCell::lookup(path.to_owned(), Arc::new(metadata)))))
        }
        Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Arc::new(error)),
    }
}

#[allow(clippy::too_many_arguments)]
fn guard_routes<L: DeclaredSelection>(
    root: &Path,
    path: &Path,
    side: Side,
    missing: bool,
    info: BatchInfo<'_>,
    lane: &DeclaredInspection<'_, L>,
    epoch: &InspectionEpoch,
) -> Result<bool, Arc<Error>> {
    let error = |cause| Arc::new(refusal(path, cause));
    // Logical and private routes differ during staging. A private empty target
    // has no observed route; Some always names a real bound-root descendant.
    let relative = path.strip_prefix(root).map_err(|_| error("declared route is outside logical root".into()))?;
    let mut prefix = root.to_owned();
    let mut rel = PathBuf::new();
    for component in std::iter::once(None).chain(relative.components().map(Some)) {
        if let Some(component) = component {
            prefix.push(component);
            rel.push(component);
        }
        let metadata = match epoch.directory(&prefix) {
            Ok(metadata) => metadata,
            Err(e) if missing && matches!(e.as_ref(), Error::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound) => return Ok(false),
            Err(e) => return Err(e),
        };
        let candidate = DeclaredCandidate::Route(DeclaredRouteCandidate {
            info,
            side,
            relative: &rel,
            kind: Kind::Directory,
        });
        let masks = lane.selection.demand(lane.context, candidate);
        let (own, other) = if side == Side::Original {
            (masks.source, masks.target)
        } else {
            (masks.target, masks.source)
        };
        if other != Demand::NONE || own.literal_link {
            return Err(error("route demand must name only its directory side attributes".into()));
        }
        let facts = SideFacts {
            comparison: Available::NotRequested,
            early: EarlyFacts::from_acquired_metadata(&metadata),
            kind: Kind::Directory,
            origin: FactOrigin::AcquiredMetadata,
            attributes: if own.attributes {
                Available::Known(metadata.as_ref())
            } else {
                Available::NotRequested
            },
            literal_link: Available::NotRequested,
        };
        lane.selection
            .check(
                lane.context,
                candidate,
                EntryFacts {
                    terminal_comparison: Available::NotRequested,
                    paired_comparison: Available::NotRequested,
                    source: (side == Side::Original).then_some(facts),
                    target: (side == Side::Target).then_some(facts),
                },
            )
            .map_err(error)?;
    }
    Ok(true)
}
fn expectation_demand(desired: Option<DesiredInput>) -> SideDemands {
    SideDemands {
        source: Demand {
            attributes: matches!(
                desired,
                Some(DesiredInput::Leaf {
                    expected: LeafExpectation::Exact { executable: Some(_), .. },
                    ..
                })
            ),
            literal_link: false,
        },
        target: Demand::NONE,
    }
}
fn check_expectation(desired: Option<DesiredInput>, facts: &EntryRuntime, path: &Path) -> Result<(), Arc<Error>> {
    let Some(desired) = desired else {
        return Ok(());
    };
    let failure = |message: &'static str| Arc::new(refusal(path, message.into()));
    let Some(source) = &facts.source else {
        return Err(failure("declared source obligation is missing"));
    };
    let valid = match desired {
        DesiredInput::Directory { .. } => source.kind == Kind::Directory,
        DesiredInput::Leaf {
            expected: LeafExpectation::SupportedLeaf,
            ..
        } => source.kind.is_leaf(),
        DesiredInput::Leaf {
            expected: LeafExpectation::Exact { kind, executable },
            ..
        } => {
            if executable.is_some() && (kind != LeafKind::RegularFile || !cfg!(unix)) {
                return Err(failure("unsupported executable expectation"));
            }
            let valid = source.kind
                == match kind {
                    LeafKind::RegularFile => Kind::File,
                    LeafKind::Symlink => Kind::Symlink,
                };
            #[cfg(unix)]
            if valid && let Some(expected) = executable {
                use std::os::unix::fs::PermissionsExt;
                if (source.attributes.as_ref().unwrap().permissions().mode() & 0o111 != 0) != expected {
                    return Err(failure("declared source executable expectation mismatch"));
                }
            }
            valid
        }
    };
    if valid {
        Ok(())
    } else {
        Err(failure("declared source kind expectation mismatch"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixture, file};
    fn id(value: u8) -> ManifestId {
        ManifestId {
            version: 1,
            platform: if cfg!(windows) { NativePlatform::Windows } else { NativePlatform::Unix },
            digest: [value; 32],
        }
    }
    struct Select {
        link: bool,
    }
    impl DeclaredSelection for Select {
        type Context = ();
        fn identity(&self) -> &SemanticId {
            &OMITTED
        }
        fn validate_context(&self, _: ContextSite<'_>, _: &()) -> Result<(), CheckError> {
            Ok(())
        }
        fn demand(&self, _: &(), at: DeclaredCandidate<'_>) -> SideDemands {
            let mut demand = SideDemands::default();
            if matches!(at, DeclaredCandidate::Entry(e) if e.desired.is_some()) {
                demand.source.literal_link = self.link;
            }
            demand
        }
        fn check(&self, _: &(), at: DeclaredCandidate<'_>, facts: EntryFacts<'_>) -> Result<(), CheckError> {
            if let DeclaredCandidate::Entry(entry) = at {
                assert_eq!(entry.source_early, facts.source.map(|s| s.early));
                assert_eq!(entry.target_early, facts.target.map(|s| s.early));
                if entry.desired.is_none() {
                    assert!(facts.source.is_none());
                    assert_eq!(entry.shape.source, SourceObservation::NotRequested);
                }
                if !self.link {
                    assert!(facts.source.is_none_or(|s| s.literal_link == Available::NotRequested));
                }
            }
            Ok(())
        }
        fn select(&self, _: &(), at: DeclaredEntryCandidate<'_>) -> Result<DeclaredChoice<()>, CheckError> {
            let removal = (at.desired.is_none()).then_some(RemovalAuthority::OwnedLeaf { owned: id(2), leaf: LeafId(0) });
            Ok(DeclaredChoice {
                action: if at.desired.is_some() {
                    Action::InstallLeaf
                } else if at.shape.target.is_some() {
                    Action::RemoveLeaf
                } else {
                    Action::ConfirmAbsent
                },
                install: at.desired.map(|_| InstallAuthority {
                    intent: InstallIntent::Renew,
                    destination: DestinationGrant::AbsentOnly,
                }),
                removal,
                interior: None,
            })
        }
    }
    fn lane<'a>(target: usize, root: &'a Path, path: Option<&'a Path>, names: DeclaredNames<'a>, selector: &'a Select) -> DeclaredInspection<'a, Select> {
        DeclaredInspection {
            target,
            logical_root: root,
            physical_directory: path,
            desired: id(1),
            owned: id(2),
            context: &(),
            names,
            selection: selector,
        }
    }
    fn desired(expected: LeafExpectation) -> Option<DesiredInput> {
        Some(DesiredInput::Leaf { leaf: LeafId(0), expected })
    }
    struct RetainRecipe(ComparisonRecipe);
    impl DeclaredSelection for RetainRecipe {
        type Context = ();
        fn identity(&self) -> &SemanticId {
            &OMITTED
        }
        fn comparison_recipe(&self, _: &(), _: DeclaredEntryCandidate<'_>) -> Option<ComparisonRecipe> {
            Some(self.0)
        }
        fn validate_context(&self, _: ContextSite<'_>, _: &()) -> Result<(), CheckError> {
            Ok(())
        }
        fn demand(&self, _: &(), _: DeclaredCandidate<'_>) -> SideDemands {
            SideDemands::default()
        }
        fn check(&self, _: &(), _: DeclaredCandidate<'_>, facts: EntryFacts<'_>) -> Result<(), CheckError> {
            assert!(matches!(facts.terminal_comparison, Available::NotRequested));
            Ok(())
        }
        fn select(&self, _: &(), at: DeclaredEntryCandidate<'_>) -> Result<DeclaredChoice<()>, CheckError> {
            let renew = at.comparison != Comparison::Equal;
            Ok(DeclaredChoice {
                action: if renew { Action::InstallLeaf } else { Action::KeepLeaf },
                install: renew.then_some(InstallAuthority {
                    intent: InstallIntent::Renew,
                    destination: DestinationGrant::ReplaceLeaf,
                }),
                removal: renew.then_some(RemovalAuthority::OwnedLeaf { owned: id(2), leaf: LeafId(0) }),
                interior: None,
            })
        }
    }
    fn recipe_probe(source: &SourceSession, target: &Path, recipe: ComparisonRecipe, acquire: &impl Acquire) -> PreparedDirectory<()> {
        recipe_probes(source, target, &[recipe], acquire).pop().unwrap()
    }
    fn recipe_probes(source: &SourceSession, target: &Path, recipes: &[ComparisonRecipe], acquire: &impl Acquire) -> Vec<PreparedDirectory<()>> {
        let names = [DeclaredName {
            name: OsStr::new("entry"),
            desired: desired(LeafExpectation::SupportedLeaf),
        }];
        let selectors: Vec<_> = recipes.iter().copied().map(RetainRecipe).collect();
        let lanes: Vec<_> = selectors
            .iter()
            .enumerate()
            .map(|(index, selector)| DeclaredInspection {
                target: index,
                logical_root: target,
                physical_directory: Some(target),
                desired: id(1),
                owned: id(2),
                context: &(),
                names: DeclaredNames::Exact(&names),
                selection: selector,
            })
            .collect();
        inspect_using(
            source,
            DeclaredRequest {
                relative: Path::new(""),
                purpose: Purpose::Compare,
            },
            &lanes,
            &crate::recipe_tests::ComparisonEnrichment,
            &InspectionEpoch::new(),
            Execution::Sequential,
            acquire,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.outcome.unwrap())
        .collect()
    }
    #[cfg(feature = "file-comparison")]
    #[test]
    fn declared_complete_contents_require_actual_eof_including_empty_files() {
        let f = Fixture::new();
        for len in [0, 7, 100000] {
            f.both_file("entry", &vec![9; len]);
            for check in [ContentCheck::SampledHash(SampleBytes::KIB16), ContentCheck::FullHash, ContentCheck::ExactBytes] {
                for faulty_side in [None, Some(&f.original), Some(&f.target)] {
                    let source = SourceSession::new(&f.original);
                    let mut count = crate::recipe_tests::Count::new(source.resources());
                    if let Some(root) = faulty_side {
                        count.extra_eof(root.join("entry"), 0);
                    }
                    let p = recipe_probe(&source, &f.target, ComparisonRecipe::content_hash().with_content(check), &count);
                    crate::recipe_tests::assert_recipe_parity(&p);
                    assert_eq!(
                        p.selection().entry(SlotId(0)).comparison,
                        if faulty_side.is_some() {
                            Comparison::Unresolved {
                                code: diff_dirs_tree_observe::file::OBSERVED_CHANGE,
                            }
                        } else {
                            Comparison::Equal
                        },
                        "{len} {check:?} {faulty_side:?}"
                    );
                    assert_eq!(count.lists.load(std::sync::atomic::Ordering::Relaxed), 0);
                }
            }
        }
    }
    #[cfg(not(feature = "file-comparison"))]
    #[test]
    fn disabled_declared_terminal_evidence_replays_without_witnesses() {
        let f = Fixture::new();
        f.both_file("entry", b"same");
        for recipe in crate::recipe_tests::heavy_recipes() {
            let source = SourceSession::new(&f.original);
            let count = crate::recipe_tests::Count::new(source.resources());
            let p = recipe_probe(&source, &f.target, recipe, &count);
            crate::recipe_tests::assert_recipe_parity(&p);
            assert_eq!(
                p.selection().entry(SlotId(0)).comparison,
                Comparison::Unsupported {
                    code: diff_dirs_tree_observe::file::BACKEND_UNAVAILABLE
                }
            );
            assert!(matches!(p.facts(SlotId(0)).source.unwrap().comparison, Available::NotRequested));
            assert_eq!(count.lists.load(std::sync::atomic::Ordering::Relaxed), 0);
        }
    }
    #[cfg(feature = "file-comparison")]
    #[test]
    fn declared_terminal_capability_binding_and_instability_replay_and_remain_lane_local() {
        use crate::recipe_tests::{Count, TerminalFault as F, assert_recipe_parity, heavy_recipes};
        use std::sync::atomic::Ordering;
        for recipe in heavy_recipes() {
            for fault in [
                F::OpenUnsupported,
                F::OpenChanged,
                F::BindingUnsupported,
                F::BindingUnresolved,
                F::Domain,
                F::VerifyChanged,
                F::FinalNameAbsent,
            ] {
                for target_side in [false, true] {
                    let f = Fixture::new();
                    f.both_file("entry", &vec![7; 100000]);
                    let source = SourceSession::new(&f.original);
                    let mut count = Count::new(source.resources());
                    count.fault(if target_side { f.target.join("entry") } else { f.original.join("entry") }, fault);
                    let p = recipe_probes(&source, &f.target, &[recipe, ComparisonRecipe::stat(StatChecks::SIZE)], &count);
                    for p in &p {
                        assert_recipe_parity(p);
                    }
                    assert_eq!(
                        p[0].selection().entry(SlotId(0)).comparison,
                        fault.expected(recipe),
                        "{recipe:?} {fault:?} {target_side}"
                    );
                    assert_eq!(p[1].selection().entry(SlotId(0)).comparison, Comparison::Equal);
                    assert!(matches!(p[1].facts(SlotId(0)).terminal_comparison, Available::NotRequested));
                    assert!(matches!(p[1].facts(SlotId(0)).source.unwrap().comparison, Available::NotRequested));
                    assert_eq!(count.lists.load(Ordering::Relaxed), 0);
                    match fault {
                        F::OpenUnsupported | F::OpenChanged => {
                            assert_eq!(count.opens.load(Ordering::Relaxed), if target_side { 2 } else { 1 });
                            assert_eq!(count.pages.load(Ordering::Relaxed), 0);
                            assert_eq!(count.bytes(&f.original.join("entry")) + count.bytes(&f.target.join("entry")), 0);
                        }
                        F::BindingUnsupported | F::BindingUnresolved | F::Domain if recipe.layout().is_some() => {
                            assert_eq!(count.pages.load(Ordering::Relaxed), 0);
                            assert_eq!(count.bytes(&f.original.join("entry")) + count.bytes(&f.target.join("entry")), 0);
                        }
                        _ => (),
                    }
                }
            }
        }
    }
    #[cfg(feature = "file-comparison")]
    #[test]
    fn declared_source_binding_change_does_not_reuse_layout_or_invent_target_evidence() {
        use crate::recipe_tests::{Count, TerminalFault as F, assert_recipe_parity};
        let f = Fixture::new();
        f.both_file("entry", &vec![7; 100000]);
        for recipe in [
            ComparisonRecipe::layout_hash(),
            ComparisonRecipe::layout_hash().with_layout(LayoutCheck::FullHash),
            ComparisonRecipe::direct_layout(),
        ] {
            let source = SourceSession::new(&f.original);
            let mut count = Count::new(source.resources());
            count.fault(f.original.join("entry"), F::BindingChangedOnReuse);
            let p = recipe_probes(&source, &f.target, &[recipe, recipe], &count);
            for p in &p {
                assert_recipe_parity(p);
            }
            assert_eq!(p[0].selection().entry(SlotId(0)).comparison, Comparison::Equal);
            assert_eq!(p[1].selection().entry(SlotId(0)).comparison, F::BindingChangedOnReuse.expected(recipe));
            assert!(p[1].facts(SlotId(0)).target.unwrap().comparison.known().unwrap().layout_binding.is_none());
            assert_eq!(count.pages.load(std::sync::atomic::Ordering::Relaxed), 2);
            assert_eq!(count.lists.load(std::sync::atomic::Ordering::Relaxed), 0);
        }
    }
    #[test]
    fn missing_both_wrong_kind_and_executable_are_real_obligation_failures() {
        let f = Fixture::new();
        let source = SourceSession::new(&f.original);
        let selector = Select { link: false };
        let at = DeclaredRequest {
            relative: Path::new(""),
            purpose: Purpose::Copy,
        };
        for expected in [
            LeafExpectation::SupportedLeaf,
            LeafExpectation::Exact {
                kind: LeafKind::Symlink,
                executable: None,
            },
        ] {
            let names = [DeclaredName {
                name: OsStr::new("required"),
                desired: desired(expected),
            }];
            assert!(
                inspect_declared_group(
                    &source,
                    at,
                    &[lane(0, &f.target, Some(&f.target), DeclaredNames::Exact(&names), &selector)],
                    &NoExecutionDemand,
                    &InspectionEpoch::new(),
                    Execution::Sequential
                )
                .unwrap()[0]
                    .outcome
                    .is_err()
            );
        }
        file(&f.original.join("required"), b"real donor");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(f.original.join("required"), std::fs::Permissions::from_mode(0o644)).unwrap();
            let names = [DeclaredName {
                name: OsStr::new("required"),
                desired: desired(LeafExpectation::Exact {
                    kind: LeafKind::RegularFile,
                    executable: Some(true),
                }),
            }];
            assert!(
                inspect_declared_group(
                    &source,
                    at,
                    &[lane(0, &f.target, Some(&f.target), DeclaredNames::Exact(&names), &selector)],
                    &NoExecutionDemand,
                    &InspectionEpoch::new(),
                    Execution::Sequential
                )
                .unwrap()[0]
                    .outcome
                    .is_err()
            );
        }
        assert_eq!(source.diagnostics().declared.listings, 0);
    }
    #[test]
    fn o_only_and_census_do_not_admit_source_even_with_desired_peer() {
        let f = Fixture::new();
        file(&f.target.join("entry"), b"owned");
        let source = SourceSession::new(f.original.join("inaccessible-unrelated-root"));
        let selector = Select { link: false };
        let old = [DeclaredName {
            name: OsStr::new("entry"),
            desired: None,
        }];
        let new = [DeclaredName {
            name: OsStr::new("entry"),
            desired: desired(LeafExpectation::SupportedLeaf),
        }];
        let outcomes = inspect_declared_group(
            &source,
            DeclaredRequest {
                relative: Path::new(""),
                purpose: Purpose::Remove,
            },
            &[
                lane(0, &f.target, Some(&f.target), DeclaredNames::Exact(&old), &selector),
                lane(1, &f.target, Some(&f.target), DeclaredNames::Exact(&new), &selector),
                lane(2, &f.target, Some(&f.target), DeclaredNames::TargetCensus, &selector),
            ],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap();
        assert!(outcomes[0].outcome.is_ok());
        assert!(outcomes[1].outcome.is_err());
        assert!(outcomes[2].outcome.is_ok());
        let exact = outcomes[0].outcome.as_ref().unwrap().facts(SlotId(0));
        let census = outcomes[2].outcome.as_ref().unwrap().facts(SlotId(0));
        assert!(exact.source.is_none() && census.source.is_none());
        assert_eq!(exact.target.unwrap().early.origin(), FactOrigin::AcquiredMetadata);
        assert_eq!(census.target.unwrap().early.origin(), FactOrigin::Listing);
        assert_eq!(
            outcomes[2].outcome.as_ref().unwrap().selection().entry(SlotId(0)).shape().source,
            SourceObservation::NotRequested
        );
        assert_eq!(source.diagnostics().declared.metadata_acquisitions, 0);
        assert_eq!(source.diagnostics().declared.listings, 0);
    }
    #[test]
    fn grouped_lookup_once_sparse_cache_then_complete_physical_union() {
        let f = Fixture::new();
        file(&f.original.join("entry"), b"required");
        file(&f.original.join("unlisted"), b"not declared");
        let source = SourceSession::new(&f.original);
        let selector = Select { link: false };
        let names = [DeclaredName {
            name: OsStr::new("entry"),
            desired: desired(LeafExpectation::SupportedLeaf),
        }];
        let at = DeclaredRequest {
            relative: Path::new(""),
            purpose: Purpose::Copy,
        };
        let lanes = [
            lane(0, &f.target, Some(&f.target), DeclaredNames::Exact(&names), &selector),
            lane(1, &f.target, None, DeclaredNames::Exact(&names), &selector),
        ];
        let outcomes = inspect_declared_group(&source, at, &lanes, &NoExecutionDemand, &InspectionEpoch::new(), Execution::Sequential).unwrap();
        for outcome in &outcomes {
            let facts = outcome.outcome.as_ref().unwrap().facts(SlotId(0));
            assert_eq!(facts.source.unwrap().early.origin(), FactOrigin::AcquiredMetadata);
            assert!(facts.target.is_none());
        }
        assert_eq!(source.diagnostics().declared.metadata_acquisitions, 1);
        assert_eq!(source.diagnostics().declared.listings, 0);
        let mut outcomes = inspect_group(
            &source,
            DirectoryRequest {
                relative: Path::new(""),
                source_directory: Some(&f.original),
                purpose: Purpose::Compare,
                admission: DirectoryAdmission::AlreadyAdmitted,
            },
            &[TargetInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                context: &(),
                policy: &Mirror,
                comparator: &StatKey,
            }],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap();
        let prepared = outcomes.pop().unwrap().outcome.unwrap();
        assert_eq!(
            prepared.selection().entries().map(|e| e.name().to_str().unwrap()).collect::<Vec<_>>(),
            ["entry", "unlisted"]
        );
        assert_eq!(source.diagnostics().paired.listings, 1);
        assert_eq!(source.diagnostics().paired.cache_hits, 0);
    }
    #[test]
    fn exact_lookup_reuses_the_original_listing_hints_after_stronger_acquisition() {
        let f = Fixture::new();
        file(&f.original.join("entry"), b"source");
        let source = SourceSession::new(&f.original);
        let mut listed = inspect_group(
            &source,
            DirectoryRequest {
                relative: Path::new(""),
                source_directory: Some(&f.original),
                purpose: Purpose::Compare,
                admission: DirectoryAdmission::AlreadyAdmitted,
            },
            &[TargetInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                context: &(),
                policy: &Mirror,
                comparator: &StatKey,
            }],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap();
        let original = listed.pop().unwrap().outcome.unwrap().facts(SlotId(0)).source.unwrap().early;
        assert_eq!(original.origin(), FactOrigin::Listing);
        let names = [DeclaredName {
            name: OsStr::new("entry"),
            desired: desired(LeafExpectation::SupportedLeaf),
        }];
        let selector = Select { link: false };
        let outcomes = inspect_declared_group(
            &source,
            DeclaredRequest {
                relative: Path::new(""),
                purpose: Purpose::Copy,
            },
            &[lane(0, &f.target, None, DeclaredNames::Exact(&names), &selector)],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap();
        assert_eq!(outcomes[0].outcome.as_ref().unwrap().facts(SlotId(0)).source.unwrap().early, original);
        assert_eq!(source.diagnostics().declared.listings, 0);
    }
    #[cfg(unix)]
    #[test]
    fn genuine_missing_target_prefix_is_not_a_symlink_or_enotdir() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let source = SourceSession::new(f.original.join("not-needed"));
        let selector = Select { link: false };
        let names = [DeclaredName {
            name: OsStr::new("old"),
            desired: None,
        }];
        for (prefix, valid) in [("missing/deep", true), ("file/deep", false), ("link/deep", false)] {
            if prefix.starts_with("file") {
                file(&f.target.join("file"), b"obstruction");
            }
            if prefix.starts_with("link") {
                symlink(&f.original, f.target.join("link")).unwrap();
            }
            let path = f.target.join(prefix);
            let results = inspect_declared_group(
                &source,
                DeclaredRequest {
                    relative: Path::new(prefix),
                    purpose: Purpose::Remove,
                },
                &[lane(0, &f.target, Some(&path), DeclaredNames::Exact(&names), &selector)],
                &NoExecutionDemand,
                &InspectionEpoch::new(),
                Execution::Sequential,
            )
            .unwrap();
            assert_eq!(results[0].outcome.is_ok(), valid);
        }
    }

    #[cfg(unix)]
    #[test]
    fn optional_peer_link_failure_and_later_execution_failure_keep_masks_causes_and_source_once() {
        use std::os::unix::fs::symlink;
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Fault<'a> {
            physical: crate::acquire::Physical<'a>,
            links: AtomicUsize,
        }
        impl Acquire for Fault<'_> {
            fn list(&self, path: &Path) -> Result<Vec<diff_dirs_tree_observe::Entry>, Error> {
                self.physical.list(path)
            }
            fn metadata(&self, entry: diff_dirs_tree_observe::Entry) -> Result<std::fs::Metadata, Error> {
                self.physical.metadata(entry)
            }
            fn root_metadata(&self, path: &Path) -> Result<std::fs::Metadata, Error> {
                self.physical.root_metadata(path)
            }
            fn path_metadata(&self, path: &Path) -> Result<std::fs::Metadata, Error> {
                self.physical.path_metadata(path)
            }
            fn link(&self, path: &Path) -> Result<PathBuf, Error> {
                self.links.fetch_add(1, Ordering::Relaxed);
                Err(Error::io(
                    path.to_owned(),
                    "test declared readlink",
                    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "original declared cause"),
                ))
            }
        }
        struct LinkExecution;
        impl ExecutionDemand for LinkExecution {
            fn for_entry<C>(&self, entry: EntrySelectionRef<'_, C>) -> SideDemands {
                SideDemands {
                    source: Demand {
                        attributes: false,
                        literal_link: entry.desired.is_some(),
                    },
                    target: Demand::NONE,
                }
            }
        }
        let f = Fixture::new();
        file(&f.original.join("a"), b"earlier");
        symlink("literal", f.original.join("z")).unwrap();
        let source = SourceSession::with_cache_limits(
            &f.original,
            ObservationResources::default(),
            SourceCacheLimits {
                batches: 0,
                charged_capacity: 0,
            },
        );
        let names = [
            DeclaredName {
                name: OsStr::new("a"),
                desired: desired(LeafExpectation::SupportedLeaf),
            },
            DeclaredName {
                name: OsStr::new("z"),
                desired: desired(LeafExpectation::SupportedLeaf),
            },
        ];
        let old = [DeclaredName {
            name: OsStr::new("z"),
            desired: None,
        }];
        let strong = Select { link: true };
        let weak = Select { link: false };
        let lanes = [
            lane(0, &f.target, None, DeclaredNames::Exact(&names), &strong),
            lane(1, &f.target, None, DeclaredNames::Exact(&names), &strong),
            lane(2, &f.target, None, DeclaredNames::Exact(&names), &weak),
            lane(3, &f.target, None, DeclaredNames::Exact(&old), &weak),
        ];
        let fault = Fault {
            physical: crate::acquire::Physical::new(source.resources()),
            links: AtomicUsize::new(0),
        };
        let at = DeclaredRequest {
            relative: Path::new(""),
            purpose: Purpose::Copy,
        };
        let outcomes = inspect_using(&source, at, &lanes, &NoExecutionDemand, &InspectionEpoch::new(), Execution::Sequential, &fault).unwrap();
        assert!(Arc::ptr_eq(
            outcomes[0].outcome.as_ref().unwrap_err(),
            outcomes[1].outcome.as_ref().unwrap_err()
        ));
        assert!(
            matches!(outcomes[0].outcome.as_ref().unwrap_err().as_ref(),Error::Io{operation:"test declared readlink",source,..} if source.kind()==std::io::ErrorKind::PermissionDenied)
        );
        assert!(outcomes[2].outcome.is_ok());
        assert!(outcomes[3].outcome.is_ok());
        assert_eq!(fault.links.load(Ordering::Relaxed), 1);
        assert_eq!(source.diagnostics().declared.metadata_acquisitions, 2);
        assert_eq!(source.diagnostics().declared.listings, 0);
        let execution = inspect_using(
            &source,
            at,
            &[lane(0, &f.target, None, DeclaredNames::Exact(&names), &weak)],
            &LinkExecution,
            &InspectionEpoch::new(),
            Execution::Sequential,
            &fault,
        )
        .unwrap();
        assert!(execution[0].outcome.is_err());
        assert_eq!(fault.links.load(Ordering::Relaxed), 2);
        assert_eq!(std::fs::read_dir(&f.target).unwrap().count(), 0);
    }

    #[cfg(feature = "file-comparison")]
    #[test]
    fn recipe_guards_precede_heavy_work_exact_names_share_and_enrichment_keeps_compact_facts() {
        use std::sync::atomic::Ordering;
        struct Recipes {
            reject: bool,
            recipe: ComparisonRecipe,
        }
        impl DeclaredSelection for Recipes {
            type Context = ();
            fn identity(&self) -> &SemanticId {
                &OMITTED
            }
            fn comparison_recipe(&self, _: &(), _: DeclaredEntryCandidate<'_>) -> Option<ComparisonRecipe> {
                Some(self.recipe)
            }
            fn validate_context(&self, _: ContextSite<'_>, _: &()) -> Result<(), CheckError> {
                Ok(())
            }
            fn demand(&self, _: &(), _: DeclaredCandidate<'_>) -> SideDemands {
                SideDemands::default()
            }
            fn check(&self, _: &(), at: DeclaredCandidate<'_>, facts: EntryFacts<'_>) -> Result<(), CheckError> {
                if matches!(at, DeclaredCandidate::Entry(_)) {
                    assert!(matches!(facts.source.unwrap().attributes, Available::NotRequested));
                    assert!(matches!(facts.source.unwrap().comparison, Available::NotRequested));
                    if self.reject {
                        return Err("guard denied".into());
                    }
                }
                Ok(())
            }
            fn select(&self, _: &(), at: DeclaredEntryCandidate<'_>) -> Result<DeclaredChoice<()>, CheckError> {
                Ok(DeclaredChoice {
                    action: if at.comparison == Comparison::Equal {
                        Action::KeepLeaf
                    } else {
                        Action::InstallLeaf
                    },
                    install: (at.comparison != Comparison::Equal).then_some(InstallAuthority {
                        intent: InstallIntent::ReconcileDifference,
                        destination: DestinationGrant::ReplaceLeaf,
                    }),
                    removal: None,
                    interior: None,
                })
            }
        }
        let f = Fixture::new();
        f.both_file("entry", &vec![5; 100000]);
        let source = SourceSession::new(&f.original);
        let names = [DeclaredName {
            name: OsStr::new("entry"),
            desired: desired(LeafExpectation::SupportedLeaf),
        }];
        let make = |target, selection| DeclaredInspection {
            target,
            logical_root: f.target.as_path(),
            physical_directory: Some(f.target.as_path()),
            desired: id(1),
            owned: id(2),
            context: &(),
            names: DeclaredNames::Exact(&names),
            selection,
        };
        let reject = Recipes {
            reject: true,
            recipe: ComparisonRecipe::content_hash(),
        };
        let a = Recipes {
            reject: false,
            recipe: ComparisonRecipe::content_hash(),
        };
        let b = Recipes {
            reject: false,
            recipe: ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
        };
        let count = crate::recipe_tests::Count::new(source.resources());
        let at = DeclaredRequest {
            relative: Path::new(""),
            purpose: Purpose::Compare,
        };
        let out = inspect_using(
            &source,
            at,
            &[make(0, &reject)],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
            &count,
        )
        .unwrap();
        assert!(out[0].outcome.is_err());
        assert_eq!(count.opens.load(Ordering::Relaxed), 0);
        let out = inspect_using(
            &source,
            at,
            &[make(0, &a), make(1, &b)],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
            &count,
        )
        .unwrap();
        for (i, o) in out.iter().enumerate() {
            let p = o.outcome.as_ref().unwrap();
            assert_eq!(p.selection().entry(SlotId(0)).comparison, Comparison::Equal);
            assert_eq!(p.selection().entry(SlotId(0)).comparison_recipe, Some(if i == 0 { a.recipe } else { b.recipe }));
            assert!(p.facts(SlotId(0)).source.unwrap().comparison.known().unwrap().content_full.is_some());
        }
        assert_eq!(count.bytes(&f.original.join("entry")), 100000);
        assert_eq!(count.lists.load(Ordering::Relaxed), 0);
    }

    #[cfg(not(feature = "file-comparison"))]
    #[test]
    fn disabled_declared_recipe_is_explicit_and_guarded() {
        struct Disabled;
        impl DeclaredSelection for Disabled {
            type Context = ();
            fn identity(&self) -> &SemanticId {
                &OMITTED
            }
            fn comparison_recipe(&self, _: &(), _: DeclaredEntryCandidate<'_>) -> Option<ComparisonRecipe> {
                Some(ComparisonRecipe::content_hash())
            }
            fn validate_context(&self, _: ContextSite<'_>, _: &()) -> Result<(), CheckError> {
                Ok(())
            }
            fn demand(&self, _: &(), _: DeclaredCandidate<'_>) -> SideDemands {
                SideDemands::default()
            }
            fn check(&self, _: &(), _: DeclaredCandidate<'_>, _: EntryFacts<'_>) -> Result<(), CheckError> {
                Ok(())
            }
            fn select(&self, _: &(), at: DeclaredEntryCandidate<'_>) -> Result<DeclaredChoice<()>, CheckError> {
                assert_eq!(
                    at.comparison,
                    Comparison::Unsupported {
                        code: diff_dirs_tree_observe::file::BACKEND_UNAVAILABLE
                    }
                );
                Ok(DeclaredChoice {
                    action: Action::InstallLeaf,
                    install: Some(InstallAuthority {
                        intent: InstallIntent::Renew,
                        destination: DestinationGrant::ReplaceLeaf,
                    }),
                    removal: Some(RemovalAuthority::OwnedLeaf { owned: id(2), leaf: LeafId(0) }),
                    interior: None,
                })
            }
        }
        let f = Fixture::new();
        f.both_file("entry", b"same");
        let source = SourceSession::new(&f.original);
        let names = [DeclaredName {
            name: OsStr::new("entry"),
            desired: desired(LeafExpectation::SupportedLeaf),
        }];
        let out = inspect_declared_group(
            &source,
            DeclaredRequest {
                relative: Path::new(""),
                purpose: Purpose::Compare,
            },
            &[DeclaredInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                desired: id(1),
                owned: id(2),
                context: &(),
                names: DeclaredNames::Exact(&names),
                selection: &Disabled,
            }],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap();
        assert!(out[0].outcome.is_ok(), "{:?}", out[0].outcome);
    }
}
