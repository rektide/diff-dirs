//! Self-contained saved-record parser fixtures, not timed campaigns. The bound
//! historical fixture deliberately does not exist; only retained evidence is read.
use diff_dirs_perf_comparison::{
    campaign::Manifest,
    config::{Matrix, Regime},
    inspect::{Outcome, Prepared, Verdict},
    oracle, report,
    sample::{self, Observation},
};
use diff_dirs_perf_fixture::{
    canonical,
    layout::{self, inventory},
    sha256,
};
use diff_dirs_perf_runner::{artifacts::Control, scheduling::schedule};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn write(path: impl AsRef<Path>, value: &impl serde::Serialize) {
    fs::write(path, canonical(value).unwrap()).unwrap();
}
fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn fixture(unsupported: bool, single: bool) -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/comparison-tests");
    fs::create_dir_all(&root).unwrap();
    let temp = tempfile::tempdir_in(root).unwrap();
    let root = temp.path();
    let historical = root.join("nonexistent-historical-fixture");
    let binding = |path: &str, kind: &str, inode| {
        json!({"path":path,"kind":kind,"device":1,"inode":inode,"size":if kind=="file" {8192} else {0},
        "mode":420,"mtime_seconds":1,"mtime_nanoseconds":0,"allocated_512_blocks":16,"atime_seconds":1,"atime_nanoseconds":0,"ctime_seconds":1,"ctime_nanoseconds":0})
    };
    let inventory = |inode| {
        json!({"totals":{"files":1,"directories":1,"links":0,"max_depth":1,"logical_bytes":8192,"allocated_bytes":8192},
        "bindings":[binding("","directory",inode+10),binding("f","file",inode)]})
    };
    let realization: diff_dirs_perf_fixture::materialize::Realization = serde_json::from_value(json!({"schema":"diff-dirs.fixture-realization/v1","root":historical,
        "kernel":"test","filesystem_type":"Btrfs","mountinfo":null,"sync_policy":"test","layout_oracle":"independent",
        "capabilities":[],"inventories":{"source":inventory(1),"destinations/d0":inventory(2)},"mutation_counts":{},"source_before":"same","source_after":"same",
        "fingerprints":{"source":"source-fingerprint","destinations/d0":"target-fingerprint"},"setup_ns":1,"verification_ns":1})).unwrap();
    let ready: diff_dirs_perf_fixture::Ready = serde_json::from_value(
        json!({"schema":"diff-dirs.fixture-ready/v1","state":"ready","root":historical,"plan_sha256":"plan",
        "records":{"plan.json":"plan","realization.json":sha256(&canonical(&realization).unwrap())},"fingerprints":realization.fingerprints,
        "requested_mutations":0,"applied_mutations":0,"skipped_mutations":0}),
    )
    .unwrap();
    let matrix: Matrix = serde_json::from_value(
        json!({"schema":"diff-dirs.comparison-matrix/v1","cells":[{"id":"layout","inspection":"enumerated","directory":"",
        "destination_ids":["d0"],"coverage":{"kind":"union"},"threads":0,"max_outcomes":100,"max_outcome_bytes":1048576,"homogeneous":false,"baseline":"full",
        "controls":[{"id":"full","recipe":"layout-full","source_mode":"joined"},{"id":"sample","recipe":"layout-sampled-16k","source_mode":"joined"}]}]}),
    )
    .unwrap();
    let binary = b"saved parser fixture, never executed";
    let provenance = json!({"schema":"diff-dirs.comparison-build/v1","locked":true,"measurement":"timing","binary_sha256":sha256(binary)});
    let artifact = Control {
        label: "artifact".into(),
        binary: root.join("unused-binary"),
        sha256: sha256(binary),
        mode: "comparison".into(),
        provenance_path: root.join("unused-provenance"),
        provenance_sha256: sha256(&canonical(&provenance).unwrap()),
        provenance,
    };
    let mut matrix = matrix;
    if single {
        matrix.cells[0].controls.truncate(1);
    }
    let manifest = Manifest {
        schema: "diff-dirs.comparison-campaign/v1".into(),
        cells: matrix.resolve().unwrap(),
        matrix_sha256: sha256(&canonical(&matrix).unwrap()),
        fixture: ready.clone(),
        regime: Regime::Preverified,
        blocks: 2,
        seed: 1701,
        measurement: diff_dirs_perf_comparison::config::Measurement::Timing,
        build: artifact.clone(),
        host: Value::Null,
        source_realization: realization,
    };
    write(root.join("matrix.json"), &matrix);
    write(root.join("manifest.json"), &manifest);
    write(
        root.join("complete.json"),
        &json!({"schema":"diff-dirs.comparison-campaign-complete/v1","passed":true,"poisoned_fixture":null,"cells":["layout"]}),
    );
    let mut files = std::collections::BTreeMap::new();
    for (key, inode) in [("source/f", 1), ("destinations/d0/f", 2)] {
        let binding: layout::ObjectBinding = serde_json::from_value(
            json!({"domain":{"boot_id":"boot","unique_mount_id":1,"filesystem_id":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],"sector_size":4096},
            "subvolume_id":5,"subvolume_uuid":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"inode":inode,"device":1,"size":8192,"mode":33188,
            "mtime_seconds":1,"mtime_nanoseconds":0,"ctime_seconds":1,"ctime_nanoseconds":0}),
        )
        .unwrap();
        let observation = layout::Observation {
            schema: layout::OBSERVATION_SCHEMA.into(),
            profile: layout::PROFILE.into(),
            path: historical.join(key),
            scope: layout::Scope::Full,
            limits: layout::Limits::default(),
            filesystem_type: Some(0x9123683e),
            size: Some(8192),
            before: Some(binding.clone()),
            after: Some(binding),
            coverage_end: 8192,
            terminal: None,
            pages: vec![layout::RawPage {
                start: 0,
                length: 8192,
                input_flags: 1,
                output_flags: 1,
                capacity: 256,
                reported_extents: 1,
                extents: vec![layout::RawExtent {
                    logical: 0,
                    physical: 4096,
                    length: 8192,
                    flags: if unsupported {
                        layout::ENCODED | layout::LAST
                    } else {
                        layout::LAST
                    },
                }],
            }],
        };
        files.insert(
            key.to_string(),
            inventory::FileEvidence::Observed {
                observation: Box::new(observation),
            },
        );
    }
    let maps = inventory::Inventory {
        schema: inventory::INVENTORY_SCHEMA.into(),
        profile: layout::PROFILE.into(),
        fixture_root: historical,
        ready_identity: ready.identity().unwrap(),
        plan_sha256: ready.plan_sha256.clone(),
        kernel: "test".into(),
        mount_namespace: "test".into(),
        options: inventory::Options::default(),
        coverage: inventory::coverage(&files, layout::Scope::Full),
        files,
        references: Vec::new(),
        acquisition_ns: 1,
    };
    write(root.join("initial-layout.json"), &maps);
    let cell = root.join("layout");
    fs::create_dir(&cell).unwrap();
    fs::create_dir(cell.join("artifacts")).unwrap();
    write(cell.join("initial-layout.json"), &maps);
    let definition = &manifest.cells[0];
    let controls = definition
        .controls
        .iter()
        .map(|(id, spec)| {
            fs::write(cell.join("artifacts").join(id), binary).unwrap();
            let mut c = artifact.clone();
            c.label = id.clone();
            c.mode = spec.identity().unwrap();
            c.binary = cell.join("artifacts").join(id);
            c
        })
        .collect::<Vec<_>>();
    let order = if single {
        vec![vec![0]; 2]
    } else {
        schedule(2, 2, 1701).unwrap()
    };
    write(
        cell.join("campaign.json"),
        &json!({"schema":2,"controls":controls,"seed":1701,"blocks":order,"initial_error":null,"artifact_preservation_ns":1,
        "initial_verification_ns":1,"runner":{},"runner_sha256":"runner","sampling":"test",
        "workload":{"schema":"diff-dirs.comparison-cell/v1","cell":definition,"measurement":"timing","regime":"preverified","fixture_identity":ready.identity().unwrap(),
        "plan_sha256":ready.plan_sha256,"poisoned":null,"layout_coverage":maps.coverage,"timer_scope":sample::TIMER_SCOPE}}),
    );
    let stable = inventory::stable(&maps, &maps).unwrap();
    let reference = |id: &str| -> diff_dirs_perf_fixture::oracle::ReferenceRow {
        serde_json::from_value(
            json!({"destination":"d0","path":id,"source_kind":if id.is_empty(){"directory"}else{"file"},"target_kind":if id.is_empty(){"directory"}else{"file"},
            "kind_equal":true,"size_equal":true,"mtime_equal":true,"mode_equal":true,"bytes_equal":true,"link_equal":null,"mutation_classes":[]}),
        )
        .unwrap()
    };
    let mut rows = Vec::new();
    for (block, indices) in order.iter().enumerate() {
        for (position, &index) in indices.iter().enumerate() {
            let sequence = rows.len();
            let c = &controls[index];
            let spec = &definition.controls[index].1;
            let prepared = Prepared::from_reference(
                &ready,
                spec,
                std::collections::BTreeMap::from([
                    (("d0".into(), "".into()), reference("")),
                    (("d0".into(), "f".into()), reference("f")),
                ]),
                Some(&maps),
            )
            .unwrap();
            let outcomes = vec![Outcome {
                destination: "d0".into(),
                path: "f".into(),
                source: "file".into(),
                target: Some("file".into()),
                selected: true,
                opaque: false,
                verdict: if unsupported {
                    Verdict::Unsupported
                } else {
                    Verdict::Equal
                },
                code: unsupported.then_some(1),
            }];
            let validation = oracle::validate(&prepared, Some(&maps), &outcomes).unwrap();
            assert!(validation.valid);
            let (desired, owned) = prepared.declaration_identities();
            let observation: Observation=serde_json::from_value(json!({"schema":sample::OBSERVATION_SCHEMA,"measurement":"timing","binary_sha256":c.sha256,
                "recipe_identity":spec.recipe.identity().unwrap(),"recipe_id":spec.recipe.id().unwrap(),"guarantee":spec.recipe.guarantee(),"run":spec,"run_id":spec.identity().unwrap(),
                "fixture_identity":ready.identity().unwrap(),"plan_sha256":ready.plan_sha256,"selection_sha256":prepared.selection_sha256,"timer_scope":sample::TIMER_SCOPE,
                "regime":"preverified","api_ns":100,"preparation_ns":1,"warmup_ns":0,"verification_ns":1,"outcomes_sha256":sha256(&canonical(&outcomes).unwrap()),"outcomes":outcomes,
                "outcome_charged_bytes":1024,"declaration_setup_ns":1,"declaration_payload_bytes":1024,"desired_manifest_sha256":desired,"owned_manifest_sha256":owned,
                "source_diagnostics":[],"groups":1,"route_metadata_checks":0,"validation":validation,"phase_counters":null,"layout_stability":stable,"layout_certified":!unsupported,"cache_protocol":"parser test"})).unwrap();
            let stem = cell.join(format!("sample-{sequence:04}-{}", c.label));
            let argv = vec![
                "sample".into(),
                ready.root.display().to_string(),
                "--run".into(),
                stem.with_extension("run.json").display().to_string(),
                "--regime".into(),
                "preverified".into(),
                "--evidence-stem".into(),
                stem.display().to_string(),
                "--parent-lock-held".into(),
            ];
            let process = json!({"argv":std::iter::once(c.binary.display().to_string()).chain(argv.clone()).collect::<Vec<_>>(),"code":0,"signal":null,"timed_out":false,"elapsed_ns":200});
            write(stem.with_extension("stdout"), &observation);
            write(stem.with_extension("json"), &process);
            write(stem.with_extension("run.json"), spec);
            for suffix in [
                "parent-layout-before.json",
                "parent-layout-after.json",
                "layout-before.json",
                "layout-after.json",
            ] {
                write(stem.with_extension(suffix), &maps)
            }
            rows.push(json!({"sequence":sequence,"block":block,"position":position,"label":c.label,"argv":argv,"preparation_ns":1,"process_ns":200,"verification_ns":1,
                "api_ns":100,"native_ns":null,"exit_code":0,"error":null,"started_unix_ns":sequence+1,
                "details":{"observation":observation,"child_process":process,"layout_start":stable,"layout_post":stable,
                "pairing":{"predicate":spec.recipe.predicate(),"coverage":prepared.selection_sha256,"layout_certified":!unsupported,"measurement":"timing","timer_scope":sample::TIMER_SCOPE,
                "regime":"preverified","inspection":spec.inspection,"directory":spec.directory,"destinations":spec.destination_ids,"threads":spec.threads,
                "max_outcomes":spec.max_outcomes,"max_outcome_bytes":spec.max_outcome_bytes,"fixture":ready.identity().unwrap(),"plan":ready.plan_sha256}}}));
        }
    }
    write_rows(&cell, &rows);
    write(
        cell.join("summary.json"),
        &json!({"passed":true,"failed_samples":0,"final_error":null,"final_checks":{"fixture_unchanged":true,"poisoned":false,"measurement":"timing"},
        "final_verification_ns":1,"paired_spreads":{},"pairs":[],"interpretation":"test"}),
    );
    temp
}
fn rows(cell: &Path) -> Vec<Value> {
    fs::read_to_string(cell.join("samples.jsonl"))
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}
fn write_rows(cell: &Path, rows: &[Value]) {
    fs::write(
        cell.join("samples.jsonl"),
        rows.iter()
            .flat_map(|r| canonical(r).unwrap())
            .collect::<Vec<_>>(),
    )
    .unwrap();
}
fn rewrite_child(cell: &Path, row: &Value) {
    write(
        cell.join(format!(
            "sample-{:04}-{}.stdout",
            row["sequence"].as_u64().unwrap(),
            row["label"].as_str().unwrap()
        )),
        &row["details"]["observation"],
    );
}

#[test]
fn retained_reports_reject_inconsistent_chronology_failures_regimes_and_certificates() {
    for variant in [
        "control",
        "empty",
        "failed",
        "regime",
        "certificate",
        "forged-stability",
        "missing-evidence",
        "source-mode",
        "duplicate",
        "seed",
        "completion",
        "layout-predicate",
    ] {
        let root = fixture(true, false);
        let cell = root.path().join("layout");
        let mut rows = rows(&cell);
        match variant {
            "control" => (),
            "empty" => {
                let mut c = read(cell.join("campaign.json"));
                c["blocks"] = json!([]);
                write(cell.join("campaign.json"), &c);
                rows.clear();
            }
            "failed" => {
                rows[0]["error"] = json!("retained failed child");
                rows[0]["api_ns"] = Value::Null;
            }
            "regime" => {
                rows[0]["details"]["observation"]["regime"] = json!("warm-repeat");
                rows[0]["details"]["pairing"]["regime"] = json!("warm-repeat");
                rewrite_child(&cell, &rows[0]);
            }
            "certificate" | "forged-stability" => {
                rows[0]["details"]["observation"]["layout_certified"] = json!(true);
                rows[0]["details"]["pairing"]["layout_certified"] = json!(true);
                if variant == "forged-stability" {
                    rows[0]["details"]["observation"]["layout_stability"] = json!({"stable_supported":["source/f","destinations/d0/f"],"changed":{},"uncertified":{}});
                }
                rewrite_child(&cell, &rows[0]);
            }
            "missing-evidence" => {
                let stem = PathBuf::from(rows[0]["argv"][7].as_str().unwrap());
                fs::remove_file(stem.with_extension("parent-layout-after.json")).unwrap();
            }
            "source-mode" => {
                let mut c = read(cell.join("campaign.json"));
                c["workload"]["cell"]["controls"][0][1]["source_mode"] = json!("separate-sessions");
                write(cell.join("campaign.json"), &c);
            }
            "duplicate" => rows[1] = rows[0].clone(),
            "seed" => {
                let mut c = read(cell.join("campaign.json"));
                c["seed"] = json!(1702);
                write(cell.join("campaign.json"), &c);
            }
            "completion" => {
                let mut c = read(root.path().join("complete.json"));
                c["cells"] = json!([]);
                write(root.path().join("complete.json"), &c);
            }
            "layout-predicate" => {
                let o = &mut rows[0]["details"]["observation"];
                o["outcomes"][0]["verdict"] = json!("equal");
                o["outcomes"][0]["code"] = Value::Null;
                let outcomes: Vec<Outcome> = serde_json::from_value(o["outcomes"].clone()).unwrap();
                o["outcomes_sha256"] = json!(sha256(&canonical(&outcomes).unwrap()));
                o["validation"]["confusion"] = json!({"Equal/Equal":1});
                rewrite_child(&cell, &rows[0]);
            }
            _ => unreachable!(),
        }
        write_rows(&cell, &rows);
        let result = report::retained(root.path());
        if variant == "control" {
            let r = result.unwrap();
            assert_eq!(r["passed"], true);
            assert_eq!(r["cells"]["layout"]["pairs"], json!([]));
        } else {
            assert!(result.is_err(), "{variant} was incorrectly accepted");
        }
    }
    let single = fixture(false, true);
    let r = report::retained(single.path()).unwrap();
    assert_eq!(r["cells"]["layout"]["pairs"], json!([]));
    let mut m = read(single.path().join("manifest.json"));
    m["blocks"] = json!(0);
    write(single.path().join("manifest.json"), &m);
    assert!(
        report::retained(single.path()).is_err(),
        "zero single-control repeats must be rejected"
    );
    let root = fixture(false, false);
    let r = report::retained(root.path()).unwrap();
    assert_eq!(r["cells"]["layout"]["pairs"].as_array().unwrap().len(), 2);
    // A consistent failed campaign is reportable, never a successful prefix.
    let cell = root.path().join("layout");
    let mut rows = rows(&cell);
    rows[0]["error"] = json!("failure");
    rows[0]["api_ns"] = Value::Null;
    write_rows(&cell, &rows);
    let mut summary = read(cell.join("summary.json"));
    summary["passed"] = json!(false);
    summary["failed_samples"] = json!(1);
    write(cell.join("summary.json"), &summary);
    let mut complete = read(root.path().join("complete.json"));
    complete["passed"] = json!(false);
    write(root.path().join("complete.json"), &complete);
    assert_eq!(report::retained(root.path()).unwrap()["passed"], false);
}
