use crate::{
    Result,
    config::{Measurement, Regime, RunSpec, measurement},
    diagnostics::{self, Recorder},
    inspect::{Outcome, Prepared},
    oracle::{self, Validation},
    recipes::Identity,
};
use diff_dirs_perf_fixture::{
    Ready, canonical,
    layout::inventory::{self, Inventory, Options, Stability},
    sha256, verify, write_record,
};
use diff_dirs_perf_runner::artifacts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, time::Instant};

pub const OBSERVATION_SCHEMA: &str = "diff-dirs.comparison-observation/v1";
pub const TIMER_SCOPE: &str =
    "fresh-session-bind-through-exhaustion-reductions-and-compact-outcome-consumption/v1";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub schema: String,
    pub measurement: Measurement,
    pub binary_sha256: String,
    pub recipe_identity: Identity,
    pub recipe_id: String,
    pub guarantee: String,
    pub run: RunSpec,
    pub run_id: String,
    pub fixture_identity: String,
    pub plan_sha256: String,
    pub selection_sha256: String,
    pub timer_scope: String,
    pub regime: Regime,
    pub api_ns: u128,
    pub preparation_ns: u128,
    pub warmup_ns: u128,
    pub verification_ns: u128,
    pub outcomes: Vec<Outcome>,
    pub outcomes_sha256: String,
    pub outcome_charged_bytes: usize,
    pub declaration_setup_ns: u128,
    pub declaration_payload_bytes: usize,
    pub desired_manifest_sha256: String,
    pub owned_manifest_sha256: String,
    pub source_diagnostics: Vec<Value>,
    pub groups: u64,
    pub route_metadata_checks: u64,
    pub validation: Validation,
    pub phase_counters: Value,
    pub layout_stability: Option<Stability>,
    pub layout_certified: Option<bool>,
    pub cache_protocol: String,
}

pub fn maps(root: &Path, ready: &Ready, spec: &RunSpec) -> Result<Option<Inventory>> {
    if spec.recipe.layout.is_some() {
        Ok(Some(inventory::inventory(root, ready, Options::default())?))
    } else {
        Ok(None)
    }
}
pub fn certified(p: &Prepared, stable: &Stability) -> bool {
    let required = oracle::required_layout_keys(p);
    !required.is_empty()
        && stable.changed.is_empty()
        && required.iter().all(|k| stable.stable_supported.contains(k))
}

pub(crate) fn verify_unchanged(root: &Path, ready: &Ready) -> Result<Ready> {
    let after = verify(root)?;
    if ready.identity()? != after.identity()? {
        return Err("fixture identity changed".into());
    }
    Ok(after)
}

/// Standalone boundary. Campaign children intentionally do NOT acquire the host
/// lock: their parent owns it for the entire balanced cell.
pub fn observe(
    root: &Path,
    spec: &RunSpec,
    regime: Regime,
    evidence: Option<&Path>,
) -> Result<Observation> {
    crate::require_no_profile_instrumentation()?;
    spec.validate()?;
    let start = Instant::now();
    let ready = verify(root)?;
    let before = maps(root, &ready, spec)?;
    if let (Some(stem), Some(maps)) = (evidence, &before) {
        write_record(&stem.with_extension("layout-before.json"), maps)?;
    }
    let prepared = Prepared::new(root, &ready, spec, before.as_ref())?;
    // Exact expected coordinates/predicate acquisition is outside operation time.
    let _ = oracle::expected(&prepared, before.as_ref())?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(spec.threads.max(1))
        .build()?;
    let recorder = Recorder::new(spec.threads)?;
    let preparation_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    if regime == Regime::WarmRepeat {
        let warm = Recorder::new(spec.threads)?;
        let result = prepared.run(&warm, &pool)?;
        if !oracle::validate(&prepared, before.as_ref(), &result.outcomes)?.valid {
            return Err("untimed warmup disagreed with independent oracle".into());
        }
    }
    let warmup_ns = if regime == Regime::WarmRepeat {
        start.elapsed().as_nanos()
    } else {
        0
    };
    let measured = prepared.run(&recorder, &pool)?;
    let start = Instant::now();
    let validation = oracle::validate(&prepared, before.as_ref(), &measured.outcomes)?;
    let phase_counters = recorder.snapshot()?;
    if measurement() == Measurement::Diagnostic {
        diagnostics::validate(
            &phase_counters,
            spec.recipe.content.is_some(),
            spec.recipe.layout.is_some(),
        )?;
    }
    let after_ready = verify_unchanged(root, &ready)?;
    let after = maps(root, &after_ready, spec)?;
    if let (Some(stem), Some(maps)) = (evidence, &after) {
        write_record(&stem.with_extension("layout-after.json"), maps)?;
    }
    let layout_stability = before
        .as_ref()
        .zip(after.as_ref())
        .map(|(a, b)| inventory::stable(a, b))
        .transpose()?;
    let layout_certified = layout_stability.as_ref().map(|s| certified(&prepared, s));
    if layout_stability
        .as_ref()
        .is_some_and(|s| !s.changed.is_empty())
    {
        return Err(
            "physical fixture layout/binding changed during sample; evidence retained".into(),
        );
    }
    let outcomes_sha256 = sha256(&canonical(&measured.outcomes)?);
    let verification_ns = start.elapsed().as_nanos();
    let (desired_manifest_sha256, owned_manifest_sha256) = prepared.declaration_identities();
    Ok(Observation {
        schema: OBSERVATION_SCHEMA.into(),
        measurement: measurement(),
        binary_sha256: artifacts::sha256(&std::env::current_exe()?)?,
        recipe_identity: spec.recipe.identity()?,
        recipe_id: spec.recipe.id()?,
        guarantee: spec.recipe.guarantee().into(),
        run: spec.clone(),
        run_id: spec.identity()?,
        fixture_identity: ready.identity()?,
        plan_sha256: ready.plan_sha256.clone(),
        selection_sha256: prepared.selection_sha256,
        timer_scope: TIMER_SCOPE.into(),
        regime,
        api_ns: measured.api_ns,
        preparation_ns,
        warmup_ns,
        verification_ns,
        outcomes: measured.outcomes,
        outcomes_sha256,
        outcome_charged_bytes: measured.outcome_charged_bytes,
        declaration_setup_ns: measured.declaration_setup_ns,
        declaration_payload_bytes: prepared.declaration_payload_bytes,
        desired_manifest_sha256,
        owned_manifest_sha256,
        source_diagnostics: measured.source_diagnostics,
        groups: measured.groups,
        route_metadata_checks: measured.route_metadata_checks,
        validation,
        phase_counters,
        layout_stability,
        layout_certified,
        cache_protocol:
            "full exact fixture verification before each attempt; optional identical warm-repeat; fresh core sessions; OS residency unmeasured; no cache drops"
                .into(),
    })
}

pub struct ExpectedSample<'a> {
    pub spec: &'a RunSpec,
    pub regime: Regime,
    pub ready: &'a Ready,
    pub binary: &'a str,
    pub prepared: &'a Prepared,
    pub baseline: Option<&'a Inventory>,
    pub kind: Measurement,
}
pub fn validate(row: &Observation, expected: ExpectedSample<'_>) -> Result<()> {
    if !oracle::validate(expected.prepared, expected.baseline, &row.outcomes)?.valid {
        return Err("comparison outcomes disagree with independent predicate oracle".into());
    }
    validate_identity(row, expected)
}

/// Shared live/retained identity, coordinate and resource contract. Exact logical
/// predicate validation remains live's independent oracle responsibility; retained
/// reports also bind the original raw child row rather than recreating old bytes.
pub fn validate_identity(row: &Observation, expected: ExpectedSample<'_>) -> Result<()> {
    let ExpectedSample {
        spec,
        regime,
        ready,
        binary,
        prepared: p,
        baseline: _,
        kind,
    } = expected;
    if row.schema != OBSERVATION_SCHEMA
        || row.measurement != kind
        || row.binary_sha256 != binary
        || row.recipe_identity != spec.recipe.identity()?
        || row.recipe_id != spec.recipe.id()?
        || row.guarantee != spec.recipe.guarantee()
        || row.run != *spec
        || row.run_id != spec.identity()?
        || row.fixture_identity != ready.identity()?
        || row.plan_sha256 != ready.plan_sha256
        || row.selection_sha256 != p.selection_sha256
        || (
            row.desired_manifest_sha256.clone(),
            row.owned_manifest_sha256.clone(),
        ) != p.declaration_identities()
        || row.timer_scope != TIMER_SCOPE
        || row.regime != regime
        || row.api_ns == 0
        || row.outcomes.len() > spec.max_outcomes
        || row.outcome_charged_bytes > spec.max_outcome_bytes
        || row.outcomes_sha256 != sha256(&canonical(&row.outcomes)?)
    {
        return Err("comparison observation identity/bounds mismatch".into());
    }
    oracle::validate_coordinates(p, &row.outcomes)?;
    if !row.validation.valid
        || !row.validation.mismatches.is_empty()
        || row.validation.coordinates != row.outcomes.len()
        || row.validation.selected != row.outcomes.iter().filter(|o| o.selected).count()
    {
        return Err("invalid comparison validation record".into());
    }
    match kind {
        Measurement::Timing if !row.phase_counters.is_null() => {
            return Err("timing rows cannot contain diagnostic counters".into());
        }
        Measurement::Diagnostic => diagnostics::validate(
            &row.phase_counters,
            spec.recipe.content.is_some(),
            spec.recipe.layout.is_some(),
        )?,
        _ => (),
    }
    if spec.recipe.layout.is_none() != row.layout_stability.is_none()
        || row
            .layout_stability
            .as_ref()
            .is_some_and(|s| !s.changed.is_empty())
    {
        return Err("missing/changed layout evidence".into());
    }
    if row.layout_certified != row.layout_stability.as_ref().map(|s| certified(p, s)) {
        return Err("layout certification disagrees with supported stable cohort".into());
    }
    Ok(())
}

pub fn environment() -> Value {
    json!({"kernel":std::fs::read_to_string("/proc/sys/kernel/osrelease").ok(),
    "cpu":std::fs::read_to_string("/proc/cpuinfo").ok(),"memory":std::fs::read_to_string("/proc/meminfo").ok(),
    "mount_namespace":std::fs::read_link("/proc/self/ns/mnt").ok(),"boot_id":std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()})
}
