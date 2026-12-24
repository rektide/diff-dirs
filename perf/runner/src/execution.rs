use crate::{
    Result,
    artifacts::{self, Control},
    fixture::{self, Fixture},
    host_lock, process, report,
    scenario::{self, Scenario},
    scheduling::schedule,
    source_identity, write_json,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Serialize, Deserialize)]
pub struct Sample {
    pub sequence: usize,
    pub block: usize,
    pub position: usize,
    pub label: String,
    pub argv: Vec<String>,
    pub preparation_ns: u128,
    pub process_ns: u128,
    pub verification_ns: u128,
    pub api_ns: Option<u128>,
    #[serde(default)]
    pub native_ns: Option<u128>,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    #[serde(default)]
    pub started_unix_ns: u128,
    #[serde(default)]
    pub details: Value,
}

/// Only the domain owns setup/operation/verification. The shared engine owns chronology,
/// artifacts, failure retention and pairing. This is a compile-time Rust interface, not plugins.
pub trait Workload {
    fn initialize(&mut self) -> Result<Value>;
    fn sample(&mut self, control: &Control, stem: &Path, sample: &mut Sample) -> Result<()>;
    fn finish(&mut self) -> Result<Value>;
    /// Domain-specific semantic pairing. The historical workload keeps its
    /// original timer-scope pairing; other predicates may impose stricter gates.
    fn pairs(&self, samples: &[Sample], controls: &[Control]) -> Vec<Value> {
        report::pairs(samples, controls)
    }
}

pub fn balanced(
    output: &Path,
    controls: &[Control],
    blocks: usize,
    seed: u64,
    workload: &mut impl Workload,
) -> Result<bool> {
    let _lock = host_lock()?;
    let order = schedule(controls.len(), blocks, seed)?;
    execute_order(
        output,
        controls,
        order,
        seed,
        "seeded mirrored blocks; setup/reset/verification excluded; no cache dropping or load correction",
        workload,
    )
}

/// Isolated observations have no invented twin and no comparative ratios.
/// This deliberately does not relax schedule()'s mirrored multi-control contract.
pub fn single(
    output: &Path,
    control: &Control,
    repeats: usize,
    seed: u64,
    workload: &mut impl Workload,
) -> Result<bool> {
    let _lock = host_lock()?;
    if repeats == 0 {
        return Err("single-control repeats must be positive".into());
    }
    execute_order(
        output,
        std::slice::from_ref(control),
        vec![vec![0]; repeats],
        seed,
        "single-control repeated observations; no ratios; setup/verification excluded; no cache dropping or load correction",
        workload,
    )
}

fn execute_order(
    output: &Path,
    controls: &[Control],
    order: Vec<Vec<usize>>,
    seed: u64,
    sampling: &str,
    workload: &mut impl Workload,
) -> Result<bool> {
    fs::create_dir(output)?;
    let output = fs::canonicalize(output)?;
    let start = Instant::now();
    let controls = artifacts::preserve(controls, &output)?;
    let preservation = start.elapsed().as_nanos();
    let initial = Instant::now();
    let initialized = workload.initialize().map_err(|e| e.to_string());
    write_json(
        &output.join("campaign.json"),
        &json!({"schema":2,"controls":controls,"seed":seed,"blocks":order,
        "artifact_preservation_ns":preservation,"runner":source_identity(),"runner_sha256":artifacts::sha256(&std::env::current_exe()?)?,
        "initial_verification_ns":initial.elapsed().as_nanos(),"initial_error":initialized.as_ref().err(),"workload":initialized.as_ref().ok(),
        "sampling":sampling}),
    )?;
    initialized.map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    let mut raw = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join("samples.jsonl"))?;
    let mut samples = Vec::new();
    for (block, indices) in order.iter().enumerate() {
        for (position, &index) in indices.iter().enumerate() {
            let control = &controls[index];
            let sequence = samples.len();
            let stem = output.join(format!("sample-{sequence:04}-{}", control.label));
            let mut sample = Sample {
                sequence,
                block,
                position,
                label: control.label.clone(),
                argv: Vec::new(),
                preparation_ns: 0,
                process_ns: 0,
                verification_ns: 0,
                api_ns: None,
                native_ns: None,
                exit_code: None,
                error: None,
                started_unix_ns: SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
                details: json!({"io_pressure_before":fs::read_to_string("/proc/pressure/io").ok()}),
            };
            let start = Instant::now();
            let checked = artifacts::verify(control);
            sample.preparation_ns = start.elapsed().as_nanos();
            let attempt_start = Instant::now();
            let attempt = checked.and_then(|()| workload.sample(control, &stem, &mut sample));
            sample.details["attempt_ns"] = json!(attempt_start.elapsed().as_nanos());
            if let Err(e) = attempt {
                sample.error = Some(e.to_string());
                sample.api_ns = None;
                sample.native_ns = None;
            }
            sample.details["io_pressure_after"] =
                json!(fs::read_to_string("/proc/pressure/io").ok());
            serde_json::to_writer(&mut raw, &sample)?;
            raw.write_all(b"\n")?;
            raw.flush()?;
            raw.sync_data()?;
            samples.push(sample);
        }
    }
    let start = Instant::now();
    let final_check = workload.finish().map_err(|e| e.to_string());
    let passed = final_check.is_ok() && samples.iter().all(|s| s.error.is_none());
    let pairs = if controls.len() == 1 {
        Vec::new()
    } else {
        workload.pairs(&samples, &controls)
    };
    write_json(
        &output.join("summary.json"),
        &json!({"passed":passed,"final_verification_ns":start.elapsed().as_nanos(),
        "final_error":final_check.as_ref().err(),"final_checks":final_check.as_ref().ok(),"paired_spreads":report::spreads(&pairs),"pairs":pairs,
        "failed_samples":samples.iter().filter(|s|s.error.is_some()).count(),"interpretation":"descriptive paired spreads only; failures excluded; no significance or causal load correction"}),
    )?;
    println!("{}", output.join("summary.json").display());
    Ok(passed)
}

#[derive(Clone, Copy, Debug, Serialize)]
pub enum Task {
    FrozenClean,
    Operation {
        scenario: Scenario,
        destinations: usize,
    },
}

struct LibraryWorkload {
    root: PathBuf,
    fixture: Option<Fixture>,
    task: Task,
    threads: usize,
    starting: Option<Vec<Option<String>>>,
}

pub fn run(
    root: &Path,
    output: &Path,
    controls: &[Control],
    blocks: usize,
    seed: u64,
    threads: usize,
) -> Result<bool> {
    run_task(
        root,
        output,
        controls,
        blocks,
        seed,
        threads,
        Task::FrozenClean,
    )
}
pub fn run_task(
    root: &Path,
    output: &Path,
    controls: &[Control],
    blocks: usize,
    seed: u64,
    threads: usize,
    task: Task,
) -> Result<bool> {
    if fixture::fresh_path(output)?.starts_with(fs::canonicalize(root)?) {
        return Err("campaign output must be outside immutable fixture".into());
    }
    balanced(
        output,
        controls,
        blocks,
        seed,
        &mut LibraryWorkload {
            root: root.into(),
            fixture: None,
            task,
            threads,
            starting: None,
        },
    )
}

impl Workload for LibraryWorkload {
    fn initialize(&mut self) -> Result<Value> {
        self.root = fs::canonicalize(&self.root)?;
        let fixture: Fixture = serde_json::from_slice(&fs::read(self.root.join("fixture.json"))?)?;
        fixture::verify(&self.root, &fixture, true)?;
        let value = json!({"fixture":fixture,"task":self.task,"threads":self.threads,"scope":"child-owned API timer; process scope retained separately"});
        self.fixture = Some(fixture);
        Ok(value)
    }
    fn sample(&mut self, control: &Control, stem: &Path, sample: &mut Sample) -> Result<()> {
        let fixture = self.fixture.as_ref().ok_or("uninitialized workload")?;
        let start = Instant::now();
        let prepared = (|| -> Result<Option<scenario::Case>> {
            fixture::verify(&self.root, fixture, false)?;
            if let Task::Operation {
                scenario,
                destinations,
            } = self.task
            {
                let case = scenario::prepare(
                    fixture,
                    &stem.with_extension("case"),
                    scenario,
                    destinations,
                )?;
                if let Some(expected) = &self.starting {
                    if expected != &case.starting_equivalence {
                        return Err("unmatched reset starting state".into());
                    }
                } else {
                    self.starting = Some(case.starting_equivalence.clone());
                }
                sample.argv = vec![
                    "sample".into(),
                    case.root.display().to_string(),
                    control.mode.clone(),
                    self.threads.to_string(),
                ];
                sample.details["reset"] = json!(case);
                Ok(Some(case))
            } else {
                sample.argv = vec![
                    "clean-repeat".into(),
                    self.root.display().to_string(),
                    control.label.clone(),
                    control.mode.clone(),
                    self.threads.to_string(),
                    "reflink".into(),
                    "1".into(),
                ];
                Ok(None)
            }
        })();
        sample.preparation_ns += start.elapsed().as_nanos();
        let case = prepared?;
        let child = process::run(
            Command::new(&control.binary).args(&sample.argv),
            stem,
            Duration::from_secs(1800),
        )?;
        sample.process_ns = child.elapsed_ns;
        sample.exit_code = child.code;
        let success = child.code == Some(0) && !child.timed_out;
        sample.details["child_process"] = json!(child);
        if !success {
            return Err("native instrument failed; see retained stderr/process record".into());
        }
        let start = Instant::now();
        let checked = (|| -> Result<u128> {
            let text = fs::read_to_string(stem.with_extension("stdout"))?;
            let ns = if let Some(case) = &case {
                let row: Value = serde_json::from_str(&text)?;
                let ns = row["api_ns"].as_u64().ok_or("missing API time")? as u128;
                // Retain the raw row before validation so rejected evidence is
                // not lost with the sample error.
                sample.details["observation"] = row.clone();
                validate_operation_row(
                    &row,
                    control,
                    self.threads,
                    case.destinations,
                    case.scenario,
                )?;
                case.verify()?;
                ns
            } else {
                clean_ns(&text, &control.label, &control.mode, self.threads)?
            };
            fixture::verify(&self.root, fixture, false)?;
            Ok(ns)
        })();
        sample.verification_ns = start.elapsed().as_nanos();
        sample.api_ns = Some(checked?);
        Ok(())
    }
    fn finish(&mut self) -> Result<Value> {
        fixture::verify(
            &self.root,
            self.fixture.as_ref().ok_or("uninitialized workload")?,
            true,
        )?;
        Ok(json!({"fixture_unchanged":true}))
    }
}

pub fn clean_ns(stdout: &str, label: &str, mode: &str, threads: usize) -> Result<u128> {
    let lines: Vec<_> = stdout.lines().collect();
    if lines.len() != 1 {
        return Err("expected exactly one clean observation".into());
    }
    let fields: Vec<_> = lines[0].split(',').collect();
    if fields.len() != 15
        || fields[0] != label
        || fields[1] != mode
        || fields[2] != threads.to_string()
        || fields[3] != "ReflinkRequired"
        || fields[4] != "0"
        || fields[5] != "clean"
        || fields[7..].iter().any(|f| *f != "0")
    {
        return Err("invalid clean identity/scenario or nonzero clean operations".into());
    }
    let ns = fields[6].parse()?;
    if ns == 0 {
        return Err("zero API time".into());
    }
    Ok(ns)
}

#[test]
fn parser_refuses_dirty_or_extra_rows() {
    let row = "default,none,0,ReflinkRequired,0,clean,123,0,0,0,0,0,0,0,0";
    assert_eq!(clean_ns(row, "default", "none", 0).unwrap(), 123);
    assert!(clean_ns(&format!("{row}\n{row}"), "default", "none", 0).is_err());
    assert!(clean_ns(&row.replace(",123,0,", ",123,1,"), "default", "none", 0).is_err());
}

/// Validate one operation observation against its artifact provenance.
///
/// Schema 1 keeps its legacy contract for retained historical instruments.
/// Schema 2 carries `measurement`: timing rows have `phase_counters: null`
/// under the same identity contract as before; phase-diagnostic rows must
/// carry a counter table whose cheap arithmetic invariants are re-checked
/// here — the child's own `valid: true` is never trusted. A phase-enabled
/// control cannot be satisfied by a legacy or timing row, and a diagnostic
/// row cannot enter a timing campaign.
pub fn validate_operation_row(
    row: &Value,
    control: &Control,
    threads: usize,
    destinations: usize,
    scenario: Scenario,
) -> Result<()> {
    let phase_control = control.provenance["library_features"]
        .as_array()
        .is_some_and(|features| {
            features
                .iter()
                .any(|feature| feature == "phase-diagnostics")
        });
    let identity = |row: &Value| -> Result<()> {
        let ns = row["api_ns"].as_u64().ok_or("missing API time")?;
        if row["mode"] != control.mode
            || row["threads"] != threads
            || row["destinations"] != destinations
            || row["scenario"] != serde_json::to_value(scenario)?
            || ns == 0
            || (scenario == Scenario::Clean && row["zero_operations"] != true)
        {
            return Err("invalid operation observation identity".into());
        }
        Ok(())
    };
    match row["schema"].as_u64() {
        Some(1) => {
            if phase_control {
                return Err("phase-enabled campaign requires schema-two diagnostic rows; a legacy row is not a counter table of zeros".into());
            }
            identity(row)
        }
        Some(2) => {
            match row["measurement"].as_str() {
                Some("timing") => {
                    if row["phase_counters"] != Value::Null {
                        return Err("timing rows must not carry phase counters".into());
                    }
                    if phase_control {
                        return Err("phase-enabled campaign requires diagnostic rows".into());
                    }
                    identity(row)
                }
                Some("phase-diagnostic") => {
                    if !phase_control {
                        return Err("diagnostic rows cannot enter a timing campaign; check artifact provenance".into());
                    }
                    identity(row)?;
                    validate_phase_counters(&row["phase_counters"], destinations)
                }
                _ => Err("unknown measurement kind".into()),
            }
        }
        _ => Err("unsupported operation observation schema".into()),
    }
}

fn validate_phase_counters(counters: &Value, destinations: usize) -> Result<()> {
    let bad =
        |message: &str| -> Result<()> { Err(format!("invalid phase counters: {message}").into()) };
    if counters["schema"] != 1
        || counters["class_table"] != "diff-dirs.phases-v2"
        || counters["duration_scope"] != "summed-elapsed-library-primitive-ns"
        || counters["coverage"].as_str().is_none_or(str::is_empty)
    {
        return bad("identity");
    }
    let rows = counters["destinations"]
        .as_array()
        .ok_or("invalid phase counters: destinations must be an array")?;
    if rows.len() != destinations {
        return bad("destination count");
    }
    let mut total_counts: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    for (index, destination) in rows.iter().enumerate() {
        if destination["valid"] != true {
            return bad("destination validity");
        }
        let classes = destination["classes"]
            .as_object()
            .ok_or("invalid phase counters: classes must be an object")?;
        for (name, class) in classes {
            let count = class["count"]
                .as_u64()
                .ok_or("invalid phase counters: class count")?;
            let duration = class["duration_ns"]
                .as_u64()
                .ok_or("invalid phase counters: class duration")?;
            let outcomes: u64 = class["outcomes"]
                .as_object()
                .ok_or("invalid phase counters: outcomes must be an object")?
                .values()
                .filter_map(Value::as_u64)
                .sum();
            if outcomes != count {
                return bad("count equals outcome sum");
            }
            if count == 0 && duration != 0 {
                return bad("zero count implies zero duration");
            }
            if let Some(histogram) = class["histogram"].as_array() {
                let sum: u64 = histogram.iter().filter_map(Value::as_u64).sum();
                if sum != count {
                    return bad("histogram sum equals count");
                }
            }
            *total_counts.entry(name.clone()).or_default() += count;
        }
        let denominators = destination["denominators"]
            .as_object()
            .ok_or("invalid phase counters: denominators must be an object")?;
        for field in [
            "regular_dispatches",
            "symlink_dispatches",
            "other_dispatches",
            "structural_conclusions",
            "omitted_comparisons",
        ] {
            if denominators.get(field).and_then(Value::as_u64).is_none() {
                return bad("denominator fields");
            }
        }
        if destination["index"].as_u64() != Some(index as u64) {
            return bad("destination order");
        }
    }
    let total = &counters["total"];
    if total["valid"] != true {
        return bad("total validity");
    }
    let total_classes = total["classes"]
        .as_object()
        .ok_or("invalid phase counters: total classes")?;
    for (name, count) in &total_counts {
        if total_classes
            .get(name)
            .and_then(|class| class["count"].as_u64())
            != Some(*count)
        {
            return bad("total equals per-destination sums");
        }
    }
    if counters["validity"]["valid"] != true {
        return bad("validity flag");
    }
    Ok(())
}

#[cfg(test)]
mod operation_row_tests {
    use super::*;

    fn control(library_features: &[&str]) -> Control {
        Control {
            label: "artifact".into(),
            binary: PathBuf::from("/nonexistent"),
            sha256: String::new(),
            mode: "none".into(),
            provenance_path: PathBuf::from("/nonexistent"),
            provenance: json!({"library_features": library_features}),
            provenance_sha256: String::new(),
        }
    }

    fn schema1() -> Value {
        json!({"schema":1,"scenario":"clean","destinations":1,"mode":"none","threads":0,
        "api_ns":123,"verification_ns":1,"completed":[],"zero_operations":true})
    }

    fn schema2(measurement: &str, phase_counters: Value) -> Value {
        json!({"schema":2,"measurement":measurement,"scenario":"clean","destinations":1,"mode":"none",
        "threads":0,"api_ns":123,"verification_ns":1,"completed":[],"zero_operations":true,
        "phase_counters":phase_counters})
    }

    fn counters() -> Value {
        json!({
            "schema":1,"class_table":"diff-dirs.phases-v2","coverage":"mirror-primitives-v1",
            "duration_scope":"summed-elapsed-library-primitive-ns","histogram_layout":null,
            "destinations":[{
                "index":0,"valid":true,
                "denominators":{"regular_dispatches":1,"symlink_dispatches":0,"other_dispatches":0,
                    "structural_conclusions":0,"omitted_comparisons":0},
                "classes":{"compare.size":{"count":1,"duration_ns":10,"outcomes":{"true":1},"histogram":null}}
            }],
            "total":{"valid":true,"classes":{"compare.size":{"count":1,"duration_ns":10,"outcomes":{"true":1}}}},
            "validity":{"valid":true}
        })
    }

    #[test]
    fn schema_one_keeps_its_legacy_contract_for_timing_controls() {
        assert!(
            validate_operation_row(&schema1(), &control(&["parallel"]), 0, 1, Scenario::Clean)
                .is_ok()
        );
    }

    #[test]
    fn schema_two_timing_is_the_feature_off_contract() {
        assert!(
            validate_operation_row(
                &schema2("timing", Value::Null),
                &control(&["parallel"]),
                0,
                1,
                Scenario::Clean
            )
            .is_ok()
        );
    }

    #[test]
    fn phase_enabled_campaigns_require_schema_two_diagnostic_rows() {
        let phase = control(&["parallel", "phase-diagnostics"]);
        assert!(validate_operation_row(&schema1(), &phase, 0, 1, Scenario::Clean).is_err());
        assert!(
            validate_operation_row(
                &schema2("timing", Value::Null),
                &phase,
                0,
                1,
                Scenario::Clean
            )
            .is_err()
        );
        assert!(
            validate_operation_row(
                &schema2("phase-diagnostic", counters()),
                &phase,
                0,
                1,
                Scenario::Clean
            )
            .is_ok()
        );
    }

    #[test]
    fn diagnostic_rows_cannot_enter_timing_campaigns() {
        let timing = control(&["parallel"]);
        assert!(
            validate_operation_row(
                &schema2("phase-diagnostic", counters()),
                &timing,
                0,
                1,
                Scenario::Clean
            )
            .is_err()
        );
        assert!(
            validate_operation_row(
                &schema2("timing", counters()),
                &timing,
                0,
                1,
                Scenario::Clean
            )
            .is_err()
        );
    }

    #[test]
    fn arithmetic_invariants_are_rechecked_without_trusting_valid_flags() {
        let phase = control(&["parallel", "phase-diagnostics"]);
        let identity_error = |row: &Value| -> String {
            validate_operation_row(row, &phase, 0, 1, Scenario::Clean)
                .err()
                .unwrap_or_else(|| panic!("expected rejection"))
                .to_string()
        };
        // count != outcomes
        let mut corrupted = counters();
        corrupted["destinations"][0]["classes"]["compare.size"]["count"] = json!(2);
        assert!(identity_error(&schema2("phase-diagnostic", corrupted)).contains("outcome sum"));
        // zero count with nonzero duration
        let mut corrupted = counters();
        corrupted["destinations"][0]["classes"]["compare.size"]["count"] = json!(0);
        corrupted["destinations"][0]["classes"]["compare.size"]["outcomes"] = json!({});
        assert!(identity_error(&schema2("phase-diagnostic", corrupted)).contains("zero duration"));
        // histogram sum mismatch
        let mut corrupted = counters();
        corrupted["destinations"][0]["classes"]["compare.size"]["histogram"] = json!([0, 2]);
        assert!(identity_error(&schema2("phase-diagnostic", corrupted)).contains("histogram"));
        // total != per-destination sums
        let mut corrupted = counters();
        corrupted["total"]["classes"]["compare.size"]["count"] = json!(5);
        assert!(
            identity_error(&schema2("phase-diagnostic", corrupted)).contains("per-destination")
        );
        // child claims valid despite a broken destination
        let mut corrupted = counters();
        corrupted["destinations"][0]["valid"] = json!(false);
        assert!(identity_error(&schema2("phase-diagnostic", corrupted)).contains("validity"));
        // wrong class table
        let mut corrupted = counters();
        corrupted["class_table"] = json!("diff-dirs.phases-v0");
        assert!(identity_error(&schema2("phase-diagnostic", corrupted)).contains("identity"));
        // missing denominators
        let mut corrupted = counters();
        corrupted["destinations"][0]["denominators"] = json!({});
        assert!(identity_error(&schema2("phase-diagnostic", corrupted)).contains("denominator"));
        // wrong table version on the outer identity
        let mut row = schema2("phase-diagnostic", counters());
        row["schema"] = json!(3);
        assert!(identity_error(&row).contains("schema"));
    }

    #[test]
    fn identity_fields_are_still_enforced_on_diagnostic_rows() {
        let phase = control(&["parallel", "phase-diagnostics"]);
        let mut row = schema2("phase-diagnostic", counters());
        row["threads"] = json!(4);
        assert!(validate_operation_row(&row, &phase, 0, 1, Scenario::Clean).is_err());
        let mut row = schema2("phase-diagnostic", counters());
        row["zero_operations"] = json!(false);
        assert!(validate_operation_row(&row, &phase, 0, 1, Scenario::Clean).is_err());
    }
}

#[test]
fn identity_mismatch_retains_the_invalid_child_row_before_failing() {
    let scratch = crate::scratch();
    let root = scratch.path().join("fixture");
    fixture::setup(&root, None).unwrap();
    // A fake instrument that succeeds as a process but emits an identity-
    // corrupt schema-two row; the evidence must survive the rejection.
    let binary = scratch.path().join("instrument");
    let row = concat!(
        r#"{"schema":2,"measurement":"timing","scenario":"sparse","destinations":1,"#,
        r#""mode":"none","threads":0,"api_ns":5,"verification_ns":0,"completed":[],"#,
        r#""zero_operations":true,"phase_counters":null}"#
    );
    fs::write(&binary, format!("#!/bin/sh\ncat <<'ROW'\n{row}\nROW\n")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
    let control = Control {
        label: "artifact".into(),
        binary: binary.clone(),
        sha256: artifacts::sha256(&binary).unwrap(),
        mode: "none".into(),
        provenance_path: binary.clone(),
        provenance: json!({"library_features": ["parallel"]}),
        provenance_sha256: "test".into(),
    };
    let output = scratch.path().join("run");
    // schedule() needs at least two controls; the twin is never sampled
    // further because the first sample already fails the campaign. The host
    // lock is non-blocking, so briefly wait out any sibling campaign test.
    let mut twin = control.clone();
    twin.label = "artifact-twin".into();
    let campaign = std::panic::catch_unwind(|| {
        wait_host_lock(|| {
            run_task(
                &root,
                &output,
                &[control.clone(), twin.clone()],
                2,
                0,
                0,
                Task::Operation {
                    scenario: Scenario::Clean,
                    destinations: 1,
                },
            )
        })
    });
    assert!(!campaign.unwrap().unwrap());
    let raw = fs::read_to_string(output.join("samples.jsonl")).unwrap();
    let sample: serde_json::Value = serde_json::from_str(raw.lines().next().unwrap()).unwrap();
    assert!(
        sample["error"].as_str().unwrap().contains("identity"),
        "{}",
        sample["error"]
    );
    assert_eq!(sample["details"]["observation"]["schema"], json!(2));
    assert_eq!(sample["details"]["observation"]["api_ns"], json!(5));
    let summary: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("summary.json")).unwrap()).unwrap();
    assert_eq!(
        summary["pairs"],
        json!([]),
        "rejected samples are not paired"
    );
}

#[cfg(test)]
fn wait_host_lock(campaign: impl Fn() -> Result<bool>) -> Result<bool> {
    for _ in 0..200 {
        match campaign() {
            Ok(passed) => return Ok(passed),
            Err(error) if busy(error.as_ref()) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            Err(error) => return Err(error),
        }
    }
    Err("host lock stayed busy".into())
}

/// The lock error's Display spells the condition out ("... would block")
/// while its Debug prints `WouldBlock`; match both spellings.
#[cfg(test)]
fn busy(error: &(dyn std::error::Error + '_)) -> bool {
    error
        .to_string()
        .to_ascii_lowercase()
        .contains("would block")
        || format!("{error:?}").contains("WouldBlock")
}

#[test]
fn artifact_corruption_is_retained_and_not_paired() {
    let scratch = crate::scratch();
    let root = scratch.path().join("fixture");
    fixture::setup(&root, None).unwrap();
    let binary = scratch.path().join("control");
    fs::write(&binary, b"original").unwrap();
    let c = Control {
        label: "baseline".into(),
        binary: binary.clone(),
        sha256: artifacts::sha256(&binary).unwrap(),
        mode: "none".into(),
        provenance_path: binary.clone(),
        provenance: json!({}),
        provenance_sha256: "test".into(),
    };
    fs::write(binary, b"corrupt").unwrap();
    let mut other = c.clone();
    other.label = "candidate".into();
    let output = scratch.path().join("run");
    assert!(!wait_host_lock(|| run(&root, &output, &[c.clone(), other.clone()], 2, 0, 0)).unwrap());
    let raw = fs::read_to_string(output.join("samples.jsonl")).unwrap();
    assert_eq!(raw.lines().count(), 4);
    assert!(raw.lines().all(|line| line.contains("SHA-256 mismatch")));
    let summary: Value =
        serde_json::from_slice(&fs::read(output.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary["failed_samples"], 4);
    assert_eq!(summary["pairs"], json!([]));
}

#[test]
fn single_control_shares_chronology_without_relaxing_mirrored_scheduling_or_pairing() {
    struct Probe(usize);
    impl Workload for Probe {
        fn initialize(&mut self) -> Result<Value> {
            Ok(json!({"probe":true}))
        }
        fn sample(&mut self, _: &Control, _: &Path, s: &mut Sample) -> Result<()> {
            self.0 += 1;
            s.api_ns = Some(1);
            Ok(())
        }
        fn finish(&mut self) -> Result<Value> {
            Ok(json!({"attempts":self.0}))
        }
        fn pairs(&self, _: &[Sample], _: &[Control]) -> Vec<Value> {
            panic!("single controls cannot request comparative pairs")
        }
    }
    assert!(schedule(1, 2, 1701).is_err());
    let root = crate::scratch();
    let binary = root.path().join("control");
    fs::write(&binary, "unchanged").unwrap();
    let control = Control {
        label: "only".into(),
        binary: binary.clone(),
        sha256: artifacts::sha256(&binary).unwrap(),
        mode: "native".into(),
        provenance_path: binary,
        provenance: json!({"test":true}),
        provenance_sha256: String::new(),
    };
    let output = root.path().join("single");
    assert!(wait_host_lock(|| single(&output, &control, 3, 1701, &mut Probe(0))).unwrap());
    let samples = fs::read_to_string(output.join("samples.jsonl"))
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Sample>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(samples.len(), 3);
    for (i, s) in samples.iter().enumerate() {
        assert_eq!((s.sequence, s.block, s.position), (i, i, 0));
        assert_eq!(s.label, "only");
    }
    let summary: Value =
        serde_json::from_slice(&fs::read(output.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary["pairs"], json!([]));
    assert_eq!(summary["final_checks"]["attempts"], 3);
}
