use crate::{
    Result,
    config::{Inspection, Measurement, Regime, ResolvedCell},
    sample::{OBSERVATION_SCHEMA, Observation, TIMER_SCOPE},
};
use diff_dirs_perf_fixture::{canonical, sha256};
use diff_dirs_perf_runner::{artifacts::Control, execution::Sample, report};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path};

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
    let (Ok(a), Ok(b)) = (serde_json::from_value::<Pairing>(va.clone()), serde_json::from_value::<Pairing>(vb.clone())) else {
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
            let a = p["baseline_sample"].as_u64().and_then(|n| samples.get(n as usize));
            let b = p["candidate_sample"].as_u64().and_then(|n| samples.get(n as usize));
            a.zip(b).is_some_and(|(a, b)| eligible(a, b))
        })
        .collect()
}
fn cell(root: &Path) -> Result<Value> {
    let campaign: Value = serde_json::from_slice(&fs::read(root.join("campaign.json"))?)?;
    let complete: Value = serde_json::from_slice(&fs::read(root.join("summary.json"))?)?;
    let controls: Vec<Control> = serde_json::from_value(campaign["controls"].clone())?;
    let order: Vec<Vec<usize>> = serde_json::from_value(campaign["blocks"].clone())?;
    let definition: ResolvedCell = serde_json::from_value(campaign["workload"]["cell"].clone())?;
    let measurement: Measurement = serde_json::from_value(campaign["workload"]["measurement"].clone())?;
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
        if s.sequence != sequence || s.block != block || s.position != position || controls.get(index).is_none_or(|c| c.label != s.label) {
            return Err("comparison chronology mismatch".into());
        }
        if s.error.is_none() && (s.api_ns.is_none_or(|n| n == 0) || s.native_ns.is_some()) {
            return Err("successful comparison row has invalid timer scope".into());
        }
        if s.error.is_none() {
            let observed: Observation = serde_json::from_value(s.details["observation"].clone())?;
            let spec = &definition.controls.iter().find(|(id, _)| *id == s.label).ok_or("unbound retained control")?.1;
            let c = &controls[index];
            if observed.schema != OBSERVATION_SCHEMA
                || observed.measurement != measurement
                || observed.run != *spec
                || observed.run_id != spec.identity()?
                || observed.recipe_identity != spec.recipe.identity()?
                || observed.recipe_id != spec.recipe.id()?
                || observed.binary_sha256 != c.sha256
                || observed.api_ns != s.api_ns.unwrap()
                || observed.timer_scope != TIMER_SCOPE
                || !observed.validation.valid
                || !observed.validation.mismatches.is_empty()
                || observed.outcomes_sha256 != sha256(&canonical(&observed.outcomes)?)
                || observed.fixture_identity != campaign["workload"]["fixture_identity"]
                || observed.plan_sha256 != campaign["workload"]["plan_sha256"]
                || observed.outcomes.len() > spec.max_outcomes
                || observed.outcome_charged_bytes > spec.max_outcome_bytes
            {
                return Err("retained successful observation identity/validation mismatch".into());
            }
            if measurement == Measurement::Diagnostic {
                crate::diagnostics::validate(&observed.phase_counters, spec.recipe.content.is_some(), spec.recipe.layout.is_some())?;
            } else if !observed.phase_counters.is_null() {
                return Err("diagnostics in retained timing observation".into());
            }
            let pairing: Pairing = serde_json::from_value(s.details["pairing"].clone())?;
            if pairing.predicate != spec.recipe.predicate()
                || pairing.coverage != observed.selection_sha256
                || pairing.layout_certified != observed.layout_certified
                || pairing.measurement != measurement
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
                return Err("retained pairing certificate disagrees with immutable run/observation".into());
            }
        }
    }
    let pairs = pairs(&samples, &controls);
    let raw_pairs = if controls.len() > 1 { report::pairs(&samples, &controls).len() } else { 0 };
    let rows=samples.iter().map(|s|json!({"sequence":s.sequence,"label":s.label,"error":s.error,"api_ns":s.api_ns,"process_ns":s.process_ns,
        "preparation_ns":s.preparation_ns,"verification_ns":s.verification_ns,"rusage":s.details["child_process"],"validation":s.details["observation"]["validation"],
        "source_diagnostics":s.details["observation"]["source_diagnostics"],"work":s.details["observation"]["phase_counters"]["work"],
        "layout_certified":s.details["pairing"]["layout_certified"],"guarantee":s.details["observation"]["guarantee"]})).collect::<Vec<_>>();
    Ok(
        json!({"passed":complete["passed"],"samples":rows,"failed_samples":samples.iter().filter(|s|s.error.is_some()).count(),
        "excluded_ratios":raw_pairs-pairs.len(),"exclusion":"diagnostic measurement, uncertified full layout coverage, or nonidentical predicate/coverage/scope/regime/N/resources/fixture cell",
        "paired_spreads":report::spreads(&pairs),"pairs":pairs}),
    )
}
pub fn retained(root: &Path) -> Result<Value> {
    let manifest: Value = serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let complete: Value = serde_json::from_slice(&fs::read(root.join("complete.json"))?)?;
    if manifest["schema"] != "diff-dirs.comparison-campaign/v1" || complete["schema"] != "diff-dirs.comparison-campaign-complete/v1" {
        return Err("unsupported campaign or incomplete run".into());
    }
    let mut cells = serde_json::Map::new();
    for c in manifest["cells"].as_array().ok_or("missing cells")? {
        let id = c["id"].as_str().ok_or("missing cell ID")?;
        cells.insert(id.into(), cell(&root.join(id))?);
    }
    Ok(
        json!({"passed":complete["passed"],"poisoned_fixture":complete["poisoned_fixture"],"measurement":manifest["measurement"],"cells":cells,
        "interpretation":"descriptive paired API spreads only; process wall/CPU/RSS separate; diagnostics never timing ratios; no promised speedup, significance, cold-cache or physical-I/O throughput claim"}),
    )
}
