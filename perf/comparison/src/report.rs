use crate::{
    Result,
    campaign::{Completion, Manifest},
    config::{Inspection, Matrix, Measurement, Regime, ResolvedCell, RunSpec},
    inspect::Prepared,
    oracle,
    sample::{self, ExpectedSample, Observation, TIMER_SCOPE},
};
use diff_dirs_perf_fixture::{
    canonical,
    layout::{
        self,
        inventory::{self, Inventory},
    },
    oracle::{Binding, ReferenceRow},
    sha256,
};
use diff_dirs_perf_runner::{artifacts::Control, execution::Sample, report};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Pairing {
    predicate: String,
    coverage: String,
    layout_certified: Option<bool>,
    measurement: Measurement,
    timer_scope: String,
    regime: Regime,
    inspection: Inspection,
    directory: String,
    destinations: Vec<String>,
    threads: usize,
    max_outcomes: usize,
    max_outcome_bytes: usize,
    fixture: String,
    plan: String,
}
pub fn eligible(a: &Sample, b: &Sample) -> bool {
    if a.error.is_some() || b.error.is_some() {
        return false;
    }
    let (va, vb) = (&a.details["pairing"], &b.details["pairing"]);
    let (Ok(a), Ok(b)) = (
        serde_json::from_value::<Pairing>(va.clone()),
        serde_json::from_value::<Pairing>(vb.clone()),
    ) else {
        return false;
    };
    a == b
        && va.get("layout_certified").is_some()
        && vb.get("layout_certified").is_some()
        && a.measurement == Measurement::Timing
        && a.layout_certified != Some(false)
        && a.timer_scope == TIMER_SCOPE
        && !a.predicate.is_empty()
        && !a.coverage.is_empty()
        && !a.fixture.is_empty()
        && !a.plan.is_empty()
        && !a.destinations.is_empty()
        && a.max_outcomes > 0
        && a.max_outcome_bytes > 0
}
pub fn pairs(samples: &[Sample], controls: &[Control]) -> Vec<Value> {
    if controls.len() < 2 {
        return Vec::new();
    }
    report::pairs(samples, controls)
        .into_iter()
        .filter(|p| {
            let a = p["baseline_sample"]
                .as_u64()
                .and_then(|n| samples.get(n as usize));
            let b = p["candidate_sample"]
                .as_u64()
                .and_then(|n| samples.get(n as usize));
            a.zip(b).is_some_and(|(a, b)| eligible(a, b))
        })
        .collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellWorkload {
    schema: String,
    cell: ResolvedCell,
    measurement: Measurement,
    regime: Regime,
    fixture_identity: String,
    plan_sha256: String,
    poisoned: Option<String>,
    layout_coverage: Option<inventory::Coverage>,
    timer_scope: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellCampaign {
    schema: u32,
    controls: Vec<Control>,
    seed: u64,
    blocks: Vec<Vec<usize>>,
    initial_error: Option<String>,
    workload: CellWorkload,
    artifact_preservation_ns: u128,
    initial_verification_ns: u128,
    runner: Value,
    runner_sha256: String,
    sampling: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalChecks {
    fixture_unchanged: bool,
    poisoned: bool,
    measurement: Measurement,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellSummary {
    passed: bool,
    failed_samples: usize,
    final_error: Option<String>,
    final_checks: Option<FinalChecks>,
    final_verification_ns: u128,
    paired_spreads: Value,
    pairs: Value,
    interpretation: String,
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// Bound realization metadata suffices to reconstruct coordinate/shape/selection
/// identities without reading current fixture paths. Historical exact byte/link
/// verdicts remain bound to the original independently validated raw child row;
/// this does not pretend to reacquire historical file bodies.
fn references(
    manifest: &Manifest,
    spec: &RunSpec,
) -> Result<BTreeMap<(String, String), ReferenceRow>> {
    let tree = |id: &str| -> Result<BTreeMap<String, Binding>> {
        let inventory = manifest
            .source_realization
            .inventories
            .get(id)
            .ok_or("missing retained tree inventory")?;
        let mut out = BTreeMap::new();
        for b in &inventory.bindings {
            if !crate::config::relative(&b.path)
                || !matches!(b.kind.as_str(), "file" | "link" | "directory")
                || out.insert(b.path.clone(), b.clone()).is_some()
            {
                return Err("invalid/duplicate retained logical coordinate".into());
            }
        }
        if out.get("").is_none_or(|b| b.kind != "directory") {
            return Err("missing retained directory root".into());
        }
        Ok(out)
    };
    let source = tree("source")?;
    let mut out = BTreeMap::new();
    for id in &spec.destination_ids {
        let target = tree(&format!("destinations/{id}"))?;
        for path in source.keys().chain(target.keys()).collect::<BTreeSet<_>>() {
            let (a, b) = (source.get(path), target.get(path));
            let both = a.zip(b);
            let kind_equal = both.is_some_and(|(a, b)| a.kind == b.kind);
            let row = ReferenceRow {
                destination: id.clone(),
                path: path.clone(),
                source_kind: a.map(|b| b.kind.clone()),
                target_kind: b.map(|b| b.kind.clone()),
                kind_equal,
                size_equal: both.map(|(a, b)| a.size == b.size),
                mtime_equal: both.map(|(a, b)| {
                    (a.mtime_seconds, a.mtime_nanoseconds) == (b.mtime_seconds, b.mtime_nanoseconds)
                }),
                mode_equal: both.map(|(a, b)| a.mode == b.mode),
                bytes_equal: None,
                link_equal: None,
                mutation_classes: Vec::new(),
            };
            out.insert((id.clone(), path.clone()), row);
        }
    }
    Ok(out)
}

fn maps(path: &Path, manifest: &Manifest) -> Result<Inventory> {
    let maps: Inventory = read(path)?;
    let mut bindings = BTreeMap::new();
    for (tree, inventory) in &manifest.source_realization.inventories {
        for b in &inventory.bindings {
            if b.kind == "file" && bindings.insert(format!("{tree}/{}", b.path), b).is_some() {
                return Err("duplicate layout object".into());
            }
        }
    }
    if maps.schema != inventory::INVENTORY_SCHEMA
        || maps.profile != layout::PROFILE
        || maps.fixture_root != manifest.fixture.root
        || maps.ready_identity != manifest.fixture.identity()?
        || maps.plan_sha256 != manifest.fixture.plan_sha256
        || maps.options != inventory::Options::default()
        || maps.files.keys().ne(bindings.keys())
        || maps.coverage != inventory::coverage(&maps.files, maps.options.scope)
    {
        return Err("retained layout inventory binding/coverage mismatch".into());
    }
    for (key, evidence) in &maps.files {
        if let Some(o) = evidence.observation() {
            if o.path != manifest.fixture.root.join(key)
                || o.schema != layout::OBSERVATION_SCHEMA
                || o.profile != layout::PROFILE
                || o.scope != maps.options.scope
            {
                return Err("retained layout observation path/profile/scope mismatch".into());
            }
            if let Some(ob) = &o.before {
                let b = bindings[key];
                if ob.device != b.device
                    || ob.inode != b.inode
                    || ob.size != b.size
                    || ob.mode & 0o777 != b.mode
                    || ob.mtime_seconds != b.mtime_seconds
                    || ob.mtime_nanoseconds != b.mtime_nanoseconds
                {
                    return Err("retained layout object differs from bound realization".into());
                }
            }
        }
    }
    Ok(maps)
}

fn cell(
    root: &Path,
    manifest: &Manifest,
    definition: &ResolvedCell,
    global: Option<&Inventory>,
) -> Result<Value> {
    let campaign: CellCampaign = read(&root.join("campaign.json"))?;
    let complete: CellSummary = read(&root.join("summary.json"))?;
    let controls = &campaign.controls;
    let order = if controls.len() == 1 && manifest.blocks > 0 {
        vec![vec![0]; manifest.blocks]
    } else {
        diff_dirs_perf_runner::scheduling::schedule(controls.len(), manifest.blocks, manifest.seed)?
    };
    let workload = &campaign.workload;
    if campaign.schema != 2
        || campaign.seed != manifest.seed
        || campaign.blocks != order
        || campaign.initial_error.is_some()
        || workload.schema != "diff-dirs.comparison-cell/v1"
        || workload.cell != *definition
        || workload.measurement != manifest.measurement
        || workload.regime != manifest.regime
        || workload.fixture_identity != manifest.fixture.identity()?
        || workload.plan_sha256 != manifest.fixture.plan_sha256
        || workload.timer_scope != TIMER_SCOPE
        || controls.len() != definition.controls.len()
    {
        return Err("retained cell definition/schedule/identity mismatch".into());
    }
    // These fields are retained observations, not inputs to semantic pairing.
    let _ = (
        &campaign.runner,
        &campaign.runner_sha256,
        &campaign.sampling,
        campaign.artifact_preservation_ns,
        campaign.initial_verification_ns,
        complete.final_verification_ns,
        &complete.paired_spreads,
        &complete.pairs,
        &complete.interpretation,
    );
    for (c, (id, spec)) in controls.iter().zip(&definition.controls) {
        if c.label != *id
            || c.mode != spec.identity()?
            || c.sha256 != manifest.build.sha256
            || c.provenance != manifest.build.provenance
            || c.provenance_sha256 != manifest.build.provenance_sha256
            || diff_dirs_perf_runner::artifacts::sha256(&root.join("artifacts").join(id))?
                != c.sha256
        {
            return Err("retained control differs from bound build/run/artifact".into());
        }
    }
    let layout = definition.controls[0].1.recipe.layout.is_some();
    let initial = if layout {
        let initial = maps(&root.join("initial-layout.json"), manifest)?;
        let global = global.ok_or("missing global initial layout evidence")?;
        if !inventory::stable(global, &initial)?.changed.is_empty()
            || workload.layout_coverage.as_ref() != Some(&initial.coverage)
        {
            return Err("changed/mismatched cell initial layout".into());
        }
        Some(initial)
    } else {
        if workload.layout_coverage.is_some() {
            return Err("layout coverage on a non-layout cell".into());
        }
        None
    };
    let samples = fs::read_to_string(root.join("samples.jsonl"))?
        .lines()
        .map(serde_json::from_str::<Sample>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if controls.is_empty() || samples.len() != order.iter().map(Vec::len).sum::<usize>() {
        return Err("incomplete comparison chronology".into());
    }
    for (sequence, (block, position, index)) in order
        .iter()
        .enumerate()
        .flat_map(|(b, r)| r.iter().enumerate().map(move |(p, i)| (b, p, *i)))
        .enumerate()
    {
        let s = &samples[sequence];
        if s.sequence != sequence
            || s.block != block
            || s.position != position
            || controls.get(index).is_none_or(|c| c.label != s.label)
        {
            return Err("comparison chronology mismatch".into());
        }
        if s.error.is_none() && (s.api_ns.is_none_or(|n| n == 0) || s.native_ns.is_some()) {
            return Err("successful comparison row has invalid timer scope".into());
        }
        if s.error.is_none() {
            if workload.poisoned.is_some() {
                return Err("successful child launched on poisoned fixture".into());
            }
            let stem = root.join(format!("sample-{:04}-{}", s.sequence, s.label));
            let text = fs::read_to_string(stem.with_extension("stdout"))?;
            if text.lines().count() != 1
                || serde_json::from_str::<Value>(&text)? != s.details["observation"]
            {
                return Err("retained child stdout differs from successful sample".into());
            }
            let observed: Observation = serde_json::from_str(&text)?;
            let spec = &definition
                .controls
                .iter()
                .find(|(id, _)| *id == s.label)
                .ok_or("unbound retained control")?
                .1;
            let c = &controls[index];
            let process: Value = read(&stem.with_extension("json"))?;
            let run: RunSpec = read(&stem.with_extension("run.json"))?;
            if run != *spec
                || process != s.details["child_process"]
                || s.exit_code != Some(0)
                || process["code"] != 0
                || process["timed_out"] != false
                || !process["signal"].is_null()
                || process["elapsed_ns"] != json!(s.process_ns)
                || observed.api_ns != s.api_ns.unwrap()
                || process["argv"]
                    != json!(
                        std::iter::once(c.binary.display().to_string())
                            .chain(s.argv.clone())
                            .collect::<Vec<_>>()
                    )
                || s.argv.len() != 9
                || s.argv[0] != "sample"
                || s.argv[1] != manifest.fixture.root.to_string_lossy()
                || s.argv[2] != "--run"
                || s.argv[4] != "--regime"
                || s.argv[5]
                    != match manifest.regime {
                        Regime::Preverified => "preverified",
                        Regime::WarmRepeat => "warm-repeat",
                    }
                || s.argv[6] != "--evidence-stem"
                || s.argv[8] != "--parent-lock-held"
            {
                return Err("retained child process/run/measurement binding mismatch".into());
            }
            let before = if layout {
                Some(maps(
                    &stem.with_extension("parent-layout-before.json"),
                    manifest,
                )?)
            } else {
                None
            };
            let prepared = Prepared::from_reference(
                &manifest.fixture,
                spec,
                references(manifest, spec)?,
                before.as_ref(),
            )?;
            sample::validate_identity(
                &observed,
                ExpectedSample {
                    spec,
                    regime: manifest.regime,
                    ready: &manifest.fixture,
                    binary: &c.sha256,
                    prepared: &prepared,
                    baseline: before.as_ref(),
                    kind: manifest.measurement,
                },
            )?;
            if let Some(before) = &before {
                let after = maps(&stem.with_extension("parent-layout-after.json"), manifest)?;
                let child_before = maps(&stem.with_extension("layout-before.json"), manifest)?;
                let child_after = maps(&stem.with_extension("layout-after.json"), manifest)?;
                oracle::validate_retained_predicates(
                    &prepared,
                    Some(&child_before),
                    &observed.outcomes,
                )?;
                let start = inventory::stable(initial.as_ref().unwrap(), before)?;
                let parent = inventory::stable(before, &after)?;
                let child = inventory::stable(&child_before, &child_after)?;
                let enter = inventory::stable(before, &child_before)?;
                let leave = inventory::stable(&child_after, &after)?;
                if [&start, &parent, &child, &enter, &leave]
                    .iter()
                    .any(|s| !s.changed.is_empty())
                    || json!(start) != s.details["layout_start"]
                    || json!(parent) != s.details["layout_post"]
                    || observed.layout_stability.as_ref() != Some(&child)
                    || observed.layout_certified != Some(sample::certified(&prepared, &parent))
                    || observed.layout_certified
                        != Some(
                            sample::certified(&prepared, &enter)
                                && sample::certified(&prepared, &leave)
                                && sample::certified(&prepared, &child),
                        )
                {
                    return Err(
                        "retained layout certificate disagrees with independent pre/post evidence"
                            .into(),
                    );
                }
            } else {
                oracle::validate_retained_predicates(&prepared, None, &observed.outcomes)?;
            }
            let pairing: Pairing = serde_json::from_value(s.details["pairing"].clone())?;
            if pairing.predicate != spec.recipe.predicate()
                || pairing.coverage != observed.selection_sha256
                || pairing.layout_certified != observed.layout_certified
                || pairing.measurement != manifest.measurement
                || pairing.timer_scope != TIMER_SCOPE
                || pairing.regime != observed.regime
                || pairing.inspection != spec.inspection
                || pairing.directory != spec.directory
                || pairing.destinations != spec.destination_ids
                || pairing.threads != spec.threads
                || pairing.fixture != observed.fixture_identity
                || pairing.plan != observed.plan_sha256
                || pairing.max_outcomes != spec.max_outcomes
                || pairing.max_outcome_bytes != spec.max_outcome_bytes
            {
                return Err(
                    "retained pairing certificate disagrees with immutable run/observation".into(),
                );
            }
        }
    }
    let failed = samples.iter().filter(|s| s.error.is_some()).count();
    let final_ok = match (&complete.final_error, &complete.final_checks) {
        (None, Some(c))
            if c.fixture_unchanged && !c.poisoned && c.measurement == manifest.measurement =>
        {
            true
        }
        (Some(_), None) => false,
        _ => return Err("inconsistent retained final checks".into()),
    };
    let passed = failed == 0 && final_ok;
    if complete.failed_samples != failed || complete.passed != passed {
        return Err("retained cell completion contradicts actual attempts/final checks".into());
    }
    let pairs = pairs(&samples, controls);
    let raw_pairs = if controls.len() > 1 {
        report::pairs(&samples, controls).len()
    } else {
        0
    };
    let rows=samples.iter().map(|s|json!({"sequence":s.sequence,"label":s.label,"error":s.error,"api_ns":s.api_ns,"process_ns":s.process_ns,
        "preparation_ns":s.preparation_ns,"verification_ns":s.verification_ns,"rusage":s.details["child_process"],"validation":s.details["observation"]["validation"],
        "source_diagnostics":s.details["observation"]["source_diagnostics"],"work":s.details["observation"]["phase_counters"]["work"],
        "layout_certified":s.details["pairing"]["layout_certified"],"guarantee":s.details["observation"]["guarantee"]})).collect::<Vec<_>>();
    Ok(
        json!({"passed":passed,"samples":rows,"failed_samples":failed,
        "excluded_ratios":raw_pairs-pairs.len(),"exclusion":"diagnostic measurement, uncertified full layout coverage, or nonidentical predicate/coverage/scope/regime/N/resources/fixture cell",
        "paired_spreads":report::spreads(&pairs),"pairs":pairs}),
    )
}
pub fn retained(root: &Path) -> Result<Value> {
    let manifest: Manifest = read(&root.join("manifest.json"))?;
    crate::build::require_native_provenance(&manifest.build.provenance)?;
    let complete: Completion = read(&root.join("complete.json"))?;
    let matrix: Matrix = read(&root.join("matrix.json"))?;
    if manifest.schema != "diff-dirs.comparison-campaign/v1"
        || complete.schema != "diff-dirs.comparison-campaign-complete/v1"
        || matrix.resolve()? != manifest.cells
        || sha256(&canonical(&matrix)?) != manifest.matrix_sha256
        || complete.cells
            != manifest
                .cells
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>()
        || manifest.fixture.schema != "diff-dirs.fixture-ready/v1"
        || manifest.fixture.state != "ready"
        || manifest.fixture.records.get("plan.json") != Some(&manifest.fixture.plan_sha256)
        || manifest.source_realization.schema != "diff-dirs.fixture-realization/v1"
        || manifest.source_realization.source_before != manifest.source_realization.source_after
        || manifest.source_realization.root != manifest.fixture.root
        || manifest.source_realization.fingerprints != manifest.fixture.fingerprints
        || manifest.fixture.records.get("realization.json")
            != Some(&sha256(&canonical(&manifest.source_realization)?))
        || manifest.build.provenance["schema"] != "diff-dirs.comparison-build/v1"
        || manifest.build.provenance["locked"] != true
        || manifest.build.provenance["measurement"] != json!(manifest.measurement)
        || manifest.build.provenance["binary_sha256"] != manifest.build.sha256
        || sha256(&canonical(&manifest.build.provenance)?) != manifest.build.provenance_sha256
    {
        return Err("unsupported campaign or incomplete run".into());
    }
    let global = if manifest
        .cells
        .iter()
        .any(|c| c.controls[0].1.recipe.layout.is_some())
    {
        Some(maps(&root.join("initial-layout.json"), &manifest)?)
    } else {
        None
    };
    let mut cells = serde_json::Map::new();
    for c in &manifest.cells {
        cells.insert(
            c.id.clone(),
            cell(&root.join(&c.id), &manifest, c, global.as_ref())?,
        );
    }
    let passed = complete.poisoned_fixture.is_none() && cells.values().all(|c| c["passed"] == true);
    if complete.passed != passed {
        return Err("retained campaign completion contradicts cell results/poison state".into());
    }
    Ok(
        json!({"passed":passed,"poisoned_fixture":complete.poisoned_fixture,"measurement":manifest.measurement,"cells":cells,
        "interpretation":"descriptive paired API spreads only; process wall/CPU/RSS separate; diagnostics never timing ratios; no promised speedup, significance, cold-cache or physical-I/O throughput claim"}),
    )
}
