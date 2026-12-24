#![cfg(feature = "phase-diagnostics")]
//! Bounded smoke campaign for diagnosed instrument rows. These run the actual
//! feature-built binary on tiny owned fixtures and verify row shape, clean
//! zero-effect phases and calibration presence. This validates the
//! instrument; it is never timing evidence.

use diff_dirs_perf_runner::{
    fixture::{self, Fixture},
    scenario::{self, Scenario},
};
use std::{fs, path::Path, process::Command};

fn row_for(case_root: &Path, mode: &str, threads: usize) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_diff-dirs-perf-operation"))
        .arg("sample")
        .arg(case_root)
        .arg(mode)
        .arg(threads.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "threads {threads}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn diagnosed_instrument_emits_valid_schema_two_rows() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/operation-phase-tests");
    fs::create_dir_all(&root).unwrap();
    let owned = tempfile::tempdir_in(&root).unwrap();
    let fixture_root = owned.path().join("fixture");
    fixture::setup(&fixture_root, None).unwrap();
    let fixture: Fixture =
        serde_json::from_slice(&fs::read(fixture_root.join("fixture.json")).unwrap()).unwrap();
    let mut sequence = 0;
    for threads in [0, 4] {
        for scenario in [Scenario::Clean, Scenario::Sparse] {
            let case = scenario::prepare(
                &fixture,
                &owned.path().join(format!("case-{sequence}")),
                scenario,
                2,
            )
            .unwrap();
            sequence += 1;
            let row = row_for(&case.root, "none", threads);
            assert_eq!(row["schema"], 2, "{scenario:?}/{threads}");
            assert_eq!(row["measurement"], "phase-diagnostic");
            assert_eq!(row["destinations"], 2);
            assert_eq!(row["threads"], threads);
            assert!(row["api_ns"].as_u64().unwrap() > 0);
            let counters = &row["phase_counters"];
            assert_eq!(counters["schema"], 1);
            assert_eq!(counters["class_table"], "diff-dirs.phases-v2");
            assert_eq!(counters["coverage"], "mirror-primitives-v1");
            assert_eq!(
                counters["duration_scope"],
                "summed-elapsed-library-primitive-ns"
            );
            let destinations = counters["destinations"].as_array().unwrap();
            assert_eq!(destinations.len(), 2);
            for destination in destinations {
                assert_eq!(destination["valid"], true, "{scenario:?}/{threads}");
            }
            let overhead = &counters["overhead"];
            assert!(
                overhead["calibration"]["clock_pair_loop"].as_u64().unwrap() > 0,
                "calibration self-report present"
            );
            assert!(overhead["calibration_ns"].as_u64().unwrap() > 0);
            assert!(overhead["events_recorded"].as_u64().unwrap() > 0);
            if scenario == Scenario::Clean {
                assert_eq!(row["zero_operations"], true);
                assert_eq!(
                    counters["validity"]["zero_effect_phases"], true,
                    "{scenario:?}/{threads}"
                );
                for (name, class) in counters["total"]["classes"].as_object().unwrap() {
                    if name.starts_with("effect.") {
                        assert_eq!(class["count"], 0, "clean effect class {name}: {class}");
                    }
                }
            } else {
                assert_eq!(row["zero_operations"], false);
                assert_eq!(counters["validity"]["zero_effect_phases"], false);
            }
            assert_eq!(counters["validity"]["valid"], true);
            // Total is the checked per-destination sum, never a second
            // independent measurement.
            for (name, total) in counters["total"]["classes"].as_object().unwrap() {
                let sum: u64 = destinations
                    .iter()
                    .filter_map(|d| d["classes"][name]["count"].as_u64())
                    .sum();
                assert_eq!(total["count"].as_u64(), Some(sum), "class {name} total");
            }
            case.verify().unwrap();
        }
    }
    fixture::verify(&fixture_root, &fixture, true).unwrap();
}
