//! Bounded, independently verified replay, not a native campaign observation.
use crate::{
    BUILD_IDENTITY, Result, cases,
    config::{Regime, RunSpec},
    diagnostics::Recorder,
    inspect::{Inputs, Outcome, Prepared},
    oracle, sample,
};
use diff_dirs_perf_fixture::{
    Plan, Ready, canonical,
    layout::inventory::{self, Inventory, Stability},
    sha256, verify, write_record,
};
use diff_dirs_perf_runner::{artifacts, host_lock};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const SCHEMA: &str = "diff-dirs.comparison-profile/v1";
pub const MAX_REPEATS: usize = 10_000;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Workload {
    Run { file: PathBuf },
    Case { id: String },
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub fixture: PathBuf,
    pub workload: Workload,
    pub repeats: usize,
    pub regime: Regime,
}

#[derive(Serialize)]
struct Receipt<'a> {
    schema: &'static str,
    status: &'static str,
    request: &'a Request,
    build: Option<Value>,
    fixture_identity: Option<String>,
    plan_sha256: Option<String>,
    workload: Option<Value>,
    warmup_verified: bool,
    verified_repeats: usize,
    outcome: Option<OutcomeSummary>,
    layout_checked_operations: usize,
    layout_stability: Option<Stability>,
    layout_certified: Option<bool>,
    fixture_postverified: bool,
    error: Option<Failure>,
    postcheck_error: Option<String>,
}

#[derive(Serialize)]
struct Start<'a> {
    schema: &'static str,
    status: &'static str,
    request: &'a Request,
}

#[derive(Serialize)]
struct OutcomeSummary {
    sha256: String,
    coordinates: usize,
    selected: usize,
}

#[derive(Serialize)]
struct Failure {
    stage: &'static str,
    iteration: Option<usize>,
    message: String,
}

struct LayoutBaseline {
    inventory: Inventory,
    required_keys: Vec<String>,
}

/// Create a new output directory outside the fixture. Keep a start record if
/// interrupted and publish a terminal receipt by rename on ordinary return.
pub fn run(request: &Request, output: &Path) -> Result<()> {
    let output = create_output(&request.fixture, output)?;
    let mut receipt = Receipt {
        schema: SCHEMA,
        status: "incomplete",
        request,
        build: None,
        fixture_identity: None,
        plan_sha256: None,
        workload: None,
        warmup_verified: false,
        verified_repeats: 0,
        outcome: None,
        layout_checked_operations: 0,
        layout_stability: None,
        layout_certified: None,
        fixture_postverified: false,
        error: None,
        postcheck_error: None,
    };
    write_record(
        &output.join("request.json"),
        &Start {
            schema: SCHEMA,
            status: "incomplete",
            request,
        },
    )?;
    let mut stage = "request";
    let result = (|| -> Result<()> {
        if !(1..=MAX_REPEATS).contains(&request.repeats) {
            return Err(format!("repeats must be in 1..={MAX_REPEATS}").into());
        }
        stage = "host-lock";
        let _lock = host_lock()?;
        stage = "build-identity";
        receipt.build = Some(json!({
            "binary_sha256": artifacts::sha256(&std::env::current_exe()?)?,
            "compiled_inputs": serde_json::from_str::<Value>(BUILD_IDENTITY)?,
        }));
        stage = "fixture-precheck";
        let ready = verify(&request.fixture)?;
        receipt.fixture_identity = Some(ready.identity()?);
        receipt.plan_sha256 = Some(ready.plan_sha256.clone());

        let mut baseline = None;
        let operation = replay(&ready, &output, &mut baseline, &mut receipt);
        // Even an earlier failure cannot bypass the postcheck after a Ready
        // precheck. Capture final layout after the full logical fixture check.
        if let Err(error) = postcheck(&ready, &output, baseline.as_ref(), &mut receipt) {
            receipt.postcheck_error = Some(error.to_string());
        }
        operation
    })();
    if let Err(error) = result {
        receipt.error.get_or_insert_with(|| Failure {
            stage,
            iteration: None,
            message: error.to_string(),
        });
    } else if let Some(message) = &receipt.postcheck_error {
        receipt.error = Some(Failure {
            stage: "postcheck",
            iteration: None,
            message: message.clone(),
        });
    }
    if receipt.error.is_some() {
        receipt.status = "error";
    } else {
        receipt.status = "complete";
    }
    let temp = output.join(".receipt.json.new");
    let final_path = output.join("receipt.json");
    write_record(&temp, &receipt)?;
    fs::rename(&temp, &final_path)?;
    if let Some(error) = receipt.error {
        return Err(format!("{}: {}; retained {}", error.stage, error.message, final_path.display()).into());
    }
    println!("{}", json!({"profile_receipt":final_path.display().to_string(),"status":receipt.status}));
    Ok(())
}

fn create_output(fixture: &Path, output: &Path) -> Result<PathBuf> {
    let name = output.file_name().ok_or("profile output must name a new directory")?;
    let parent = fs::canonicalize(output.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))?;
    if fs::canonicalize(fixture).is_ok_and(|root| parent.starts_with(root)) {
        return Err("profile output must be outside the fixture".into());
    }
    let output = parent.join(name);
    fs::create_dir(&output)?;
    Ok(output)
}

fn replay(ready: &Ready, output: &Path, baseline: &mut Option<LayoutBaseline>, receipt: &mut Receipt<'_>) -> Result<()> {
    let mut stage = "prepare";
    let mut iteration = None;
    let result = (|| -> Result<()> {
        let (spec, exact) = match &receipt.request.workload {
            Workload::Run { file } => (serde_json::from_slice::<RunSpec>(&fs::read(file)?)?, None),
            Workload::Case { id } => cases::resolve(id, &ready.root, &Plan::read(&ready.root.join("plan.json"))?)?,
        };
        spec.validate()?;
        *baseline = sample::maps(&ready.root, ready, &spec)?.map(|inventory| LayoutBaseline {
            inventory,
            required_keys: Vec::new(),
        });
        if let Some(baseline) = baseline.as_ref() {
            write_record(&output.join("layout-before.json"), &baseline.inventory)?;
        }
        let prepared = Prepared::new(&ready.root, ready, &spec, baseline.as_ref().map(|b| &b.inventory))?;
        if let Some(baseline) = baseline.as_mut() {
            baseline.required_keys = oracle::required_layout_keys(&prepared);
        }
        let before = baseline.as_ref().map(|b| &b.inventory);
        let wide = match (&receipt.request.workload, &exact) {
            (Workload::Case { .. }, None) => Some(cases::wide_group(&prepared).ok_or(cases::NO_WIDE_GROUP)?),
            _ => None,
        };
        let expected = oracle::expected(&prepared, before)?;
        let (desired, owned) = prepared.declaration_identities();
        receipt.workload = Some(json!({
            "run": spec,
            "run_id": spec.identity()?,
            "recipe_id": spec.recipe.id()?,
            "guarantee": spec.recipe.guarantee(),
            "selection_sha256": prepared.selection_sha256,
            "desired_manifest_sha256": desired,
            "owned_manifest_sha256": owned,
            "exact_case": exact,
            "wide_group": wide,
        }));
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(spec.threads.max(1))
            .thread_name(|i| format!("comparison-{i}"))
            .build()?;
        let inputs = prepared.inputs()?;
        let one = |receipt: &mut Receipt<'_>| -> Result<()> {
            let summary = operation(&prepared, &inputs, &pool, &expected, exact.as_ref())?;
            if let Some(before) = before {
                let (after, stable) = check_layout(ready, before)?;
                if !stable.changed.is_empty() {
                    receipt.layout_certified = Some(false);
                    write_record(&output.join("layout-changed.json"), &after)?;
                    return Err("physical fixture layout/binding changed during profile".into());
                }
                receipt.layout_checked_operations += 1;
                let stable = sample::certified(&prepared, &stable);
                receipt.layout_certified = Some(receipt.layout_certified.unwrap_or(true) && stable);
            }
            match &receipt.outcome {
                Some(first) if first.sha256 != summary.sha256 => return Err("outcome digest changed between profile operations".into()),
                None => receipt.outcome = Some(summary),
                _ => (),
            }
            Ok(())
        };
        if receipt.request.regime == Regime::WarmRepeat {
            stage = "warmup";
            one(receipt)?;
            receipt.warmup_verified = true;
        }
        stage = "repeat";
        for n in 1..=receipt.request.repeats {
            iteration = Some(n);
            one(receipt)?;
            receipt.verified_repeats += 1;
        }
        Ok(())
    })();
    if let Err(error) = &result {
        receipt.error = Some(Failure {
            stage,
            iteration,
            message: error.to_string(),
        });
    }
    result
}

fn operation(p: &Prepared, inputs: &Inputs<'_>, pool: &rayon::ThreadPool, expected: &[Outcome], exact: Option<&cases::Case>) -> Result<OutcomeSummary> {
    let mut outcomes = p.run_with_inputs(&Recorder::new(p.spec.threads)?, pool, inputs)?.outcomes;
    summarize(p, expected, exact, &mut outcomes)
}

fn summarize(p: &Prepared, expected: &[Outcome], exact: Option<&cases::Case>, outcomes: &mut Vec<Outcome>) -> Result<OutcomeSummary> {
    let validation = oracle::validate_expected(p, expected, outcomes)?;
    if !validation.valid {
        return Err(format!("independent oracle mismatch ({}): {}", validation.mismatches.len(), validation.mismatches[0]).into());
    }
    if let Some(exact) = exact {
        cases::validate(exact, outcomes)?;
    }
    // Canonical coordinate order makes receipts comparable across pool widths.
    outcomes.sort_unstable_by(|a, b| (&a.destination, &a.path).cmp(&(&b.destination, &b.path)));
    Ok(OutcomeSummary {
        sha256: sha256(&canonical(outcomes)?),
        coordinates: validation.coordinates,
        selected: validation.selected,
    })
}

fn check_layout(ready: &Ready, before: &Inventory) -> Result<(Inventory, Stability)> {
    let after = inventory::inventory(&ready.root, ready, before.options)?;
    let stable = inventory::stable(before, &after)?;
    Ok((after, stable))
}

fn postcheck(ready: &Ready, output: &Path, baseline: Option<&LayoutBaseline>, receipt: &mut Receipt<'_>) -> Result<()> {
    let after_ready = sample::verify_unchanged(&receipt.request.fixture, ready)?;
    receipt.fixture_postverified = true;
    if let Some(baseline) = baseline {
        let (after, stable) = check_layout(&after_ready, &baseline.inventory)?;
        write_record(&output.join("layout-after.json"), &after)?;
        let changed = !stable.changed.is_empty();
        // Any key certified through the loop must still be supported at the end.
        if let Some(certified) = &mut receipt.layout_certified {
            *certified &= !changed && baseline.required_keys.iter().all(|k| stable.stable_supported.contains(k));
        }
        receipt.layout_stability = Some(stable);
        if changed {
            return Err("physical fixture layout/binding changed during profile postcheck".into());
        }
    }
    Ok(())
}
