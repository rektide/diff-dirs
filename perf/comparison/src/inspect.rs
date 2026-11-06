//! Real production schedules. Preparation is untimed; sessions/binding, exhaustion,
//! reductions and bounded compact outcome consumption belong to the API timer.
use crate::{
    Result,
    config::{Coverage, Inspection, RunSpec, SourceMode},
    diagnostics::Recorder,
};
use diff_dirs_perf_fixture::{
    Plan, Ready, canonical,
    layout::{
        self,
        inventory::{FileEvidence, Inventory},
    },
    oracle::ReferenceRow,
    sha256,
};
use diff_dirs_tree_compare::coordinated::{Bindings, Coordinated, LaneStatus, TargetBinding, TargetPolicy};
use diff_dirs_tree_inspect::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Equal,
    Different,
    NotAssessed,
    Unsupported,
    Unresolved,
}
impl From<Comparison> for Verdict {
    fn from(c: Comparison) -> Self {
        match c {
            Comparison::Equal => Self::Equal,
            Comparison::Different => Self::Different,
            Comparison::NotAssessed => Self::NotAssessed,
            Comparison::Unsupported { .. } => Self::Unsupported,
            Comparison::Unresolved { .. } => Self::Unresolved,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub destination: String,
    pub path: String,
    pub source: String,
    pub target: Option<String>,
    pub verdict: Verdict,
    pub code: Option<u32>,
    pub selected: bool,
    pub opaque: bool,
}
pub fn kind(k: Kind) -> &'static str {
    match k {
        Kind::File => "file",
        Kind::Directory => "directory",
        Kind::Symlink => "link",
        Kind::Other => "other",
    }
}

#[derive(Clone)]
pub struct Prepared {
    pub root: PathBuf,
    pub source: PathBuf,
    pub targets: Vec<PathBuf>,
    pub spec: RunSpec,
    pub selected: Option<BTreeSet<String>>,
    pub selection_sha256: String,
    pub reference: BTreeMap<(String, String), ReferenceRow>,
    declared: BTreeMap<String, Vec<Vec<OwnedName>>>,
    desired_manifest: ManifestId,
    owned_manifest: ManifestId,
    reference_ids: BTreeMap<String, u64>,
    pub declaration_setup_ns: u128,
    pub declaration_payload_bytes: usize,
    outcome_capacity: usize,
}
pub struct Inputs<'a> {
    owner: &'a Prepared,
    comparator: RecipeComparator,
    declared: BTreeMap<&'a str, Vec<Vec<DeclaredName<'a>>>>,
    setup_ns: u128,
}
#[derive(Clone)]
struct OwnedName {
    name: OsString,
    desired: Option<DesiredInput>,
}
impl Prepared {
    pub fn new(root: &Path, ready: &Ready, spec: &RunSpec, maps: Option<&Inventory>) -> Result<Self> {
        spec.validate()?;
        let root = std::fs::canonicalize(root)?;
        if root != ready.root {
            return Err("fixture root/Ready mismatch".into());
        }
        let plan = Plan::read(&root.join("plan.json"))?;
        let mut reference = BTreeMap::new();
        for id in &spec.destination_ids {
            if !plan.destinations.iter().any(|d| d.id == *id) {
                return Err(format!("unknown destination {id}").into());
            }
            for line in std::fs::read_to_string(root.join(format!("oracle/{id}.jsonl")))?.lines() {
                let row: ReferenceRow = serde_json::from_str(line)?;
                if reference.insert((id.clone(), row.path.clone()), row).is_some() {
                    return Err("duplicate oracle coordinate".into());
                }
            }
        }
        Self::from_reference(ready, spec, reference, maps)
    }
    /// Reconstruct untimed declaration/coverage identities from retained logical
    /// coordinates. This performs no filesystem access, allowing historical
    /// reports to use their bound realization instead of the current fixture.
    pub fn from_reference(ready: &Ready, spec: &RunSpec, reference: BTreeMap<(String, String), ReferenceRow>, maps: Option<&Inventory>) -> Result<Self> {
        spec.validate()?;
        let root = ready.root.clone();
        let selected = match &spec.coverage {
            Coverage::Union => None,
            Coverage::Paths { paths } => {
                if paths.iter().any(|p| !reference.keys().any(|(_, path)| path == p)) {
                    return Err("unknown sparse coordinate".into());
                }
                Some(paths.iter().cloned().collect())
            }
            Coverage::SupportedLayout => {
                let maps = maps.ok_or("supported cohort requires independent full layout evidence")?;
                let mut paths = BTreeSet::new();
                for row in reference.values().filter(|r| r.source_kind.as_deref() == Some("file")) {
                    if spec.destination_ids.iter().all(|id| {
                        let pair = reference.get(&(id.clone(), row.path.clone()));
                        pair.is_some_and(|r| r.target_kind.as_deref() == Some("file"))
                            && [format!("source/{}", row.path), format!("destinations/{id}/{}", row.path)].iter().all(|key| {
                                maps.files
                                    .get(key)
                                    .and_then(FileEvidence::observation)
                                    .is_some_and(|o| matches!(layout::relation(o, o, layout::Scope::Full), layout::Relation::Equal))
                            })
                    }) {
                        paths.insert(row.path.clone());
                    }
                }
                if paths.is_empty() {
                    return Err("no independently fully supported common layout cohort".into());
                }
                Some(paths)
            }
        };
        let selection_sha256 = sha256(&canonical(&selected)?);
        let declaration_start = Instant::now();
        let reference_ids = reference
            .keys()
            .map(|(_, path)| path.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .enumerate()
            .map(|(i, path)| (path, i as u64))
            .collect::<BTreeMap<_, _>>();
        let mut declared = BTreeMap::<String, Vec<Vec<OwnedName>>>::new();
        // Per-lane exact canonical union, pruned beneath opaque structural roots.
        // Building this plan does no timed enumeration and never requests absent sources.
        for (lane, id) in spec.destination_ids.iter().enumerate() {
            for row in reference.values().filter(|r| r.destination == *id && !r.path.is_empty()) {
                if !visible(&reference, id, &row.path, spec) {
                    continue;
                }
                if let Some(paths) = &selected
                    && !paths.contains(&row.path)
                    && !(row.source_kind.as_deref() == Some("directory")
                        && row.target_kind.as_deref() == Some("directory")
                        && paths.iter().any(|p| p.starts_with(&format!("{}/", row.path))))
                {
                    continue;
                }
                let parent = diff_dirs_perf_fixture::plan::parent(&row.path);
                let entry = declared
                    .entry(parent.to_string())
                    .or_insert_with(|| vec![Vec::new(); spec.destination_ids.len()]);
                let desired = match row.source_kind.as_deref() {
                    Some("directory") => Some(DesiredInput::Directory {
                        node: NodeId(reference_ids[&row.path]),
                    }),
                    Some("file" | "link") => Some(DesiredInput::Leaf {
                        leaf: LeafId(reference_ids[&row.path]),
                        expected: LeafExpectation::Exact {
                            kind: if row.source_kind.as_deref() == Some("file") {
                                LeafKind::RegularFile
                            } else {
                                LeafKind::Symlink
                            },
                            executable: None,
                        },
                    }),
                    None => None,
                    _ => return Err("unsupported fixture kind".into()),
                };
                entry[lane].push(OwnedName {
                    name: Path::new(&row.path).file_name().unwrap().to_owned(),
                    desired,
                });
            }
        }
        for lanes in declared.values_mut() {
            for names in lanes {
                names.sort_by(|a, b| a.name.cmp(&b.name));
            }
        }
        // These are actual declarations, not placeholder owner/desired IDs.
        // The run binds scope/recipe/resources; canonical reference coordinates
        // bind stable IDs and kinds; Ready additionally binds owned real inodes.
        let declaration = reference
            .iter()
            .map(|((id, path), row)| (id, path, &row.source_kind, &row.target_kind, reference_ids[path]))
            .collect::<Vec<_>>();
        let manifest = |role: &str, binding: &str| -> Result<ManifestId> {
            let hash = sha256(&canonical(&("diff-dirs.perf.declarations/v1", role, binding, spec.identity()?, &declaration))?);
            let mut digest = [0; 32];
            for (i, byte) in digest.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16)?;
            }
            Ok(ManifestId {
                version: 1,
                platform: NativePlatform::Unix,
                digest,
            })
        };
        let desired_manifest = manifest("desired", &ready.plan_sha256)?;
        let owned_manifest = manifest("owned", &ready.identity()?)?;
        let declaration_setup_ns = declaration_start.elapsed().as_nanos();
        let declaration_payload_bytes = declared
            .iter()
            .map(|(path, lanes)| {
                path.capacity()
                    + lanes.capacity() * std::mem::size_of::<Vec<OwnedName>>()
                    + lanes
                        .iter()
                        .map(|names| names.capacity() * std::mem::size_of::<OwnedName>() + names.iter().map(|n| n.name.capacity()).sum::<usize>())
                        .sum::<usize>()
            })
            .sum();
        let outcome_capacity = if spec.inspection == Inspection::Declared {
            declared.values().flat_map(|lanes| lanes.iter()).map(Vec::len).sum::<usize>()
        } else {
            reference
                .iter()
                .filter(|((id, path), _)| !path.is_empty() && visible(&reference, id, path, spec))
                .count()
        }
        .min(spec.max_outcomes);
        Ok(Self {
            source: root.join("source"),
            targets: spec.destination_ids.iter().map(|id| root.join("destinations").join(id)).collect(),
            root,
            spec: spec.clone(),
            selected,
            selection_sha256,
            reference,
            declared,
            desired_manifest,
            owned_manifest,
            reference_ids,
            declaration_setup_ns,
            declaration_payload_bytes,
            outcome_capacity,
        })
    }
    pub fn selected(&self, path: &str) -> bool {
        self.selected.as_ref().is_none_or(|s| s.contains(path))
    }
    pub fn declaration_identities(&self) -> (String, String) {
        let hex = |id: ManifestId| id.digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
        (hex(self.desired_manifest), hex(self.owned_manifest))
    }
    pub fn declared_contains(&self, id: &str, path: &str) -> bool {
        let Some(lane) = self.spec.destination_ids.iter().position(|d| d == id) else {
            return false;
        };
        self.declared
            .get(diff_dirs_perf_fixture::plan::parent(path))
            .is_some_and(|lanes| lanes[lane].iter().any(|n| Some(n.name.as_os_str()) == Path::new(path).file_name()))
    }
    pub fn run(&self, recorder: &Recorder, pool: &rayon::ThreadPool) -> Result<Measured> {
        let inputs = self.inputs()?;
        self.run_with_inputs(recorder, pool, &inputs)
    }
    /// Borrowed exact-name declarations and immutable comparator are built once
    /// outside both API timing and Criterion iterations.
    pub fn inputs(&self) -> Result<Inputs<'_>> {
        let start = Instant::now();
        let comparator = RecipeComparator::new(self.spec.recipe.core()?);
        let declared = if self.spec.inspection == Inspection::Declared {
            self.declared
                .iter()
                .map(|(path, lanes)| {
                    (
                        path.as_str(),
                        lanes
                            .iter()
                            .map(|names| {
                                names
                                    .iter()
                                    .map(|n| DeclaredName {
                                        name: &n.name,
                                        desired: n.desired,
                                    })
                                    .collect()
                            })
                            .collect(),
                    )
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        Ok(Inputs {
            owner: self,
            comparator,
            declared,
            setup_ns: start.elapsed().as_nanos(),
        })
    }
    pub fn run_with_inputs(&self, recorder: &Recorder, pool: &rayon::ThreadPool, inputs: &Inputs<'_>) -> Result<Measured> {
        if !std::ptr::eq(self, inputs.owner) {
            return Err("foreign prepared comparison inputs".into());
        }
        let start = Instant::now();
        let operation = || self.run_inner(recorder, inputs).map_err(|e| e.to_string());
        let result = if self.spec.threads == 0 { operation() } else { pool.install(operation) };
        let mut result = result.map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        result.api_ns = start.elapsed().as_nanos();
        result.declaration_setup_ns = self.declaration_setup_ns + inputs.setup_ns;
        result.source_diagnostics = result.raw_source_diagnostics.iter().map(source_stats).collect();
        Ok(result)
    }
    fn run_inner(&self, recorder: &Recorder, inputs: &Inputs<'_>) -> Result<Measured> {
        let comparator = &inputs.comparator;
        let policy = ReadOnlyPolicy {
            selected: self.selected.as_ref(),
            identity: SemanticId::new("diff-dirs.perf.readonly-opaque-roots", 1, Vec::new()),
        };
        let retained_capacity = self
            .outcome_capacity
            .checked_mul(std::mem::size_of::<Outcome>())
            .ok_or("outcome allocation overflow")?;
        if retained_capacity > self.spec.max_outcome_bytes {
            return Err("retained outcome capacity exceeds byte bound".into());
        }
        let mut result = Measured {
            api_ns: 0,
            outcomes: Vec::with_capacity(self.outcome_capacity),
            outcome_charged_bytes: retained_capacity,
            source_diagnostics: Vec::new(),
            raw_source_diagnostics: Vec::new(),
            groups: 0,
            route_metadata_checks: 0,
            declaration_setup_ns: 0,
        };
        let groups = match self.spec.source_mode {
            SourceMode::Joined => vec![(0..self.targets.len()).collect::<Vec<_>>()],
            SourceMode::SeparateSessions => (0..self.targets.len()).map(|i| vec![i]).collect(),
        };
        for lanes in groups {
            let session = Arc::new(recorder.session(&self.source));
            match self.spec.inspection {
                Inspection::Enumerated => {
                    let bindings = Bindings {
                        source: self.source.clone(),
                        targets: lanes
                            .iter()
                            .map(|&i| {
                                TargetBinding::new(
                                    self.spec.destination_ids[i].as_str().into(),
                                    self.targets[i].clone(),
                                    self.selection_sha256.clone(),
                                    &policy,
                                    comparator,
                                )
                            })
                            .collect(),
                    };
                    let policies = bindings
                        .targets
                        .iter()
                        .map(|b| TargetPolicy {
                            target: &b.id,
                            descriptor: &b.policy,
                            policy: &policy,
                            comparator,
                        })
                        .collect::<Vec<_>>();
                    let mut walk = Coordinated::new(bindings.clone(), execution(self.spec.threads))?;
                    walk.bind_with_source(&policies, session.clone())?;
                    while let Some(group) = walk.next_group_with(&policies, |id, prepared| compact(&id.0, &prepared, self))? {
                        result.groups += 1;
                        for lane in group.outcomes {
                            result.extend(lane.outcome?.value?, self)?;
                        }
                    }
                    if walk.parts().lanes.iter().any(|l| l.status != LaneStatus::Complete) {
                        return Err("coordinated traversal did not complete".into());
                    }
                    // Exhaustion above also finalizes postorder reductions.
                    std::hint::black_box(walk.prefix_summaries());
                    result.route_metadata_checks += walk.route_metadata_checks();
                }
                Inspection::Immediate => {
                    let relative = Path::new(&self.spec.directory);
                    let source = self.source.join(relative);
                    let targets = lanes.iter().map(|&i| self.targets[i].join(relative)).collect::<Vec<_>>();
                    let requests = lanes
                        .iter()
                        .zip(&targets)
                        .enumerate()
                        .map(|(slot, (&i, path))| TargetInspection {
                            target: slot,
                            logical_root: &self.targets[i],
                            physical_directory: Some(path),
                            context: &(),
                            policy: &policy,
                            comparator,
                        })
                        .collect::<Vec<_>>();
                    let outcomes = inspect_group(
                        &session,
                        DirectoryRequest {
                            relative,
                            source_directory: Some(&source),
                            purpose: Purpose::Compare,
                            admission: DirectoryAdmission::AlreadyAdmitted,
                        },
                        &requests,
                        &NoExecutionDemand,
                        &InspectionEpoch::new(),
                        execution(self.spec.threads),
                    )?;
                    result.groups += 1;
                    for o in outcomes {
                        result.extend(compact(&self.spec.destination_ids[lanes[o.target]], &o.outcome?, self)?, self)?;
                    }
                }
                Inspection::Declared => {
                    let selection = DeclaredPolicy {
                        comparator,
                        identity: SemanticId::new("diff-dirs.perf.declared-union-opaque-roots", 1, Vec::new()),
                        reference_ids: &self.reference_ids,
                    };
                    for (relative, names) in &inputs.declared {
                        let target_paths = lanes.iter().map(|&i| self.targets[i].join(relative)).collect::<Vec<_>>();
                        let requests = lanes
                            .iter()
                            .zip(&target_paths)
                            .zip(lanes.iter().map(|&i| &names[i]))
                            .enumerate()
                            .filter(|(_, ((_, _), n))| !n.is_empty())
                            .map(|(slot, ((&i, path), names))| DeclaredInspection {
                                target: slot,
                                logical_root: &self.targets[i],
                                physical_directory: Some(path),
                                desired: self.desired_manifest,
                                owned: self.owned_manifest,
                                context: &(),
                                names: DeclaredNames::Exact(names),
                                selection: &selection,
                            })
                            .collect::<Vec<_>>();
                        let outcomes = inspect_declared_group(
                            &session,
                            DeclaredRequest {
                                relative: Path::new(relative),
                                purpose: Purpose::Compare,
                            },
                            &requests,
                            &NoExecutionDemand,
                            &InspectionEpoch::new(),
                            execution(self.spec.threads),
                        )?;
                        result.groups += 1;
                        for o in outcomes {
                            result.extend(compact(&self.spec.destination_ids[lanes[o.target]], &o.outcome?, self)?, self)?;
                        }
                    }
                }
            }
            result.raw_source_diagnostics.push(session.diagnostics());
        }
        // Canonicalization/checksumming and serialization are outside the API scope;
        // visiting/allocating every compact outcome above is inside.
        std::hint::black_box(&result.outcomes);
        Ok(result)
    }
}
pub fn execution(threads: usize) -> Execution {
    if threads == 0 { Execution::Sequential } else { Execution::Parallel }
}
#[derive(Debug, Serialize)]
pub struct Measured {
    pub api_ns: u128,
    pub outcomes: Vec<Outcome>,
    pub outcome_charged_bytes: usize,
    pub source_diagnostics: Vec<Value>,
    pub groups: u64,
    pub route_metadata_checks: u64,
    pub declaration_setup_ns: u128,
    #[serde(skip)]
    raw_source_diagnostics: Vec<SourceDiagnostics>,
}
impl Measured {
    fn extend(&mut self, rows: Vec<Outcome>, p: &Prepared) -> Result<()> {
        for row in rows {
            let charge = row.destination.capacity() + row.path.capacity() + row.source.capacity() + row.target.as_ref().map_or(0, String::capacity);
            self.outcome_charged_bytes = self.outcome_charged_bytes.checked_add(charge).ok_or("outcome charge overflow")?;
            if self.outcomes.len() >= p.spec.max_outcomes || self.outcome_charged_bytes > p.spec.max_outcome_bytes {
                return Err("compact outcome buffer limit exceeded".into());
            }
            if self.outcomes.len() == self.outcomes.capacity() {
                return Err("unexpected extra coordinates would exceed prepared outcome capacity".into());
            }
            self.outcomes.push(row);
        }
        Ok(())
    }
}
fn source_stats(d: &SourceDiagnostics) -> Value {
    let w = |w: SourceWorkDiagnostics| {
        json!({"listings":w.listings,"metadata_acquisitions":w.metadata_acquisitions,"link_acquisitions":w.link_acquisitions,
        "fact_hits":w.fact_hits,"cache_hits":w.cache_hits,"cache_misses":w.cache_misses})
    };
    json!({"paired":w(d.paired),"declared":w(d.declared),"opaque":w(d.opaque),"retained_batches":d.retained_batches,
        "retained_charged_capacity":d.retained_charged_capacity,"active_batches":d.active_batches,"evictions":d.evictions})
}
fn compact(id: &str, p: &PreparedDirectory<()>, run: &Prepared) -> Result<Vec<Outcome>> {
    let s = p.selection();
    if s.len() > run.spec.max_outcomes || s.len().saturating_mul(std::mem::size_of::<Outcome>()) > run.spec.max_outcome_bytes {
        return Err("immediate outcome count exceeds bound".into());
    }
    let mut out = Vec::with_capacity(s.len());
    let mut charged = out.capacity() * std::mem::size_of::<Outcome>();
    for i in 0..s.len() {
        let e = s.entry(SlotId(i));
        let path = if s.is_root() { s.relative().to_owned() } else { s.relative().join(e.name()) };
        let path = path.to_str().ok_or("non-UTF8 generated coordinate")?.to_string();
        let row = Outcome {
            destination: id.into(),
            selected: run.selected(&path),
            path,
            source: match e.source {
                SourceObservation::Present(k) => kind(k).into(),
                SourceObservation::Absent => "absent".into(),
                SourceObservation::NotRequested => "not-requested".into(),
            },
            target: e.target.map(|k| kind(k).into()),
            verdict: e.comparison.into(),
            code: match e.comparison {
                Comparison::Unsupported { code } | Comparison::Unresolved { code } => Some(code),
                _ => None,
            },
            opaque: (e.source.kind() == Some(Kind::Directory) || e.target == Some(Kind::Directory))
                && !(e.source.kind() == Some(Kind::Directory) && e.target == Some(Kind::Directory)),
        };
        charged =
            charged.saturating_add(row.destination.capacity() + row.path.capacity() + row.source.capacity() + row.target.as_ref().map_or(0, String::capacity));
        if charged > run.spec.max_outcome_bytes {
            return Err("immediate compact outcome payload exceeds byte bound".into());
        }
        out.push(row);
    }
    Ok(out)
}
struct ReadOnlyPolicy<'a> {
    selected: Option<&'a BTreeSet<String>>,
    identity: SemanticId,
}
impl Policy for ReadOnlyPolicy<'_> {
    type Context = ();
    fn identity(&self) -> &SemanticId {
        &self.identity
    }
    fn initial_context(&self) {}
    fn scoped(&self) -> bool {
        self.selected.is_some()
    }
    fn shape(&self, _: &(), choices: &mut ShapeChoices<'_, ()>) -> std::result::Result<(), CheckError> {
        for mut e in choices.entries_mut() {
            let path = e.coordinate().to_path_buf();
            if self.selected.is_some_and(|s| !s.contains(path.to_str().unwrap_or("")))
                && !(e.shape().source.kind() == Some(Kind::Directory) && e.shape().target == Some(Kind::Directory))
            {
                e.preserve_tree();
            }
        }
        Ok(())
    }
    fn select(&self, _: &(), choices: &mut Choices<'_, ()>) -> std::result::Result<(), CheckError> {
        for mut e in choices.entries_mut() {
            if matches!(e.comparison(), Comparison::Unsupported { .. } | Comparison::Unresolved { .. }) {
                e.preserve_tree();
            }
        }
        Ok(())
    }
}
struct DeclaredPolicy<'a> {
    comparator: &'a RecipeComparator,
    identity: SemanticId,
    reference_ids: &'a BTreeMap<String, u64>,
}
impl DeclaredSelection for DeclaredPolicy<'_> {
    type Context = ();
    fn identity(&self) -> &SemanticId {
        &self.identity
    }
    fn comparator(&self) -> Option<&dyn Comparator> {
        Some(self.comparator)
    }
    fn validate_context(&self, _: ContextSite<'_>, _: &()) -> std::result::Result<(), CheckError> {
        Ok(())
    }
    fn demand(&self, _: &(), _: DeclaredCandidate<'_>) -> SideDemands {
        SideDemands::default()
    }
    fn check(&self, _: &(), _: DeclaredCandidate<'_>, _: EntryFacts<'_>) -> std::result::Result<(), CheckError> {
        Ok(())
    }
    fn select(&self, _: &(), at: DeclaredEntryCandidate<'_>) -> std::result::Result<DeclaredChoice<()>, CheckError> {
        let SelectionDomain::Listed { desired, owned } = at.domain else {
            unreachable!()
        };
        let coordinate = at.coordinate.to_path_buf();
        let reference_id = *self
            .reference_ids
            .get(coordinate.to_str().ok_or("non-UTF8 declaration coordinate")?)
            .ok_or("unknown declaration coordinate")?;
        let mut choice = DeclaredChoice {
            action: Action::PreserveTree,
            install: None,
            removal: None,
            interior: None,
        };
        match at.desired {
            Some(DesiredInput::Directory { node }) => {
                choice.action = match at.shape.target {
                    Some(Kind::Directory) => Action::Directory {
                        container: Container::Keep,
                        descend: true,
                    },
                    None => Action::Directory {
                        container: Container::Create,
                        descend: true,
                    },
                    _ => Action::ReplaceWithDirectory { descend: true },
                };
                let role = diff_dirs_tree_inspect::selection::interior_role(at.shape, choice.action).ok_or("missing declared directory interior")?;
                choice.interior = Some(Interior {
                    role,
                    context: (),
                    input: InteriorInput::Listed { desired, subtree: node },
                });
                if matches!(choice.action, Action::ReplaceWithDirectory { .. }) {
                    choice.install = Some(InstallAuthority {
                        intent: InstallIntent::Renew,
                        destination: DestinationGrant::ReplaceLeaf,
                    });
                    choice.removal = Some(RemovalAuthority::OwnedLeaf {
                        owned,
                        leaf: LeafId(reference_id),
                    });
                }
            }
            Some(DesiredInput::Leaf { .. }) if at.comparison == Comparison::Equal => choice.action = Action::KeepLeaf,
            Some(DesiredInput::Leaf { .. }) => {
                choice.action = if at.shape.target == Some(Kind::Directory) {
                    Action::ReplaceWithLeaf
                } else {
                    Action::InstallLeaf
                };
                choice.install = Some(InstallAuthority {
                    intent: InstallIntent::Renew,
                    destination: if at.shape.target == Some(Kind::Directory) {
                        DestinationGrant::ReplaceTree
                    } else {
                        DestinationGrant::ReplaceLeaf
                    },
                });
                if at.shape.target.is_some() {
                    choice.removal = Some(if at.shape.target == Some(Kind::Directory) {
                        RemovalAuthority::CoupledOwned {
                            owned,
                            subtree: NodeId(reference_id),
                        }
                    } else {
                        RemovalAuthority::OwnedLeaf {
                            owned,
                            leaf: LeafId(reference_id),
                        }
                    });
                }
                if at.shape.target == Some(Kind::Directory) {
                    choice.interior = Some(Interior {
                        role: InteriorRole::RemoveForReplacement,
                        context: (),
                        input: InteriorInput::Listed {
                            desired,
                            subtree: NodeId(reference_id),
                        },
                    });
                }
            }
            None => (),
        }
        Ok(choice)
    }
}
pub fn visible(rows: &BTreeMap<(String, String), ReferenceRow>, id: &str, path: &str, spec: &RunSpec) -> bool {
    if spec.inspection == Inspection::Immediate {
        return diff_dirs_perf_fixture::plan::parent(path) == spec.directory;
    }
    let mut parent = diff_dirs_perf_fixture::plan::parent(path);
    while !parent.is_empty() {
        if !rows
            .get(&(id.into(), parent.into()))
            .is_some_and(|r| r.source_kind.as_deref() == Some("directory") && r.target_kind.as_deref() == Some("directory"))
        {
            return false;
        }
        parent = diff_dirs_perf_fixture::plan::parent(parent);
    }
    true
}
