//! Real production schedules on the unified `Walker` + `ObservationPolicy`.
//! Preparation is untimed; sessions/binding, exhaustion, reductions and bounded
//! compact outcome consumption belong to the API timer.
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
use diff_dirs_tree_compare::{LaneOutcome, LaneSpec, Step, Walker, WalkerConfig};
use diff_dirs_tree_inspect::observation::{
    Available, DeclaredEntry, DirectoryInput, EarlyHints, NameAdmission, ObservationPolicy,
    ObservedLane, PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput, SidePresence,
    Sides, SourceObservation,
};
use diff_dirs_tree_inspect::{
    Comparison, ComparisonRecipe, Execution, Kind, ManifestId, NativePlatform, SideDemands,
    SourceDiagnostics, SourceWorkDiagnostics,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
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
    pub declaration_setup_ns: u128,
    pub declaration_payload_bytes: usize,
    outcome_capacity: usize,
}
pub struct Inputs<'a> {
    owner: &'a Prepared,
    recipe: ComparisonRecipe,
    setup_ns: u128,
}
#[derive(Clone)]
struct OwnedName {
    name: OsString,
    source_requested: bool,
}
impl Prepared {
    pub fn new(
        root: &Path,
        ready: &Ready,
        spec: &RunSpec,
        maps: Option<&Inventory>,
    ) -> Result<Self> {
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
                if reference
                    .insert((id.clone(), row.path.clone()), row)
                    .is_some()
                {
                    return Err("duplicate oracle coordinate".into());
                }
            }
        }
        Self::from_reference(ready, spec, reference, maps)
    }
    /// Reconstruct untimed declaration/coverage identities from retained logical
    /// coordinates. This performs no filesystem access, allowing historical
    /// reports to use their bound realization instead of the current fixture.
    pub fn from_reference(
        ready: &Ready,
        spec: &RunSpec,
        reference: BTreeMap<(String, String), ReferenceRow>,
        maps: Option<&Inventory>,
    ) -> Result<Self> {
        spec.validate()?;
        let root = ready.root.clone();
        let selected = match &spec.coverage {
            Coverage::Union => None,
            Coverage::Paths { paths } => {
                if paths
                    .iter()
                    .any(|p| !reference.keys().any(|(_, path)| path == p))
                {
                    return Err("unknown sparse coordinate".into());
                }
                Some(paths.iter().cloned().collect())
            }
            Coverage::SupportedLayout => {
                let maps =
                    maps.ok_or("supported cohort requires independent full layout evidence")?;
                let mut paths = BTreeSet::new();
                for row in reference
                    .values()
                    .filter(|r| r.source_kind.as_deref() == Some("file"))
                {
                    if spec.destination_ids.iter().all(|id| {
                        let pair = reference.get(&(id.clone(), row.path.clone()));
                        pair.is_some_and(|r| r.target_kind.as_deref() == Some("file"))
                            && [
                                format!("source/{}", row.path),
                                format!("destinations/{id}/{}", row.path),
                            ]
                            .iter()
                            .all(|key| {
                                maps.files
                                    .get(key)
                                    .and_then(FileEvidence::observation)
                                    .is_some_and(|o| {
                                        matches!(
                                            layout::relation(o, o, layout::Scope::Full),
                                            layout::Relation::Equal
                                        )
                                    })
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
        for (lane, id) in spec.destination_ids.iter().enumerate() {
            for row in reference
                .values()
                .filter(|r| r.destination == *id && !r.path.is_empty())
            {
                if !visible(&reference, id, &row.path, spec) {
                    continue;
                }
                if let Some(paths) = &selected
                    && !paths.contains(&row.path)
                    && !(row.source_kind.as_deref() == Some("directory")
                        && row.target_kind.as_deref() == Some("directory")
                        && paths
                            .iter()
                            .any(|p| p.starts_with(&format!("{}/", row.path))))
                {
                    continue;
                }
                let parent = diff_dirs_perf_fixture::plan::parent(&row.path);
                let entry = declared
                    .entry(parent.to_string())
                    .or_insert_with(|| vec![Vec::new(); spec.destination_ids.len()]);
                let source_requested = match row.source_kind.as_deref() {
                    Some("directory" | "file" | "link") => true,
                    None => false,
                    _ => return Err("unsupported fixture kind".into()),
                };
                entry[lane].push(OwnedName {
                    name: Path::new(&row.path).file_name().unwrap().to_owned(),
                    source_requested,
                });
            }
        }
        for lanes in declared.values_mut() {
            for names in lanes {
                names.sort_by(|a, b| a.name.cmp(&b.name));
            }
        }
        let declaration = reference
            .iter()
            .map(|((id, path), row)| {
                (
                    id,
                    path,
                    &row.source_kind,
                    &row.target_kind,
                    reference_ids[path],
                )
            })
            .collect::<Vec<_>>();
        let manifest = |role: &str, binding: &str| -> Result<ManifestId> {
            let hash = sha256(&canonical(&(
                "diff-dirs.perf.declarations/v1",
                role,
                binding,
                spec.identity()?,
                &declaration,
            ))?);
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
                        .map(|names| {
                            names.capacity() * std::mem::size_of::<OwnedName>()
                                + names.iter().map(|n| n.name.capacity()).sum::<usize>()
                        })
                        .sum::<usize>()
            })
            .sum();
        let outcome_capacity = if spec.inspection == Inspection::Declared {
            declared
                .values()
                .flat_map(|lanes| lanes.iter())
                .map(Vec::len)
                .sum::<usize>()
        } else {
            reference
                .iter()
                .filter(|((id, path), _)| !path.is_empty() && visible(&reference, id, path, spec))
                .count()
        }
        .min(spec.max_outcomes);
        Ok(Self {
            source: root.join("source"),
            targets: spec
                .destination_ids
                .iter()
                .map(|id| root.join("destinations").join(id))
                .collect(),
            root,
            spec: spec.clone(),
            selected,
            selection_sha256,
            reference,
            declared,
            desired_manifest,
            owned_manifest,
            declaration_setup_ns,
            declaration_payload_bytes,
            outcome_capacity,
        })
    }
    pub fn selected(&self, path: &str) -> bool {
        self.selected.as_ref().is_none_or(|s| s.contains(path))
    }
    pub fn declaration_identities(&self) -> (String, String) {
        let hex = |id: ManifestId| {
            id.digest
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        (hex(self.desired_manifest), hex(self.owned_manifest))
    }
    pub fn declared_contains(&self, id: &str, path: &str) -> bool {
        let Some(lane) = self.spec.destination_ids.iter().position(|d| d == id) else {
            return false;
        };
        self.declared
            .get(diff_dirs_perf_fixture::plan::parent(path))
            .is_some_and(|lanes| {
                lanes[lane]
                    .iter()
                    .any(|n| Some(n.name.as_os_str()) == Path::new(path).file_name())
            })
    }
    pub fn run(&self, recorder: &Recorder, pool: &rayon::ThreadPool) -> Result<Measured> {
        let inputs = self.inputs()?;
        self.run_with_inputs(recorder, pool, &inputs)
    }
    pub fn inputs(&self) -> Result<Inputs<'_>> {
        let start = Instant::now();
        let recipe = self.spec.recipe.core()?;
        Ok(Inputs {
            owner: self,
            recipe,
            setup_ns: start.elapsed().as_nanos(),
        })
    }
    pub fn run_with_inputs(
        &self,
        recorder: &Recorder,
        pool: &rayon::ThreadPool,
        inputs: &Inputs<'_>,
    ) -> Result<Measured> {
        if !std::ptr::eq(self, inputs.owner) {
            return Err("foreign prepared comparison inputs".into());
        }
        let start = Instant::now();
        let operation = || self.run_inner(recorder, inputs).map_err(|e| e.to_string());
        let result = if self.spec.threads == 0 {
            operation()
        } else {
            pool.install(operation)
        };
        let mut result = result.map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        result.api_ns = start.elapsed().as_nanos();
        result.declaration_setup_ns = self.declaration_setup_ns + inputs.setup_ns;
        result.source_diagnostics = result
            .raw_source_diagnostics
            .iter()
            .map(source_stats)
            .collect();
        Ok(result)
    }
    fn run_inner(&self, recorder: &Recorder, inputs: &Inputs<'_>) -> Result<Measured> {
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
                    let policy = PerfObservePolicy {
                        base_rel: PathBuf::new(),
                        selected: self.selected.as_ref(),
                        recipe: inputs.recipe,
                        descend_paired: true,
                    };
                    let specs: Vec<LaneSpec<(), ()>> = lanes
                        .iter()
                        .map(|&i| LaneSpec::new(&self.targets[i]))
                        .collect();
                    let walker_cfg = WalkerConfig::default()
                        .with_execution(execution(self.spec.threads))
                        .with_input(DirectoryInput::Physical)
                        .with_resources(Arc::new(session.resources().clone()));
                    #[cfg(feature = "phase-diagnostics")]
                    let walker_cfg = match session.phases().cloned() {
                        Some(phases) => walker_cfg.with_phases(phases),
                        None => walker_cfg,
                    };
                    let mut walker: Walker<PerfObservePolicy<'_>, (), ()> =
                        Walker::bind_roots_with_config(
                            policy,
                            &self.source,
                            specs,
                            walker_cfg,
                        )?;
                    while let Some(step) = walker.next_step()? {
                        match step {
                            Step::Group(visit) => {
                                result.groups += 1;
                                for slot in visit.participating_lanes() {
                                    let obs = visit.lane(slot).expect("participating lane");
                                    let rows = compact_lane(
                                        &self.spec.destination_ids[lanes[slot]],
                                        Path::new(""),
                                        &obs,
                                        self,
                                    )?;
                                    result.extend(rows, self)?;
                                }
                                visit.commit_default();
                            }
                            Step::Finish(_) => {}
                            Step::Cleanup(cleanup) => {
                                return Err(format!(
                                    "walker cleanup error: {}",
                                    cleanup.primary_error
                                )
                                .into());
                            }
                        }
                    }
                    for slot in 0..lanes.len() {
                        if !matches!(
                            walker.outcomes().get(slot),
                            Some(LaneOutcome::Completed | LaneOutcome::PrunedAtRoot)
                        ) {
                            return Err("walker traversal did not complete".into());
                        }
                    }
                    let obs = walker.metrics().observation;
                    session.record_paired_metrics(
                        obs.donor_listings,
                        obs.donor_metadata_acquisitions,
                        obs.donor_link_acquisitions,
                    );
                    result.route_metadata_checks += walker.metrics().route_checks;
                }
                Inspection::Immediate => {
                    let relative = Path::new(&self.spec.directory);
                    let source = self.source.join(relative);
                    let specs: Vec<LaneSpec<(), ()>> = lanes
                        .iter()
                        .map(|&i| LaneSpec::new(self.targets[i].join(relative)))
                        .collect();
                    let policy = PerfObservePolicy {
                        base_rel: relative.to_path_buf(),
                        selected: self.selected.as_ref(),
                        recipe: inputs.recipe,
                        descend_paired: false,
                    };
                    let walker_cfg = WalkerConfig::default()
                        .with_execution(execution(self.spec.threads))
                        .with_input(DirectoryInput::Physical)
                        .with_resources(Arc::new(session.resources().clone()));
                    #[cfg(feature = "phase-diagnostics")]
                    let walker_cfg = match session.phases().cloned() {
                        Some(phases) => walker_cfg.with_phases(phases),
                        None => walker_cfg,
                    };
                    let mut walker: Walker<PerfObservePolicy<'_>, (), ()> =
                        Walker::bind_roots_with_config(
                            policy,
                            source,
                            specs,
                            walker_cfg,
                        )?;
                    while let Some(step) = walker.next_step()? {
                        match step {
                            Step::Group(visit) => {
                                result.groups += 1;
                                for slot in visit.participating_lanes() {
                                    let obs = visit.lane(slot).expect("participating lane");
                                    let rows = compact_lane(
                                        &self.spec.destination_ids[lanes[slot]],
                                        relative,
                                        &obs,
                                        self,
                                    )?;
                                    result.extend(rows, self)?;
                                }
                                visit.commit_default();
                            }
                            Step::Finish(_) => {}
                            Step::Cleanup(cleanup) => {
                                return Err(format!(
                                    "immediate walker error: {}",
                                    cleanup.primary_error
                                )
                                .into());
                            }
                        }
                    }
                    let obs = walker.metrics().observation;
                    session.record_paired_metrics(
                        obs.donor_listings,
                        obs.donor_metadata_acquisitions,
                        obs.donor_link_acquisitions,
                    );
                    result.route_metadata_checks += walker.metrics().route_checks;
                }
                Inspection::Declared => {
                    for (relative_str, lane_names) in &self.declared {
                        let relative = Path::new(relative_str);
                        let active: Vec<usize> = lanes
                            .iter()
                            .copied()
                            .filter(|&i| !lane_names[i].is_empty())
                            .collect();
                        if active.is_empty() {
                            continue;
                        }
                        let mut union: BTreeMap<Vec<u8>, (OsString, bool)> = BTreeMap::new();
                        let mut per_lane_sets: Vec<BTreeSet<OsString>> =
                            Vec::with_capacity(active.len());
                        for &i in &active {
                            let mut set = BTreeSet::new();
                            for item in &lane_names[i] {
                                set.insert(item.name.clone());
                                union
                                    .entry(item.name.as_encoded_bytes().to_vec())
                                    .and_modify(|(_, req)| *req |= item.source_requested)
                                    .or_insert_with(|| (item.name.clone(), item.source_requested));
                            }
                            per_lane_sets.push(set);
                        }
                        let entries: Vec<DeclaredEntry> = union
                            .into_values()
                            .map(|(name, source_requested)| DeclaredEntry {
                                name,
                                source_requested,
                                target_requested: true,
                            })
                            .collect();
                        let source = self.source.join(relative);
                        let specs: Vec<LaneSpec<(), ()>> = active
                            .iter()
                            .map(|&i| LaneSpec::new(self.targets[i].join(relative)))
                            .collect();
                        let policy = PerfDeclaredPolicy {
                            base_rel: relative.to_path_buf(),
                            selected: self.selected.as_ref(),
                            lane_names: per_lane_sets,
                            recipe: inputs.recipe,
                        };
                        let walker_cfg = WalkerConfig::default()
                            .with_execution(execution(self.spec.threads))
                            .with_input(DirectoryInput::DeclaredExact(BTreeMap::from([(
                                PathBuf::new(),
                                entries,
                            )])))
                            .with_resources(Arc::new(session.resources().clone()));
                        #[cfg(feature = "phase-diagnostics")]
                        let walker_cfg = match session.phases().cloned() {
                            Some(phases) => walker_cfg.with_phases(phases),
                            None => walker_cfg,
                        };
                        let mut walker: Walker<PerfDeclaredPolicy<'_>, usize, ()> =
                            Walker::bind_roots_with_config(
                                policy,
                                source,
                                specs
                                    .into_iter()
                                    .enumerate()
                                    .map(|(slot, s)| LaneSpec::with_state(s.target_root, slot, ()))
                                    .collect(),
                                walker_cfg,
                            )?;
                        while let Some(step) = walker.next_step()? {
                            match step {
                                Step::Group(visit) => {
                                    result.groups += 1;
                                    for slot in visit.participating_lanes() {
                                        let obs = visit.lane(slot).expect("participating lane");
                                        let rows = compact_lane(
                                            &self.spec.destination_ids[active[slot]],
                                            relative,
                                            &obs,
                                            self,
                                        )?;
                                        result.extend(rows, self)?;
                                    }
                                    visit.commit_default();
                                }
                                Step::Finish(_) => {}
                                Step::Cleanup(cleanup) => {
                                    return Err(format!(
                                        "declared walker error: {}",
                                        cleanup.primary_error
                                    )
                                    .into());
                                }
                            }
                        }
                        let obs = walker.metrics().observation;
                        session.record_declared_metrics(
                            obs.donor_listings,
                            obs.donor_metadata_acquisitions,
                            obs.donor_link_acquisitions,
                        );
                        result.route_metadata_checks += walker.metrics().route_checks;
                    }
                }
            }
            result.raw_source_diagnostics.push(session.diagnostics());
        }
        std::hint::black_box(&result.outcomes);
        Ok(result)
    }
}
pub fn execution(threads: usize) -> Execution {
    if threads == 0 {
        Execution::Sequential
    } else {
        Execution::Parallel
    }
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
            let charge = row.destination.capacity()
                + row.path.capacity()
                + row.source.capacity()
                + row.target.as_ref().map_or(0, String::capacity);
            self.outcome_charged_bytes = self
                .outcome_charged_bytes
                .checked_add(charge)
                .ok_or("outcome charge overflow")?;
            if self.outcomes.len() >= p.spec.max_outcomes
                || self.outcome_charged_bytes > p.spec.max_outcome_bytes
            {
                return Err("compact outcome buffer limit exceeded".into());
            }
            if self.outcomes.len() == self.outcomes.capacity() {
                return Err(
                    "unexpected extra coordinates would exceed prepared outcome capacity".into(),
                );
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

fn compact_lane<C>(
    id: &str,
    base_rel: &Path,
    obs: &ObservedLane<'_, C>,
    run: &Prepared,
) -> Result<Vec<Outcome>> {
    let count = obs.len();
    if count > run.spec.max_outcomes
        || count.saturating_mul(std::mem::size_of::<Outcome>()) > run.spec.max_outcome_bytes
    {
        return Err("immediate outcome count exceeds bound".into());
    }
    let mut out = Vec::with_capacity(count);
    let mut charged = out.capacity() * std::mem::size_of::<Outcome>();
    for i in 0..count {
        let e = obs.entry(i);
        let rel_path = if base_rel.as_os_str().is_empty() {
            e.rel.to_path_buf()
        } else if e.rel.as_os_str().is_empty() {
            base_rel.to_path_buf()
        } else {
            base_rel.join(e.rel)
        };
        let path = rel_path
            .to_str()
            .ok_or("non-UTF8 generated coordinate")?
            .to_string();
        let src_kind = e.source_kind().observed().and_then(|a| a.present());
        let tgt_kind = e.target_kind().present();
        let source = match e.source_kind() {
            SourceObservation::Observed(Available::Present(k)) => kind(k).into(),
            SourceObservation::Observed(_) => "absent".into(),
            SourceObservation::NotRequested => "not-requested".into(),
        };
        let comparison = if e.omitted {
            Comparison::NotAssessed
        } else {
            e.comparison
        };
        let row = Outcome {
            destination: id.into(),
            selected: run.selected(&path),
            path,
            source,
            target: tgt_kind.map(|k| kind(k).into()),
            verdict: comparison.into(),
            code: match comparison {
                Comparison::Unsupported { code } | Comparison::Unresolved { code } => Some(code),
                _ => None,
            },
            opaque: (src_kind == Some(Kind::Directory) || tgt_kind == Some(Kind::Directory))
                && !(src_kind == Some(Kind::Directory) && tgt_kind == Some(Kind::Directory)),
        };
        charged = charged.saturating_add(
            row.destination.capacity()
                + row.path.capacity()
                + row.source.capacity()
                + row.target.as_ref().map_or(0, String::capacity),
        );
        if charged > run.spec.max_outcome_bytes {
            return Err("immediate compact outcome payload exceeds byte bound".into());
        }
        out.push(row);
    }
    Ok(out)
}

struct PerfObservePolicy<'a> {
    base_rel: PathBuf,
    selected: Option<&'a BTreeSet<String>>,
    recipe: ComparisonRecipe,
    descend_paired: bool,
}

impl ObservationPolicy for PerfObservePolicy<'_> {
    type Context = ();

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> std::result::Result<RootAdmission<()>, PolicyError> {
        let sides = Sides {
            source: root.source_kind == Some(Kind::Directory),
            target: root.target_kind == Some(Kind::Directory),
        };
        if sides.any() {
            Ok(RootAdmission::Enter { context: (), sides })
        } else {
            Ok(RootAdmission::Prune)
        }
    }

    fn shape(
        &self,
        _: &(),
        input: ShapeInput<'_>,
    ) -> std::result::Result<ShapeDecision<()>, PolicyError> {
        let src_kind = input.source_kind.observed().and_then(|a| a.present());
        let tgt_kind = input.target_kind.present();
        let paired_dirs = src_kind == Some(Kind::Directory) && tgt_kind == Some(Kind::Directory);

        let full_parent = if self.base_rel.as_os_str().is_empty() {
            input.parent_rel.to_path_buf()
        } else if input.parent_rel.as_os_str().is_empty() {
            self.base_rel.clone()
        } else {
            self.base_rel.join(input.parent_rel)
        };
        let full_rel = if full_parent.as_os_str().is_empty() {
            PathBuf::from(input.name)
        } else {
            full_parent.join(input.name)
        };
        if self
            .selected
            .is_some_and(|s| !s.contains(full_rel.to_str().unwrap_or("")))
            && !paired_dirs
        {
            return Ok(ShapeDecision::omit());
        }
        let mut decision = ShapeDecision::compare(self.recipe, SideDemands::default());
        if self.descend_paired && paired_dirs {
            decision = decision.with_descent(Sides::BOTH, ());
        }
        Ok(decision)
    }
}

struct PerfDeclaredPolicy<'a> {
    base_rel: PathBuf,
    selected: Option<&'a BTreeSet<String>>,
    lane_names: Vec<BTreeSet<OsString>>,
    recipe: ComparisonRecipe,
}

impl ObservationPolicy for PerfDeclaredPolicy<'_> {
    type Context = usize;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> std::result::Result<RootAdmission<usize>, PolicyError> {
        let sides = Sides {
            source: root.source_kind == Some(Kind::Directory),
            target: root.target_kind == Some(Kind::Directory),
        };
        Ok(RootAdmission::Enter {
            context: root.lane,
            sides,
        })
    }

    fn names(
        &self,
        lane: &usize,
        _parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        if self.lane_names[*lane].contains(name) {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(
        &self,
        _: &usize,
        input: ShapeInput<'_>,
    ) -> std::result::Result<ShapeDecision<usize>, PolicyError> {
        let src_kind = input.source_kind.observed().and_then(|a| a.present());
        let tgt_kind = input.target_kind.present();
        let compatible =
            src_kind == tgt_kind && matches!(src_kind, Some(Kind::File | Kind::Symlink));
        if !compatible {
            return Ok(ShapeDecision::omit());
        }
        let full_parent = if self.base_rel.as_os_str().is_empty() {
            input.parent_rel.to_path_buf()
        } else if input.parent_rel.as_os_str().is_empty() {
            self.base_rel.clone()
        } else {
            self.base_rel.join(input.parent_rel)
        };
        let full_rel = if full_parent.as_os_str().is_empty() {
            PathBuf::from(input.name)
        } else {
            full_parent.join(input.name)
        };
        if self
            .selected
            .is_some_and(|s| !s.contains(full_rel.to_str().unwrap_or("")))
        {
            return Ok(ShapeDecision::omit());
        }
        Ok(ShapeDecision::compare(self.recipe, SideDemands::default()))
    }
}

pub fn visible(
    rows: &BTreeMap<(String, String), ReferenceRow>,
    id: &str,
    path: &str,
    spec: &RunSpec,
) -> bool {
    if spec.inspection == Inspection::Immediate {
        return diff_dirs_perf_fixture::plan::parent(path) == spec.directory;
    }
    let mut parent = diff_dirs_perf_fixture::plan::parent(path);
    while !parent.is_empty() {
        if !rows.get(&(id.into(), parent.into())).is_some_and(|r| {
            r.source_kind.as_deref() == Some("directory")
                && r.target_kind.as_deref() == Some("directory")
        }) {
            return false;
        }
        parent = diff_dirs_perf_fixture::plan::parent(parent);
    }
    true
}
