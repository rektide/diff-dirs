use diff_dirs_perf_comparison::{
    campaign::ComparisonWorkload,
    config::{
        Coverage, Inspection, Matrix, Measurement, Regime, ResolvedCell, RunSpec, SourceMode,
    },
    diagnostics::Recorder,
    inspect::Prepared,
    oracle,
    recipes::{HashMethod, Recipe},
    report, sample,
};
use diff_dirs_perf_fixture::{FixtureSpec, Preset, generate, materialize, verify};
use diff_dirs_perf_runner::{
    artifacts::{self, Control},
    execution::{self, Sample},
};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn scratch(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/comparison-tests");
    fs::create_dir_all(&root).unwrap();
    let path = root.join(format!(
        "{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    path
}
fn fixture(root: &Path) -> diff_dirs_perf_fixture::Ready {
    let plan = generate(FixtureSpec::preset(Preset::Tiny, 1701, 4)).unwrap();
    materialize(&plan, &root.join("fixture")).unwrap()
}
#[test]
fn criterion_cases_require_the_promised_realized_relation() {
    for (seed, dense_only) in [(4, true), (1701, false)] {
        let scratch = scratch("criterion-cases");
        let mut spec = FixtureSpec::preset(Preset::Tiny, seed, 4);
        if dense_only {
            spec.destinations.retain(|d| d.id == "d3");
        }
        let plan = generate(spec).unwrap();
        let ready = materialize(&plan, &scratch.join("fixture")).unwrap();
        let selection = diff_dirs_perf_comparison::cases::select(&ready.root, &plan).unwrap();
        let long = selection
            .cases
            .iter()
            .find(|c| c.name == "equal-long")
            .unwrap();
        if dense_only {
            let formerly_selected = plan
                .entries
                .iter()
                .find(|e| e.size().is_some_and(|s| s > 65536))
                .unwrap();
            assert_ne!(
                long.path, formerly_selected.path,
                "resized first long file must not be labelled equal"
            );
        } else {
            assert_eq!(selection.cases.len(), 11);
            assert!(selection.skipped.is_empty());
            assert_eq!(long.destination, "d0");
        }
        for case in selection.cases {
            assert_eq!(case.source_size, case.target_size);
            let mut run = self::spec(
                "content-sampled-16k",
                Inspection::Declared,
                SourceMode::Joined,
            );
            run.destination_ids = vec![case.destination.clone()];
            run.coverage = Coverage::Paths {
                paths: vec![case.path.clone()],
            };
            let p = Prepared::new(&ready.root, &ready, &run, None).unwrap();
            let (row, _) = counters(&p);
            assert!(oracle::validate(&p, None, &row.outcomes).unwrap().valid);
            diff_dirs_perf_comparison::cases::validate(&case, &row.outcomes).unwrap();
            let mut wrong = row.outcomes;
            let selected = wrong.iter_mut().find(|o| o.selected).unwrap();
            selected.verdict =
                if case.expected == diff_dirs_perf_comparison::inspect::Verdict::Equal {
                    diff_dirs_perf_comparison::inspect::Verdict::Different
                } else {
                    diff_dirs_perf_comparison::inspect::Verdict::Equal
                };
            assert!(diff_dirs_perf_comparison::cases::validate(&case, &wrong).is_err());
        }
        if !dense_only {
            let mut clean_plan = plan.clone();
            clean_plan.destinations.retain(|d| d.id == "d0");
            let clean = diff_dirs_perf_comparison::cases::select(&ready.root, &clean_plan).unwrap();
            assert_eq!(
                clean.skipped.len(),
                3,
                "missing mutation-region cases must have explicit skips"
            );
        }
    }
}
fn spec(recipe: &str, inspection: Inspection, source_mode: SourceMode) -> RunSpec {
    RunSpec {
        recipe: Recipe::alias(recipe).unwrap(),
        inspection,
        directory: String::new(),
        destination_ids: vec!["d0".into(), "d1".into(), "d2".into(), "d3".into()],
        source_mode,
        coverage: Coverage::Union,
        threads: 0,
        max_outcomes: 100000,
        max_outcome_bytes: 64 * 1024 * 1024,
    }
}
fn counters(p: &Prepared) -> (diff_dirs_perf_comparison::inspect::Measured, Value) {
    let recorder = Recorder::new(p.spec.threads).unwrap();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(p.spec.threads.max(1))
        .build()
        .unwrap();
    let row = p.run(&recorder, &pool).unwrap();
    (row, recorder.snapshot().unwrap())
}
#[test]
fn actual_adapters_match_exact_independent_predicates_and_reuse() {
    let scratch = scratch("adapters");
    let ready = fixture(&scratch);
    let layout_spec = spec("layout-full", Inspection::Enumerated, SourceMode::Joined);
    let maps = sample::maps(&ready.root, &ready, &layout_spec)
        .unwrap()
        .unwrap();
    let original = ready.identity().unwrap();
    let mut content_joined = None;
    let mut content_separate = None;
    for inspection in [
        Inspection::Immediate,
        Inspection::Enumerated,
        Inspection::Declared,
    ] {
        for source_mode in [SourceMode::Joined, SourceMode::SeparateSessions] {
            for name in [
                "stat",
                "stat-size",
                "stat-mode",
                "content-full",
                "content-sampled-16k",
                "content-sampled-32k",
                "content-exact",
                "layout-direct",
                "layout-full",
                "layout-sampled-16k",
                "layout-sampled-32k",
            ] {
                let spec = spec(name, inspection, source_mode);
                let prepared = Prepared::new(&ready.root, &ready, &spec, Some(&maps)).unwrap();
                let (desired, owned) = prepared.declaration_identities();
                assert_ne!(desired, "0".repeat(64));
                assert_ne!(owned, desired);
                let (mut row, work) = counters(&prepared);
                let valid = oracle::validate(&prepared, Some(&maps), &row.outcomes).unwrap();
                assert!(
                    valid.valid,
                    "{name} {inspection:?} {source_mode:?}: {:?}",
                    valid.mismatches
                );
                if inspection == Inspection::Declared {
                    assert!(
                        row.source_diagnostics
                            .iter()
                            .all(|s| s["declared"]["listings"] == 0 && s["paired"]["listings"] == 0),
                        "exact names listed source"
                    );
                    #[cfg(feature = "phase-diagnostics")]
                    assert_eq!(
                        work["classes"]["observe.list"]["count"], 0,
                        "exact names listed a target"
                    );
                }
                #[cfg(feature = "phase-diagnostics")]
                diff_dirs_perf_comparison::diagnostics::validate(
                    &work,
                    spec.recipe.content.is_some(),
                    spec.recipe.layout.is_some(),
                )
                .unwrap();
                if name == "content-full" && inspection == Inspection::Enumerated {
                    row.outcomes
                        .sort_by(|a, b| (&a.destination, &a.path).cmp(&(&b.destination, &b.path)));
                    match source_mode {
                        SourceMode::Joined => content_joined = Some((row, work)),
                        SourceMode::SeparateSessions => content_separate = Some((row, work)),
                    }
                }
            }
        }
    }
    let (joined, jwork) = content_joined.unwrap();
    let (separate, swork) = content_separate.unwrap();
    assert_eq!(joined.outcomes, separate.outcomes);
    assert!(
        joined
            .source_diagnostics
            .iter()
            .map(|s| s["paired"]["metadata_acquisitions"].as_u64().unwrap())
            .sum::<u64>()
            < separate
                .source_diagnostics
                .iter()
                .map(|s| s["paired"]["metadata_acquisitions"].as_u64().unwrap())
                .sum::<u64>()
    );
    #[cfg(feature = "phase-diagnostics")]
    {
        assert!(jwork["work"]["source.content_full_hits"].as_u64().unwrap() > 0);
        assert_eq!(swork["work"]["source.content_full_hits"], 0);
        assert!(
            jwork["work"]["content.bytes"].as_u64().unwrap()
                < swork["work"]["content.bytes"].as_u64().unwrap()
        );
    }
    #[cfg(not(feature = "phase-diagnostics"))]
    assert!(
        jwork.is_null() && swork.is_null(),
        "unavailable diagnostics are not zeros"
    );
    for coverage in [
        Coverage::SupportedLayout,
        Coverage::Paths {
            paths: vec![
                maps.references
                    .iter()
                    .find(|r| r.full.is_some())
                    .unwrap()
                    .path
                    .clone(),
            ],
        },
    ] {
        for inspection in [Inspection::Enumerated, Inspection::Declared] {
            let mut spec = spec("layout-sampled-16k", inspection, SourceMode::Joined);
            spec.coverage = coverage.clone();
            let prepared = Prepared::new(&ready.root, &ready, &spec, Some(&maps)).unwrap();
            let (row, _) = counters(&prepared);
            assert!(
                oracle::validate(&prepared, Some(&maps), &row.outcomes)
                    .unwrap()
                    .valid
            );
            if inspection == Inspection::Declared && matches!(coverage, Coverage::Paths { .. }) {
                assert!(row.outcomes.len() <= 24);
            }
        }
    }
    let mut compound = spec("content-full", Inspection::Declared, SourceMode::Joined);
    compound.recipe.layout = Some(HashMethod::Sampled { bytes: 8192 });
    compound.recipe.stat = Some(diff_dirs_perf_comparison::recipes::StatPredicate::SizeMtimeMode);
    let prepared = Prepared::new(&ready.root, &ready, &compound, Some(&maps)).unwrap();
    let (row, _) = counters(&prepared);
    assert!(
        oracle::validate(&prepared, Some(&maps), &row.outcomes)
            .unwrap()
            .valid
    );
    let mut parallel = spec(
        "content-sampled-16k",
        Inspection::Enumerated,
        SourceMode::Joined,
    );
    parallel.threads = 2;
    let p = Prepared::new(&ready.root, &ready, &parallel, None).unwrap();
    let (row, _) = counters(&p);
    assert!(oracle::validate(&p, None, &row.outcomes).unwrap().valid);
    let mut broken = row.outcomes.clone();
    broken.pop();
    assert!(!oracle::validate(&p, None, &broken).unwrap().valid);
    let mut broken = row.outcomes.clone();
    broken.push(broken[0].clone());
    assert!(oracle::validate(&p, None, &broken).is_err());
    assert_eq!(verify(&ready.root).unwrap().identity().unwrap(), original);
}

fn sample_row(pairing: Value) -> Sample {
    Sample {
        sequence: 0,
        block: 0,
        position: 0,
        label: "a".into(),
        argv: vec![],
        preparation_ns: 0,
        process_ns: 5,
        verification_ns: 0,
        api_ns: Some(1),
        native_ns: None,
        exit_code: Some(0),
        error: None,
        started_unix_ns: 1,
        details: json!({"pairing":pairing}),
    }
}
#[test]
fn pairing_requires_semantics_coverage_resources_and_timing_not_unsupported_wins() {
    let key = json!({"predicate":"content","coverage":"all","measurement":"timing","layout_certified":null,"fixture":"same","plan":"plan",
        "timer_scope":sample::TIMER_SCOPE,"regime":"preverified","inspection":"enumerated","directory":"","max_outcomes":10000,"max_outcome_bytes":1048576,"threads":0,"destinations":["d0"]});
    let a = sample_row(key.clone());
    assert!(report::eligible(&a, &sample_row(key.clone())));
    for (field, value) in [
        ("predicate", json!("stat")),
        ("coverage", json!("subset")),
        ("measurement", json!("diagnostic")),
        ("threads", json!(2)),
        ("destinations", json!(["d0", "d1"])),
    ] {
        let mut wrong = key.clone();
        wrong[field] = value;
        assert!(!report::eligible(&a, &sample_row(wrong)));
    }
    let mut unsupported = key.clone();
    unsupported["layout_certified"] = json!(false);
    assert!(!report::eligible(
        &sample_row(unsupported.clone()),
        &sample_row(unsupported)
    ));
    assert!(!report::eligible(
        &sample_row(Value::Null),
        &sample_row(Value::Null)
    ));
}
#[test]
fn matrices_reject_weaker_predicates_unknown_fields_and_bad_bounds() {
    let matrix = json!({"schema":"diff-dirs.comparison-matrix/v1","cells":[{"id":"bad","inspection":"enumerated","directory":"","destination_ids":["d0"],"coverage":{"kind":"union"},
        "threads":0,"max_outcomes":10000,"max_outcome_bytes":1048576,"homogeneous":false,"baseline":"full","controls":[
            {"id":"full","recipe":"content-full","source_mode":"joined"},{"id":"stat","recipe":"stat","source_mode":"joined"}]}]});
    assert!(
        serde_json::from_value::<Matrix>(matrix.clone())
            .unwrap()
            .resolve()
            .is_err()
    );
    let mut wrong = matrix;
    wrong["invented"] = json!(1);
    assert!(serde_json::from_value::<Matrix>(wrong).is_err());
    let mut s = spec("stat", Inspection::Enumerated, SourceMode::Joined);
    s.max_outcomes = 0;
    assert!(s.validate().is_err());
}

#[test]
fn shipped_matrices_and_budgeted_specs_are_runnable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for name in ["content", "layout", "work", "mixed"] {
        let m: Matrix =
            serde_json::from_slice(&fs::read(root.join(format!("matrices/{name}.json"))).unwrap())
                .unwrap();
        assert!(!m.resolve().unwrap().is_empty());
    }
    for name in ["scaling-1701", "mixed-1701"] {
        let spec: FixtureSpec =
            serde_json::from_slice(&fs::read(root.join(format!("specs/{name}.json"))).unwrap())
                .unwrap();
        let p = generate(spec).unwrap();
        assert_eq!(p.entries.iter().filter(|e| e.size().is_some()).count(), 256);
        assert!(
            p.entries
                .iter()
                .any(|e| diff_dirs_perf_fixture::plan::depth(&e.path) == 16)
        );
    }
}

#[test]
fn compiled_benchmark_identity_binds_lock_sources_and_feature_mode() {
    let id: Value = serde_json::from_str(diff_dirs_perf_comparison::BUILD_IDENTITY).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(
        id["sources"]["Cargo.lock"],
        artifacts::sha256(&root.join("Cargo.lock")).unwrap()
    );
    assert!(id["sources"]["tree/inspect/src/recipe_acquire.rs"].is_string());
    assert!(id["sources"]["perf/comparison/benches/comparison.rs"].is_string());
    assert_eq!(id["phase_diagnostics"], cfg!(feature = "phase-diagnostics"));
    assert_eq!(id["tracy"], cfg!(feature = "tracy"));
    assert!(id["compiler"].as_str().unwrap().contains("rustc"));
}

fn fake(root: &Path, script: &str) -> Control {
    let binary = root.join("instrument");
    fs::write(&binary, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
    Control {
        label: "candidate".into(),
        sha256: artifacts::sha256(&binary).unwrap(),
        binary: binary.clone(),
        mode: "comparison".into(),
        provenance_path: binary,
        provenance: json!({}),
        provenance_sha256: String::new(),
    }
}
#[test]
fn malformed_failing_children_retained_and_changed_fixture_poison_prevents_launches() {
    for mutate in [false, true] {
        let scratch = scratch(if mutate { "poison" } else { "malformed" });
        let ready = fixture(&scratch);
        let launch = scratch.join("launches");
        let plan = diff_dirs_perf_fixture::Plan::read(&ready.root.join("plan.json")).unwrap();
        let path = ready.root.join("source").join(
            &plan
                .entries
                .iter()
                .find(|e| e.size().is_some())
                .unwrap()
                .path,
        );
        let control = fake(
            &scratch,
            &format!(
                "echo launch >> '{}'\n{}\necho '{{malformed'\nexit {}",
                launch.display(),
                if mutate {
                    format!("printf changed >> '{}'", path.display())
                } else {
                    String::new()
                },
                if mutate { 7 } else { 0 }
            ),
        );
        let output = scratch.join("campaign");
        let mut poison = None;
        let mut workload = ComparisonWorkload {
            root: ready.root.clone(),
            output: output.clone(),
            ready: ready.clone(),
            cell: ResolvedCell {
                id: "malformed".into(),
                homogeneous: false,
                controls: vec![(
                    "candidate".into(),
                    spec("content-full", Inspection::Enumerated, SourceMode::Joined),
                )],
            },
            kind: Measurement::Timing,
            regime: Regime::Preverified,
            initial_maps: None,
            poison: &mut poison,
        };
        assert!(!execution::single(&output, &control, 3, 1701, &mut workload).unwrap());
        let rows = fs::read_to_string(output.join("samples.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r["error"].is_string()));
        let launched = fs::read_to_string(&launch).unwrap().lines().count();
        assert_eq!(launched, if mutate { 1 } else { 3 });
        assert_eq!(poison.is_some(), mutate);
        let first = &rows[0];
        let stem = output.join(format!(
            "sample-{:04}-candidate",
            first["sequence"].as_u64().unwrap()
        ));
        assert_eq!(
            fs::read_to_string(stem.with_extension("stdout")).unwrap(),
            "{malformed\n"
        );
        if mutate {
            assert!(
                rows[1]["error"]
                    .as_str()
                    .unwrap()
                    .contains("poisoned fixture")
            );
            assert!(verify(&ready.root).is_err());
        }
        let summary: Value =
            serde_json::from_slice(&fs::read(output.join("summary.json")).unwrap()).unwrap();
        assert_eq!(summary["pairs"], json!([]));
        assert_eq!(summary["passed"], false);
    }
}
