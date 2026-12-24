use crate::{
    Result, build,
    config::{Matrix, Measurement, Regime, ResolvedCell},
    inspect::Prepared,
    report,
    sample::{self, Observation},
};
use diff_dirs_perf_fixture::{
    Plan, Ready, canonical,
    layout::inventory::{self, Inventory},
    materialize::Realization,
    sha256, verify, write_record,
};
use diff_dirs_perf_runner::{
    artifacts::Control,
    execution::{self, Sample, Workload},
    fixture::fresh_path,
    process,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: String,
    pub cells: Vec<ResolvedCell>,
    pub matrix_sha256: String,
    pub fixture: Ready,
    pub regime: Regime,
    pub blocks: usize,
    pub seed: u64,
    pub measurement: Measurement,
    pub build: Control,
    pub host: Value,
    pub source_realization: Realization,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Completion {
    pub schema: String,
    pub passed: bool,
    pub poisoned_fixture: Option<String>,
    pub cells: Vec<String>,
}

pub fn campaign(
    root: &Path,
    output: &Path,
    build_path: &Path,
    matrix: &Matrix,
    blocks: usize,
    seed: u64,
    regime: Regime,
) -> Result<bool> {
    crate::require_no_profile_instrumentation()?;
    let cells = matrix.resolve()?;
    let build = build::read(build_path)?;
    let kind: Measurement = serde_json::from_value(build.provenance["measurement"].clone())?;
    let root = fs::canonicalize(root)?;
    let output = fresh_path(output)?;
    if output.starts_with(&root) {
        return Err("campaign output must be outside immutable fixture".into());
    }
    // Root preparation is also cooperative; timed cells hold the same lock through
    // all child attempts. No timing begins until this and every build have ended.
    let (ready, global_maps) = {
        let _lock = diff_dirs_perf_runner::host_lock()?;
        let ready = verify(&root)?;
        let maps = cells
            .iter()
            .flat_map(|c| &c.controls)
            .find(|(_, s)| s.recipe.layout.is_some())
            .map(|(_, s)| sample::maps(&root, &ready, s))
            .transpose()?
            .flatten();
        (ready, maps)
    };
    let plan = Plan::read(&root.join("plan.json"))?;
    for cell in &cells {
        validate_strata(cell, &plan)?;
    }
    fs::create_dir(&output)?;
    if let Some(maps) = &global_maps {
        write_record(&output.join("initial-layout.json"), maps)?;
    }
    write_record(&output.join("matrix.json"), matrix)?;
    write_record(
        &output.join("manifest.json"),
        &Manifest {
            schema: "diff-dirs.comparison-campaign/v1".into(),
            cells: cells.clone(),
            matrix_sha256: sha256(&canonical(matrix)?),
            fixture: ready.clone(),
            regime,
            blocks,
            seed,
            measurement: kind,
            build: build.clone(),
            host: sample::environment(),
            source_realization: serde_json::from_slice(&fs::read(root.join("realization.json"))?)?,
        },
    )?;
    let mut poison = None;
    let mut passed = true;
    for cell in &cells {
        let path = output.join(&cell.id);
        let controls = cell
            .controls
            .iter()
            .map(|(id, spec)| {
                let mut c = build.clone();
                c.label = id.clone();
                c.mode = spec.identity().expect("validated spec");
                c
            })
            .collect::<Vec<_>>();
        let mut workload = ComparisonWorkload {
            root: root.clone(),
            output: path.clone(),
            ready: ready.clone(),
            cell: cell.clone(),
            kind,
            regime,
            initial_maps: global_maps.clone(),
            poison: &mut poison,
        };
        let result = if controls.len() == 1 {
            execution::single(&path, &controls[0], blocks, seed, &mut workload)
        } else {
            execution::balanced(&path, &controls, blocks, seed, &mut workload)
        };
        match result {
            Ok(ok) => passed &= ok,
            Err(error) => {
                write_record(
                    &output.join(format!("{}-failure.json", cell.id)),
                    &json!({"error":error.to_string(),"scope":"cell initialization/engine, not complete chronology"}),
                )?;
                return Err(error);
            }
        }
    }
    write_record(
        &output.join("complete.json"),
        &Completion {
            schema: "diff-dirs.comparison-campaign-complete/v1".into(),
            passed,
            poisoned_fixture: poison,
            cells: cells.iter().map(|c| c.id.clone()).collect(),
        },
    )?;
    Ok(passed)
}
fn validate_strata(cell: &ResolvedCell, plan: &Plan) -> Result<()> {
    if !cell.homogeneous {
        return Ok(());
    }
    let ids = &cell.controls[0].1.destination_ids;
    let mut first = None;
    for id in ids {
        let d = plan
            .spec
            .destinations
            .iter()
            .find(|d| d.id == *id)
            .ok_or("unknown homogeneous destination")?;
        let definition = canonical(&(&d.profile, &d.quotas, d.structural_subtrees))?;
        if first.as_ref().is_some_and(|f| *f != definition) {
            return Err("homogeneous scaling cell selected heterogeneous mutation strata".into());
        }
        first = Some(definition);
    }
    Ok(())
}
pub struct ComparisonWorkload<'a> {
    pub root: PathBuf,
    pub output: PathBuf,
    pub ready: Ready,
    pub cell: ResolvedCell,
    pub kind: Measurement,
    pub regime: Regime,
    pub initial_maps: Option<Inventory>,
    pub poison: &'a mut Option<String>,
}
impl ComparisonWorkload<'_> {
    fn check_fixture(&mut self) -> Result<()> {
        if let Some(reason) = &self.poison {
            return Err(format!("poisoned fixture: {reason}; no further child launched").into());
        }
        match verify(&self.root) {
            Ok(ready) if ready.identity()? == self.ready.identity()? => Ok(()),
            result => {
                let reason = match result {
                    Ok(_) => "Ready identity changed".into(),
                    Err(e) => e.to_string(),
                };
                *self.poison = Some(reason.clone());
                Err(format!("fixture invalidated: {reason}").into())
            }
        }
    }
    fn stable(&mut self, before: &Inventory, after: &Inventory) -> Result<inventory::Stability> {
        let stable = inventory::stable(before, after)?;
        if !stable.changed.is_empty() {
            let reason = format!("physical layout/bindings changed: {:?}", stable.changed);
            *self.poison = Some(reason.clone());
            return Err(reason.into());
        }
        Ok(stable)
    }
}
impl Workload for ComparisonWorkload<'_> {
    fn initialize(&mut self) -> Result<Value> {
        if self.poison.is_none() {
            self.check_fixture()?;
            let current = sample::maps(&self.root, &self.ready, &self.cell.controls[0].1)?;
            if let (Some(initial), Some(current)) = (self.initial_maps.clone(), current.as_ref()) {
                self.stable(&initial, current)?;
            }
            self.initial_maps = current;
            if let Some(maps) = &self.initial_maps {
                write_record(&self.output.join("initial-layout.json"), maps)?;
            }
        }
        Ok(
            json!({"schema":"diff-dirs.comparison-cell/v1","cell":self.cell,"measurement":self.kind,"regime":self.regime,
            "fixture_identity":self.ready.identity()?,"plan_sha256":self.ready.plan_sha256,"poisoned":self.poison,
            "layout_coverage":self.initial_maps.as_ref().map(|m|&m.coverage),"timer_scope":sample::TIMER_SCOPE}),
        )
    }
    fn sample(&mut self, control: &Control, stem: &Path, row: &mut Sample) -> Result<()> {
        let spec = self
            .cell
            .controls
            .iter()
            .find(|(id, _)| *id == control.label)
            .ok_or("unknown control")?
            .1
            .clone();
        let start = Instant::now();
        self.check_fixture()?;
        let before = sample::maps(&self.root, &self.ready, &spec)?;
        if let Some(maps) = &before {
            write_record(&stem.with_extension("parent-layout-before.json"), maps)?;
            if let Some(initial) = self.initial_maps.clone() {
                let stable = self.stable(&initial, maps)?;
                row.details["layout_start"] = json!(stable);
            }
        }
        let prepared = Prepared::new(&self.root, &self.ready, &spec, before.as_ref())?;
        let run_path = stem.with_extension("run.json");
        write_record(&run_path, &spec)?;
        row.argv = vec![
            "sample".into(),
            self.root.display().to_string(),
            "--run".into(),
            run_path.display().to_string(),
            "--regime".into(),
            match self.regime {
                Regime::Preverified => "preverified",
                Regime::WarmRepeat => "warm-repeat",
            }
            .into(),
            "--evidence-stem".into(),
            stem.display().to_string(),
            "--parent-lock-held".into(),
        ];
        row.preparation_ns += start.elapsed().as_nanos();
        // Even a failed/malformed/mutating child receives the independent postcheck.
        let attempt = (|| -> Result<Observation> {
            let child = process::run(
                Command::new(&control.binary).args(&row.argv),
                stem,
                Duration::from_secs(1800),
            )?;
            row.process_ns = child.elapsed_ns;
            row.exit_code = child.code;
            let success = child.code == Some(0) && !child.timed_out;
            row.details["child_process"] = json!(child);
            let text = fs::read_to_string(stem.with_extension("stdout"))?;
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                row.details["observation"] = value;
            }
            if !success {
                return Err(
                    "comparison child failed; raw stdout/stderr/process record retained".into(),
                );
            }
            if text.lines().count() != 1 {
                return Err(
                    "expected exactly one comparison observation; raw stdout retained".into(),
                );
            }
            let observed: Observation = serde_json::from_str(&text)?;
            sample::validate(
                &observed,
                sample::ExpectedSample {
                    spec: &spec,
                    regime: self.regime,
                    ready: &self.ready,
                    binary: &control.sha256,
                    prepared: &prepared,
                    baseline: before.as_ref(),
                    kind: self.kind,
                },
            )?;
            Ok(observed)
        })();
        let start = Instant::now();
        let post = (|| -> Result<Option<bool>> {
            self.check_fixture()?;
            let after = sample::maps(&self.root, &self.ready, &spec)?;
            if let Some(maps) = &after {
                write_record(&stem.with_extension("parent-layout-after.json"), maps)?;
            }
            before
                .as_ref()
                .zip(after.as_ref())
                .map(|(a, b)| {
                    let stable = self.stable(a, b)?;
                    let certified = sample::certified(&prepared, &stable);
                    row.details["layout_post"] = json!(stable);
                    Ok(certified)
                })
                .transpose()
        })();
        row.verification_ns = start.elapsed().as_nanos();
        let certified = post?;
        let observed = attempt?;
        if certified != observed.layout_certified {
            return Err("parent/child supported layout certification mismatch".into());
        }
        row.api_ns = Some(observed.api_ns);
        row.details["pairing"] = json!({"predicate":spec.recipe.predicate(),"coverage":prepared.selection_sha256,"layout_certified":certified,
            "measurement":self.kind,"timer_scope":sample::TIMER_SCOPE,"regime":self.regime,"inspection":spec.inspection,"directory":spec.directory,
            "destinations":spec.destination_ids,"threads":spec.threads,"max_outcomes":spec.max_outcomes,"max_outcome_bytes":spec.max_outcome_bytes,
            "fixture":self.ready.identity()?,"plan":self.ready.plan_sha256});
        Ok(())
    }
    fn finish(&mut self) -> Result<Value> {
        self.check_fixture()?;
        Ok(json!({"fixture_unchanged":true,"poisoned":false,"measurement":self.kind}))
    }
    fn pairs(&self, samples: &[Sample], controls: &[Control]) -> Vec<Value> {
        report::pairs(samples, controls)
    }
}
