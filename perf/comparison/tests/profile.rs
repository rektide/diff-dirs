use diff_dirs_perf_comparison::{cases, profile, sample::Observation};
use diff_dirs_perf_fixture::{FixtureSpec, generate, materialize, verify, write_record};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::Path, process::Command};

fn receipt(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path.join("receipt.json")).unwrap()).unwrap()
}

#[test]
fn profile_replays_the_same_cases_with_bounded_verified_outcomes_and_retains_errors() {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/comparison-tests");
    fs::create_dir_all(&parent).unwrap();
    let scratch = tempfile::tempdir_in(parent).unwrap().keep();
    let fixture = scratch.join("fixture");
    let plan = generate(
        serde_json::from_str::<FixtureSpec>(include_str!("../specs/profile-wide-1701.json"))
            .unwrap(),
    )
    .unwrap();
    let ready = materialize(&plan, &fixture).unwrap();
    let run = |fixture: &Path, dir: &Path, args: &[&str], repeats: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_diff-dirs-perf-comparison"))
            .arg("profile")
            .arg(fixture)
            .arg(dir)
            .args(["--regime", "warm-repeat", "--repeats", repeats])
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let profile_case = |label: &str, id: &str| {
        let dir = scratch.join(label);
        let (passed, errors) = run(&fixture, &dir, &["--case", id], "2");
        assert!(passed, "{errors}");
        let start: Value =
            serde_json::from_slice(&fs::read(dir.join("request.json")).unwrap()).unwrap();
        assert_eq!(start["status"], "incomplete");
        let row = receipt(&dir);
        assert_eq!(row["schema"], profile::SCHEMA);
        assert_eq!(row["status"], "complete");
        assert_eq!(row["verified_repeats"], 2);
        assert_eq!(row["warmup_verified"], true);
        assert_eq!(row["fixture_postverified"], true);
        assert_eq!(row["fixture_identity"], ready.identity().unwrap());
        assert_eq!(
            row["workload"]["run_id"],
            cases::resolve(id, &ready.root, &plan)
                .unwrap()
                .0
                .identity()
                .unwrap()
        );
        assert!(serde_json::from_value::<Observation>(row.clone()).is_err());
        row
    };
    let exact = profile_case("early", cases::EARLY_ID);
    let serial_id = format!("{}/serial", cases::ENUMERATED_GROUP);
    let serial = profile_case("serial", &serial_id);
    let parallel = profile_case("parallel", &format!("{}/width-4", cases::ENUMERATED_GROUP));
    let compiled = &parallel["build"]["compiled_inputs"];
    assert_eq!(compiled["tracy"], cfg!(feature = "tracy"));
    assert_eq!(
        compiled["profile_zones"]["inspect"],
        diff_dirs_tree_inspect::PROFILE_ZONES
    );
    assert_eq!(
        compiled["profile_zones"]["compare"],
        diff_dirs_tree_compare::PROFILE_ZONES
    );
    assert_eq!(
        serial["workload"]["wide_group"]["compatible_files_per_lane"],
        json!([128, 128])
    );
    assert_eq!(serial["outcome"], parallel["outcome"]);
    assert_ne!(serial["workload"]["run_id"], parallel["workload"]["run_id"]);
    assert_eq!(exact["outcome"]["selected"], 1);
    let selected = cases::select(&ready.root, &plan)
        .unwrap()
        .cases
        .into_iter()
        .find(|c| c.name == "early")
        .unwrap();
    assert_eq!(exact["workload"]["exact_case"]["path"], selected.path);

    let descriptor = scratch.join("run.json");
    let descriptor_path = descriptor.to_str().unwrap();
    let mut spec = cases::exact_run(&selected, "layout-full").unwrap();
    write_record(&descriptor, &spec).unwrap();
    let layout = scratch.join("layout");
    let (passed, errors) = run(&fixture, &layout, &["--run", descriptor_path], "2");
    assert!(passed, "{errors}");
    let row = receipt(&layout);
    assert_eq!(row["layout_checked_operations"], 3);
    assert!(row["layout_certified"].is_boolean());
    assert_eq!(row["layout_stability"]["changed"], json!({}));
    assert!(
        layout.join("layout-before.json").is_file() && layout.join("layout-after.json").is_file()
    );

    // Bound failure occurs in the real operation and still forces the logical postcheck.
    spec.max_outcome_bytes = 1;
    let descriptor = scratch.join("budget-run.json");
    let descriptor_path = descriptor.to_str().unwrap();
    write_record(&descriptor, &spec).unwrap();
    let budget = scratch.join("budget");
    assert!(!run(&fixture, &budget, &["--run", descriptor_path], "2").0);
    let failed = receipt(&budget);
    assert_eq!(failed["status"], "error");
    assert_eq!(failed["verified_repeats"], 0);
    assert_eq!(failed["error"]["stage"], "warmup");
    assert_eq!(failed["fixture_postverified"], true);

    let invalid = scratch.join("invalid-run.json");
    let mut value = serde_json::to_value(&spec).unwrap();
    value["unknown"] = json!(true);
    write_record(&invalid, &value).unwrap();
    let bad = scratch.join("bad-spec");
    assert!(!run(&fixture, &bad, &["--run", invalid.to_str().unwrap()], "2").0);
    assert!(
        receipt(&bad)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown field")
    );

    let bad = scratch.join("over-limit");
    assert!(!run(&fixture, &bad, &["--case", &serial_id], "10001").0);
    assert_eq!(receipt(&bad)["error"]["stage"], "request");
    let bad = scratch.join("not-ready");
    assert!(!run(&scratch.join("missing"), &bad, &["--case", &serial_id], "1").0);
    assert_eq!(receipt(&bad)["error"]["stage"], "fixture-precheck");
    let alias = scratch.join("target-alias");
    symlink(ready.root.join("source"), &alias).unwrap();
    assert!(
        !run(
            &fixture,
            &alias.join("not-created"),
            &["--case", &serial_id],
            "1"
        )
        .0
    );
    assert!(!alias.join("not-created").exists());
    assert!(
        !run(
            &fixture,
            &scratch.join("early"),
            &["--case", &serial_id],
            "1"
        )
        .0
    );
    assert_eq!(receipt(&scratch.join("early")), exact);
    assert_eq!(
        verify(&fixture).unwrap().identity().unwrap(),
        ready.identity().unwrap()
    );
}

#[test]
fn sample_refuses_even_dependency_only_profile_zones_before_observing() {
    let instrumented = cfg!(feature = "tracy")
        || diff_dirs_tree_inspect::PROFILE_ZONES
        || diff_dirs_tree_compare::PROFILE_ZONES;
    let out = Command::new(env!("CARGO_BIN_EXE_diff-dirs-perf-comparison"))
        .args(["sample", "/nonexistent-ready-fixture"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).contains("without tracy or linked profile-zones"),
        instrumented
    );
}

#[cfg(feature = "tracy")]
#[test]
fn attach_timeout_never_replays_and_retains_an_incomplete_receipt() {
    use std::{
        net::TcpListener,
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };

    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/comparison-tests");
    fs::create_dir_all(&parent).unwrap();
    let scratch = tempfile::tempdir_in(parent).unwrap();
    let fixture = scratch.path().join("fixture");
    let plan = generate(
        serde_json::from_str::<FixtureSpec>(include_str!("../specs/profile-wide-1701.json"))
            .unwrap(),
    )
    .unwrap();
    materialize(&plan, &fixture).unwrap();
    let tool = scratch.path().join("never-connects");
    fs::write(&tool, "#!/bin/sh\nexec sleep 30\n").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let dir = scratch.path().join("timeout");
    let start = Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_diff-dirs-perf-comparison"))
        .env("TRACY_PORT", port.to_string())
        .env_remove("TRACY_NO_EXIT")
        .arg("profile")
        .arg(&fixture)
        .arg(&dir)
        .args([
            "--case",
            cases::EARLY_ID,
            "--repeats",
            "1",
            "--tracy-capture",
        ])
        .arg(&tool)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(start.elapsed() < Duration::from_secs(20));
    let row = receipt(&dir);
    assert_eq!(row["status"], "incomplete");
    assert_eq!(row["error"]["stage"], "capture");
    assert!(
        row["error"]["message"]
            .as_str()
            .unwrap()
            .contains("attach deadline")
    );
    assert_eq!(row["verified_repeats"], 0);
    assert_eq!(row["capture"]["attached"], false);
    assert_eq!(row["fixture_postverified"], true);
    assert!(!dir.join("comparison.tracy").exists());
}
