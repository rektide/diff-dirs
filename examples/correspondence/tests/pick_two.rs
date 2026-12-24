use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use diff_dirs_examples_correspondence::pick_two::{
    Cost, CostBounds, DriveSpec, PickTwoError, PricingRule, Save, TieBreak, survey_dense,
    survey_dense_with_withhold, survey_sparse, survey_sparse_with_withhold,
};
use diff_dirs_transfer_sync::{CopyPolicy, seed_leaves};
use diff_dirs_tree_api::{Comparison, ComparisonRecipe, NoCheck, ObserveAll, Step, Walker};
use tempfile::{TempDir, tempdir};

fn write_bytes(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    let mut f = File::create(path).expect("create file");
    f.write_all(data).expect("write bytes");
}

fn write_same_mtime(path: &Path, data: &[u8], mtime: std::time::SystemTime) {
    write_bytes(path, data);
    let f = File::options()
        .write(true)
        .open(path)
        .expect("open for mtime");
    f.set_modified(mtime).expect("set_modified");
}

struct StandardFixture {
    master: TempDir,
    drive_a: TempDir,
    drive_b: TempDir,
    drive_c: TempDir,
}

impl StandardFixture {
    fn create() -> Self {
        let master = tempdir().expect("master tempdir");
        let drive_a = tempdir().expect("drive A tempdir");
        let drive_b = tempdir().expect("drive B tempdir");
        let drive_c = tempdir().expect("drive C tempdir");

        // Master S: 6 regular files + master-only empty subdir `common/empty/`
        write_bytes(&master.path().join("north/day"), b"12345678"); // 8B
        write_bytes(&master.path().join("north/night"), b"abcdef"); // 6B
        write_bytes(&master.path().join("south/day"), b"1234567"); // 7B
        write_bytes(&master.path().join("south/night"), b"12345"); // 5B
        write_bytes(&master.path().join("common/legend"), b"OK"); // 2B
        write_bytes(&master.path().join("common/calibration"), b"X"); // 1B
        fs::create_dir_all(master.path().join("common/empty")).expect("empty subdir");

        let night_mtime = fs::metadata(master.path().join("north/night"))
            .expect("master north/night metadata")
            .modified()
            .expect("master north/night mtime");

        // Drive A:
        // - north/day: good (8B)
        // - north/night: SAME length (6B) AND SAME mtime, WRONG bytes!
        // - south/day: good (7B)
        // - common/legend: good (2B)
        // - north/extra_on_a: extra drive-only file (must be ignored without failing master coverage)
        write_bytes(&drive_a.path().join("north/day"), b"12345678");
        write_same_mtime(&drive_a.path().join("north/night"), b"WRONG!", night_mtime);
        write_bytes(&drive_a.path().join("south/day"), b"1234567");
        write_bytes(&drive_a.path().join("common/legend"), b"OK");
        write_bytes(
            &drive_a.path().join("north/extra_on_a"),
            b"extra-file-ignored",
        );

        // Drive B:
        // - north/day: good (8B)
        // - north/night: good (6B)
        // - lacks `south/` entirely!
        // - common/legend: good (2B)
        write_bytes(&drive_b.path().join("north/day"), b"12345678");
        write_bytes(&drive_b.path().join("north/night"), b"abcdef");
        write_bytes(&drive_b.path().join("common/legend"), b"OK");

        // Drive C:
        // - north/day: BLOCKING DIRECTORY!
        // - north/night: good (6B)
        // - south/night: good (5B)
        // - common/legend: good (2B)
        fs::create_dir_all(drive_c.path().join("north/day/inside_blocking_dir"))
            .expect("blocking dir on C");
        write_bytes(&drive_c.path().join("north/night"), b"abcdef");
        write_bytes(&drive_c.path().join("south/night"), b"12345");
        write_bytes(&drive_c.path().join("common/legend"), b"OK");

        Self {
            master,
            drive_a,
            drive_b,
            drive_c,
        }
    }

    fn drives(&self) -> Vec<DriveSpec> {
        vec![
            DriveSpec::new("A", self.drive_a.path()),
            DriveSpec::new("B", self.drive_b.path()),
            DriveSpec::new("C", self.drive_c.path()),
        ]
    }
}

/// Independent pure-std exhaustive oracle over master `S` and arbitrary candidate drives.
fn independent_oracle(
    master: &Path,
    drives: &[DriveSpec],
) -> (BTreeMap<Vec<String>, Cost>, BTreeMap<Vec<String>, Cost>) {
    fn walk_master(root: &Path, cur: &Path, files: &mut Vec<(String, PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(cur)
            .expect("read_dir")
            .map(|e| e.expect("dir entry"))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let ft = entry.file_type().expect("file_type");
            if ft.is_dir() {
                walk_master(root, &path, files);
            } else if ft.is_file() {
                let rel = path.strip_prefix(root).expect("strip_prefix").to_path_buf();
                let project = rel
                    .components()
                    .next()
                    .expect("project component")
                    .as_os_str()
                    .to_string_lossy()
                    .into_owned();
                let bytes = fs::read(&path).expect("read master file");
                files.push((project, rel, bytes));
            }
        }
    }

    let mut master_files = Vec::new();
    walk_master(master, master, &mut master_files);

    let mut sorted_drives: Vec<&DriveSpec> = drives.iter().collect();
    sorted_drives.sort_by(|a, b| a.id.cmp(&b.id));
    let n = sorted_drives.len();

    let mut projects = BTreeSet::new();
    for (proj, _, _) in &master_files {
        projects.insert(proj.clone());
    }

    // For each file, compute bitmask of drives holding exact regular-file match.
    let file_masks: Vec<(String, u64, u32)> = master_files
        .iter()
        .map(|(proj, rel, master_bytes)| {
            let mut mask = 0u32;
            for (idx, d) in sorted_drives.iter().enumerate() {
                let candidate = d.root.join(rel);
                if let Ok(meta) = fs::symlink_metadata(&candidate)
                    && meta.is_file()
                    && fs::read(&candidate).ok().as_deref() == Some(master_bytes.as_slice())
                {
                    mask |= 1u32 << idx;
                }
            }
            (proj.clone(), master_bytes.len() as u64, mask)
        })
        .collect();

    let mut free_quotes = BTreeMap::new();
    let mut base_quotes = BTreeMap::new();

    for subset_mask in 1u32..(1u32 << n) {
        let subset_ids: Vec<String> = (0..n)
            .filter(|&i| (subset_mask & (1u32 << i)) != 0)
            .map(|i| sorted_drives[i].id.clone())
            .collect();

        // FreeMixing
        let mut free_cost = Cost::ZERO;
        for &(_, bytes, fmask) in &file_masks {
            if (fmask & subset_mask) == 0 {
                free_cost.bytes += bytes;
                free_cost.files += 1;
            }
        }
        free_quotes.insert(subset_ids.clone(), free_cost);

        // OneBasePerProject
        let mut base_cost = Cost::ZERO;
        for proj in &projects {
            let best_proj = (0..n)
                .filter(|&i| (subset_mask & (1u32 << i)) != 0)
                .map(|i| {
                    let bit = 1u32 << i;
                    let mut missing = Cost::ZERO;
                    for (fproj, bytes, fmask) in &file_masks {
                        if fproj == proj && (*fmask & bit) == 0 {
                            missing.bytes += *bytes;
                            missing.files += 1;
                        }
                    }
                    missing
                })
                .min()
                .expect("nonempty subset");
            base_cost.bytes += best_proj.bytes;
            base_cost.files += best_proj.files;
        }
        base_quotes.insert(subset_ids, base_cost);
    }

    (free_quotes, base_quotes)
}

#[cfg(unix)]
struct ChmodGuard {
    path: PathBuf,
    restore_mode: u32,
}

#[cfg(unix)]
impl ChmodGuard {
    fn set(path: impl Into<PathBuf>, temp_mode: u32, restore_mode: u32) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let path = path.into();
        fs::set_permissions(&path, fs::Permissions::from_mode(temp_mode)).expect("chmod");
        Self { path, restore_mode }
    }
}

#[cfg(unix)]
impl Drop for ChmodGuard {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(self.restore_mode));
    }
}

#[test]
fn exhaustive_seven_subset_oracle_parity_and_stat_trap_caught() {
    let fx = StandardFixture::create();
    let drives = fx.drives();

    // First verify that `stat_key()` alone would falsely report A's `north/night` as Equal!
    let mut stat_walker = Walker::bind_roots(
        ObserveAll::paired_only().with_recipe(ComparisonRecipe::stat_key()),
        fx.master.path(),
        vec![diff_dirs_tree_api::LaneSpec::new(fx.drive_a.path())],
    )
    .expect("stat walker");
    let mut stat_saw_equal_night = false;
    while let Some(step) = stat_walker.next_step().expect("step") {
        if let Step::Group(g) = step {
            if g.relative() == Path::new("north") {
                let obs = g.lane(0).unwrap();
                for e in obs.entries() {
                    if e.name == "night" {
                        stat_saw_equal_night = e.comparison == Comparison::Equal;
                    }
                }
            }
            g.commit_default();
        }
    }
    assert!(
        stat_saw_equal_night,
        "fixture must ensure A's north/night has identical size and mtime so stat_key() is fooled"
    );

    let (oracle_free, oracle_base) = independent_oracle(fx.master.path(), &drives);

    // Verify expected exact numbers from assessment-first-zoomed-out0.gpt63ax.md
    let expected: &[(&[&str], u64, u64)] = &[
        (&["A"], 12, 12),
        (&["B"], 13, 13),
        (&["C"], 16, 16),
        (&["A", "B"], 6, 6),
        (&["A", "C"], 1, 12),
        (&["B", "C"], 8, 8),
        (&["A", "B", "C"], 1, 6),
    ];

    let dense = survey_dense(fx.master.path(), &drives, Save::QuoteOnly).expect("dense survey");
    let sparse = survey_sparse(fx.master.path(), &drives, Save::QuoteOnly).expect("sparse survey");

    assert_eq!(
        dense.metrics().retained_names,
        0,
        "QuoteOnly must retain 0 paths"
    );
    assert_eq!(dense.metrics().spooled_witness_rows, 0);
    assert_eq!(
        sparse.metrics().retained_names,
        0,
        "QuoteOnly must retain 0 paths"
    );
    assert_eq!(sparse.metrics().spooled_witness_rows, 0);

    for &(subset, exp_free, exp_base) in expected {
        let key: Vec<String> = subset.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(oracle_free[&key].bytes, exp_free, "oracle free {subset:?}");
        assert_eq!(oracle_base[&key].bytes, exp_base, "oracle base {subset:?}");

        assert_eq!(
            dense.quote(subset, PricingRule::FreeMixing).unwrap(),
            oracle_free[&key]
        );
        assert_eq!(
            dense.quote(subset, PricingRule::OneBasePerProject).unwrap(),
            oracle_base[&key]
        );
        assert_eq!(
            sparse.quote(subset, PricingRule::FreeMixing).unwrap(),
            oracle_free[&key]
        );
        assert_eq!(
            sparse
                .quote(subset, PricingRule::OneBasePerProject)
                .unwrap(),
            oracle_base[&key]
        );
    }

    assert_eq!(dense.definite_histogram(), sparse.definite_histogram());
    assert_eq!(dense.projects(), sparse.projects());

    // Winners for k=2 differ by pricing rule!
    let free_winner = dense.choose(2, PricingRule::FreeMixing).unwrap();
    assert!(free_winner.settled);
    assert_eq!(free_winner.chosen_drives, vec!["A", "C"]);
    assert_eq!(
        free_winner.cost_bounds,
        CostBounds::exact(Cost { bytes: 1, files: 1 })
    );

    let base_winner = dense.choose(2, PricingRule::OneBasePerProject).unwrap();
    assert!(base_winner.settled);
    assert_eq!(base_winner.chosen_drives, vec!["A", "B"]);
    assert_eq!(
        base_winner.cost_bounds,
        CostBounds::exact(Cost { bytes: 6, files: 2 })
    );
}

#[test]
fn zero_byte_missing_file_is_counted_and_seeded() {
    let master = tempdir().unwrap();
    let drive_a = tempdir().unwrap();
    let drive_b = tempdir().unwrap();
    let spool_dir = tempdir().unwrap();
    let patch_dir = tempdir().unwrap();

    write_bytes(&master.path().join("proj/present"), b"abc");
    write_bytes(&master.path().join("proj/zero_missing"), b"");
    write_bytes(&drive_a.path().join("proj/present"), b"abc");
    write_bytes(&drive_b.path().join("proj/present"), b"abc");

    let drives = vec![
        DriveSpec::new("A", drive_a.path()),
        DriveSpec::new("B", drive_b.path()),
    ];
    let spool = spool_dir.path().join("zero.tsv");
    let survey = survey_dense(master.path(), &drives, Save::Witnesses(&spool)).unwrap();

    let free = survey.quote(&["A", "B"], PricingRule::FreeMixing).unwrap();
    assert_eq!(
        free,
        Cost { bytes: 0, files: 1 },
        "0-byte missing file must still count as 1 file"
    );

    let trip = survey.choose(1, PricingRule::OneBasePerProject).unwrap();
    assert_eq!(
        trip.chosen_drives,
        vec!["A"],
        "lexicographic tie-break selects A"
    );
    assert_eq!(
        trip.cost_bounds,
        CostBounds::exact(Cost { bytes: 0, files: 1 })
    );

    let paths = survey.supplement(&trip, &spool).unwrap();
    assert_eq!(paths, vec![PathBuf::from("proj/zero_missing")]);

    seed_leaves(
        master.path(),
        patch_dir.path(),
        &paths,
        CopyPolicy::Copy,
        NoCheck,
    )
    .unwrap();
    assert_eq!(
        fs::read(patch_dir.path().join("proj/zero_missing")).unwrap(),
        b""
    );
}

#[test]
fn drive_order_permutation_invariance() {
    let fx = StandardFixture::create();
    let a = DriveSpec::new("A", fx.drive_a.path());
    let b = DriveSpec::new("B", fx.drive_b.path());
    let c = DriveSpec::new("C", fx.drive_c.path());

    let perms = [
        vec![a.clone(), b.clone(), c.clone()],
        vec![c.clone(), a.clone(), b.clone()],
        vec![b.clone(), c.clone(), a.clone()],
    ];

    let spool_dir = tempdir().unwrap();
    let baseline = survey_dense(
        fx.master.path(),
        &perms[0],
        Save::Witnesses(&spool_dir.path().join("p0.tsv")),
    )
    .unwrap();
    let baseline_spool = fs::read_to_string(spool_dir.path().join("p0.tsv")).unwrap();

    for (idx, perm) in perms.iter().enumerate() {
        let sp_dense = spool_dir.path().join(format!("dense_{idx}.tsv"));
        let sp_sparse = spool_dir.path().join(format!("sparse_{idx}.tsv"));
        let d = survey_dense(fx.master.path(), perm, Save::Witnesses(&sp_dense)).unwrap();
        let s = survey_sparse(fx.master.path(), perm, Save::Witnesses(&sp_sparse)).unwrap();

        assert_eq!(d.drive_ids(), baseline.drive_ids());
        assert_eq!(d.definite_histogram(), baseline.definite_histogram());
        assert_eq!(d.projects(), baseline.projects());
        assert_eq!(
            d.all_nonempty_quotes(PricingRule::FreeMixing).unwrap(),
            baseline
                .all_nonempty_quotes(PricingRule::FreeMixing)
                .unwrap()
        );
        assert_eq!(
            d.all_nonempty_quotes(PricingRule::OneBasePerProject)
                .unwrap(),
            baseline
                .all_nonempty_quotes(PricingRule::OneBasePerProject)
                .unwrap()
        );
        assert_eq!(
            d.choose(2, PricingRule::FreeMixing).unwrap(),
            baseline.choose(2, PricingRule::FreeMixing).unwrap()
        );
        assert_eq!(
            d.choose(2, PricingRule::OneBasePerProject).unwrap(),
            baseline.choose(2, PricingRule::OneBasePerProject).unwrap()
        );
        assert_eq!(fs::read_to_string(&sp_dense).unwrap(), baseline_spool);

        assert_eq!(s.definite_histogram(), baseline.definite_histogram());
        assert_eq!(s.projects(), baseline.projects());
        assert_eq!(
            s.choose(2, PricingRule::FreeMixing).unwrap(),
            baseline.choose(2, PricingRule::FreeMixing).unwrap()
        );
        assert_eq!(
            s.choose(2, PricingRule::OneBasePerProject).unwrap(),
            baseline.choose(2, PricingRule::OneBasePerProject).unwrap()
        );
        assert_eq!(fs::read_to_string(&sp_sparse).unwrap(), baseline_spool);
    }
}

#[test]
fn two_drive_totals_only_counterexample() {
    // Master has two equal-size 10B files.
    let master = tempdir().unwrap();
    write_bytes(&master.path().join("proj/f1"), b"0123456789");
    write_bytes(&master.path().join("proj/f2"), b"abcdefghij");

    // World 1: both X and Y have the SAME file `proj/f1`.
    let x1 = tempdir().unwrap();
    let y1 = tempdir().unwrap();
    write_bytes(&x1.path().join("proj/f1"), b"0123456789");
    write_bytes(&y1.path().join("proj/f1"), b"0123456789");

    // World 2: X has `proj/f1`, Y has `proj/f2` — identical individual totals (10B good, 10B missing each)!
    let x2 = tempdir().unwrap();
    let y2 = tempdir().unwrap();
    write_bytes(&x2.path().join("proj/f1"), b"0123456789");
    write_bytes(&y2.path().join("proj/f2"), b"abcdefghij");

    let s1 = survey_dense(
        master.path(),
        &[
            DriveSpec::new("X", x1.path()),
            DriveSpec::new("Y", y1.path()),
        ],
        Save::QuoteOnly,
    )
    .unwrap();
    let s2 = survey_dense(
        master.path(),
        &[
            DriveSpec::new("X", x2.path()),
            DriveSpec::new("Y", y2.path()),
        ],
        Save::QuoteOnly,
    )
    .unwrap();

    // Individual drive quotes are IDENTICAL in both worlds!
    assert_eq!(
        s1.quote(&["X"], PricingRule::FreeMixing).unwrap(),
        Cost {
            bytes: 10,
            files: 1
        }
    );
    assert_eq!(
        s1.quote(&["Y"], PricingRule::FreeMixing).unwrap(),
        Cost {
            bytes: 10,
            files: 1
        }
    );
    assert_eq!(
        s2.quote(&["X"], PricingRule::FreeMixing).unwrap(),
        Cost {
            bytes: 10,
            files: 1
        }
    );
    assert_eq!(
        s2.quote(&["Y"], PricingRule::FreeMixing).unwrap(),
        Cost {
            bytes: 10,
            files: 1
        }
    );

    // Joint {X, Y} FreeMixing quote separates the two worlds!
    assert_eq!(
        s1.quote(&["X", "Y"], PricingRule::FreeMixing).unwrap(),
        Cost {
            bytes: 10,
            files: 1
        }
    );
    assert_eq!(
        s2.quote(&["X", "Y"], PricingRule::FreeMixing).unwrap(),
        Cost { bytes: 0, files: 0 }
    );
}

#[test]
fn post_unplug_construction_and_byte_for_byte_reconstruction() {
    let fx = StandardFixture::create();
    let spool_dir = tempdir().unwrap();
    let spool_path = spool_dir.path().join("witnesses.tsv");

    // Record exact drive snapshots in memory ONLY for post-test verification of the reconstructed
    // project trees; the real filesystem roots passed to `survey_dense` will be deleted before `choose()`.
    let snapshot_tree = |root: &Path| -> BTreeMap<PathBuf, Vec<u8>> {
        fn rec(base: &Path, cur: &Path, map: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(cur).unwrap() {
                let entry = entry.unwrap();
                let p = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    rec(base, &p, map);
                } else if entry.file_type().unwrap().is_file() {
                    map.insert(
                        p.strip_prefix(base).unwrap().to_path_buf(),
                        fs::read(&p).unwrap(),
                    );
                }
            }
        }
        let mut m = BTreeMap::new();
        rec(root, root, &mut m);
        m
    };

    let mut drive_snapshots: BTreeMap<String, BTreeMap<PathBuf, Vec<u8>>> = BTreeMap::new();
    drive_snapshots.insert("A".to_owned(), snapshot_tree(fx.drive_a.path()));
    drive_snapshots.insert("B".to_owned(), snapshot_tree(fx.drive_b.path()));
    drive_snapshots.insert("C".to_owned(), snapshot_tree(fx.drive_c.path()));

    let master_files = snapshot_tree(fx.master.path());
    let drives = fx.drives();
    let path_a = fx.drive_a.path().to_path_buf();
    let path_b = fx.drive_b.path().to_path_buf();
    let path_c = fx.drive_c.path().to_path_buf();

    let survey =
        survey_dense(fx.master.path(), &drives, Save::Witnesses(&spool_path)).expect("survey");
    assert_eq!(survey.metrics().spooled_witness_rows, 6);

    // UNPLUG / DELETE all candidate drives BEFORE choosing!
    let StandardFixture {
        master,
        drive_a,
        drive_b,
        drive_c,
    } = fx;
    drop(drive_a);
    drop(drive_b);
    drop(drive_c);
    assert!(
        !path_a.exists() && !path_b.exists() && !path_c.exists(),
        "drives must be gone before choose()"
    );

    // Choose BOTH trips after unplugging.
    let free_trip = survey.choose(2, PricingRule::FreeMixing).unwrap();
    let base_trip = survey.choose(2, PricingRule::OneBasePerProject).unwrap();
    assert_eq!(free_trip.chosen_drives, vec!["A", "C"]);
    assert_eq!(base_trip.chosen_drives, vec!["A", "B"]);

    let free_paths = survey.supplement(&free_trip, &spool_path).unwrap();
    let base_paths = survey.supplement(&base_trip, &spool_path).unwrap();
    assert_eq!(free_paths, vec![PathBuf::from("common/calibration")]);
    assert_eq!(
        base_paths,
        vec![
            PathBuf::from("common/calibration"),
            PathBuf::from("south/night")
        ]
    );

    // Materialize BOTH supplements from the frozen master into fresh empty patch roots via `seed_leaves`.
    let free_patch = tempdir().unwrap();
    let base_patch = tempdir().unwrap();
    seed_leaves(
        master.path(),
        free_patch.path(),
        &free_paths,
        CopyPolicy::Copy,
        NoCheck,
    )
    .expect("seed free supplement");
    seed_leaves(
        master.path(),
        base_patch.path(),
        &base_paths,
        CopyPolicy::Copy,
        NoCheck,
    )
    .expect("seed base supplement");

    let free_patch_files = snapshot_tree(free_patch.path());
    let base_patch_files = snapshot_tree(base_patch.path());
    assert_eq!(
        free_patch_files.keys().cloned().collect::<Vec<_>>(),
        free_paths
    );
    assert_eq!(
        base_patch_files.keys().cloned().collect::<Vec<_>>(),
        base_paths
    );

    // Reconstruct every master file under FreeMixing (AC + free_patch) byte-for-byte.
    for (rel, expected_bytes) in &master_files {
        let got = free_patch_files
            .get(rel)
            .or_else(|| {
                free_trip.chosen_drives.iter().find_map(|id| {
                    drive_snapshots[id]
                        .get(rel)
                        .filter(|b| *b == expected_bytes)
                })
            })
            .unwrap_or_else(|| panic!("FreeMixing kit missing {}", rel.display()));
        assert_eq!(
            got,
            expected_bytes,
            "FreeMixing byte mismatch at {}",
            rel.display()
        );
    }

    // Reconstruct every master file under OneBasePerProject (single assigned base per project + base_patch) byte-for-byte.
    for (rel, expected_bytes) in &master_files {
        let proj = rel.components().next().unwrap().as_os_str().to_os_string();
        let assigned_drive = &base_trip.project_bases[&proj];
        let got = base_patch_files
            .get(rel)
            .or_else(|| drive_snapshots[assigned_drive].get(rel))
            .unwrap_or_else(|| {
                panic!(
                    "OneBasePerProject kit missing {} (project base {assigned_drive})",
                    rel.display()
                )
            });
        assert_eq!(
            got,
            expected_bytes,
            "OneBasePerProject byte mismatch at {}",
            rel.display()
        );
    }
}

#[cfg(unix)]
#[test]
fn required_lane_read_failure_invalidates_strict_quote() {
    let fx = StandardFixture::create();
    let drives = fx.drives();
    let spool_dir = tempdir().unwrap();

    // Case 1: unreadable subdirectory on drive B (`north/`).
    {
        let _guard = ChmodGuard::set(fx.drive_b.path().join("north"), 0o000, 0o700);
        let spool_d = spool_dir.path().join("fail_dir_dense.tsv");
        let spool_s = spool_dir.path().join("fail_dir_sparse.tsv");

        let err_d = survey_dense(fx.master.path(), &drives, Save::Witnesses(&spool_d)).unwrap_err();
        assert!(
            matches!(err_d, PickTwoError::LaneFailed { .. }),
            "expected LaneFailed, got {err_d:?}"
        );
        assert!(
            !spool_d.exists(),
            "failed survey must never publish a witness spool"
        );

        let err_s =
            survey_sparse(fx.master.path(), &drives, Save::Witnesses(&spool_s)).unwrap_err();
        assert!(
            matches!(err_s, PickTwoError::LaneFailed { .. }),
            "expected LaneFailed, got {err_s:?}"
        );
        assert!(
            !spool_s.exists(),
            "failed sparse survey must never publish a witness spool"
        );
    }

    // Case 2: unreadable regular file on drive A (`north/day` — `exact_bytes()` open fails).
    {
        let _guard = ChmodGuard::set(fx.drive_a.path().join("north/day"), 0o000, 0o600);
        let spool_f = spool_dir.path().join("fail_file_dense.tsv");
        let err_f = survey_dense(fx.master.path(), &drives, Save::Witnesses(&spool_f)).unwrap_err();
        assert!(
            matches!(err_f, PickTwoError::LaneFailed { .. }),
            "expected LaneFailed, got {err_f:?}"
        );
        assert!(
            !spool_f.exists(),
            "failed file read must never publish a witness spool"
        );
    }
}

#[test]
fn decisive_unknown_round2_skips_irrelevant_reads_and_resolves_tie_breakers() {
    let fx = StandardFixture::create();
    let drives = fx.drives();
    let full = survey_dense(fx.master.path(), &drives, Save::QuoteOnly).unwrap();

    // Scenario A (Astra's exact example): withhold A's `north/night` (6B) in Round 1.
    let mut r1 = survey_dense_with_withhold(
        fx.master.path(),
        &drives,
        Save::QuoteOnly,
        |drive_id, rel| drive_id == "A" && rel == Path::new("north/night"),
    )
    .unwrap();

    assert_eq!(
        r1.metrics().comparisons_evaluated,
        full.metrics().comparisons_evaluated - 1
    );
    assert_eq!(
        r1.metrics().comparison_bytes,
        full.metrics().comparison_bytes - 12
    );
    assert_eq!(r1.undecided_cells().len(), 1);

    // 1) All 3 FreeMixing pair prices are ALREADY exact!
    assert_eq!(
        r1.quote(&["A", "B"], PricingRule::FreeMixing).unwrap(),
        Cost { bytes: 6, files: 2 }
    );
    assert_eq!(
        r1.quote(&["A", "C"], PricingRule::FreeMixing).unwrap(),
        Cost { bytes: 1, files: 1 }
    );
    assert_eq!(
        r1.quote(&["B", "C"], PricingRule::FreeMixing).unwrap(),
        Cost { bytes: 8, files: 2 }
    );
    let fm = r1.choose(2, PricingRule::FreeMixing).unwrap();
    assert!(fm.settled);
    assert_eq!(fm.chosen_drives, vec!["A", "C"]);
    assert!(
        fm.decisive_unknowns.is_empty(),
        "FreeMixing AC needs 0 Round 2 reads"
    );

    // 2) Under OneBasePerProject: AB=[6,6], BC=[8,8], AC=[6,12].
    assert_eq!(
        r1.quote_bounds(&["A", "C"], PricingRule::OneBasePerProject)
            .unwrap(),
        CostBounds {
            lower: Cost { bytes: 6, files: 2 },
            upper: Cost {
                bytes: 12,
                files: 3
            },
        }
    );

    // Lexicographic tie-break (`["A","B"] < ["A","C"]`) ALREADY settles AB without reading A:north/night!
    let lex = r1.choose(2, PricingRule::OneBasePerProject).unwrap();
    assert!(
        lex.settled,
        "AB must already be settled under lexicographic tie-break"
    );
    assert_eq!(lex.chosen_drives, vec!["A", "B"]);
    assert!(
        lex.decisive_unknowns.is_empty(),
        "AB already has B covering north with 0 missing"
    );

    // Tie-break preferring C leaves AC=[6,12] contending with AB=[6,6] -> ONLY (A, north/night) is decisive!
    let pref_c = TieBreak::PreferDrive("C".to_owned());
    let before = r1
        .choose_with_tie_break(2, PricingRule::OneBasePerProject, &pref_c)
        .unwrap();
    assert!(!before.settled);
    assert_eq!(
        before.contending_subsets,
        vec![vec!["A", "C"], vec!["A", "B"]]
    );
    assert_eq!(before.decisive_for_winner.len(), 1);
    assert_eq!(before.decisive_for_winner[0].drive_id, "A");
    assert_eq!(
        before.decisive_for_winner[0].rel,
        PathBuf::from("north/night")
    );

    // Resolve ONLY the decisive unknown via Round 2 `DeclaredExact`.
    let r2 = r1
        .resolve_decisive_round2(fx.master.path(), &drives, &before.decisive_unknowns, None)
        .unwrap();
    assert_eq!(r2.requested_cells, 1);
    assert_eq!(r2.resolved_cells, 1);
    assert_eq!(
        r2.donor_listings, 0,
        "Round 2 DeclaredExact must perform 0 donor readdir"
    );
    assert_eq!(
        r2.target_listings, 0,
        "Round 2 DeclaredExact must perform 0 target readdir"
    );
    assert_eq!(r2.comparisons_evaluated, 1);
    assert_eq!(r2.comparison_bytes, 12);
    assert_eq!(r2.drives_contacted, vec!["A"]);

    let after = r1
        .choose_with_tie_break(2, PricingRule::OneBasePerProject, &pref_c)
        .unwrap();
    assert!(after.settled);
    assert_eq!(after.chosen_drives, vec!["A", "B"]);
    assert_eq!(
        after.cost_bounds,
        CostBounds::exact(Cost { bytes: 6, files: 2 })
    );
    assert!(after.decisive_unknowns.is_empty());

    // Scenario B: withhold BOTH (A, north/night) AND (A, south/day) with witness spool.
    // FreeMixing only needs (A, south/day) to settle AND construct AC — (A, north/night) stays unread!
    let spool_dir = tempdir().unwrap();
    let spool_path = spool_dir.path().join("r2_witnesses.tsv");
    let mut r1b = survey_sparse_with_withhold(
        fx.master.path(),
        &drives,
        Save::Witnesses(&spool_path),
        |drive_id, rel| {
            drive_id == "A" && (rel == Path::new("north/night") || rel == Path::new("south/day"))
        },
    )
    .unwrap();
    assert_eq!(r1b.undecided_cells().len(), 2);

    let fm_before = r1b.choose(2, PricingRule::FreeMixing).unwrap();
    assert!(!fm_before.settled);
    assert_eq!(
        fm_before.decisive_unknowns.len(),
        1,
        "only (A, south/day) is decisive; (A, north/night) is irrelevant"
    );
    assert_eq!(
        fm_before.decisive_unknowns[0].rel,
        PathBuf::from("south/day")
    );

    let r2b = r1b
        .resolve_decisive_round2(
            fx.master.path(),
            &drives,
            &fm_before.decisive_unknowns,
            Some(&spool_path),
        )
        .unwrap();
    assert_eq!(r2b.comparisons_evaluated, 1);
    assert_eq!(r2b.comparison_bytes, 14);
    assert_eq!(
        r1b.undecided_cells().len(),
        1,
        "(A, north/night) was never read and remains harmlessly undecided"
    );

    let fm_after = r1b.choose(2, PricingRule::FreeMixing).unwrap();
    assert!(fm_after.settled);
    assert_eq!(fm_after.chosen_drives, vec!["A", "C"]);
    assert!(fm_after.decisive_unknowns.is_empty());
    let supp = r1b.supplement(&fm_after, &spool_path).unwrap();
    assert_eq!(supp, vec![PathBuf::from("common/calibration")]);
}

#[test]
fn dense_vs_sparse_wide_absent_branch_comparison() {
    let master = tempdir().unwrap();
    let da = tempdir().unwrap();
    let db = tempdir().unwrap();
    let dc = tempdir().unwrap();

    // Shared branch present on all 3 drives
    for i in 0..5 {
        let rel = format!("shared/f_{i:02}");
        write_bytes(&master.path().join(&rel), b"shared-data");
        write_bytes(&da.path().join(&rel), b"shared-data");
        write_bytes(&db.path().join(&rel), b"shared-data");
        write_bytes(&dc.path().join(&rel), b"shared-data");
    }

    // Partially absent branch: present on A and C, absent on B
    for i in 0..10 {
        let rel = format!("partial_no_b/f_{i:02}");
        write_bytes(&master.path().join(&rel), b"partial");
        write_bytes(&da.path().join(&rel), b"partial");
        write_bytes(&dc.path().join(&rel), b"partial");
    }

    // Wide wholly absent branch: 10 subdirs * 20 files = 200 files absent on ALL 3 drives
    for d in 0..10 {
        for f in 0..20 {
            let rel = format!("absent_wide/sub_{d:02}/file_{f:02}");
            write_bytes(&master.path().join(&rel), b"0123456789");
        }
    }

    let drives = vec![
        DriveSpec::new("A", da.path()),
        DriveSpec::new("B", db.path()),
        DriveSpec::new("C", dc.path()),
    ];

    let dense = survey_dense(master.path(), &drives, Save::QuoteOnly).unwrap();
    let sparse = survey_sparse(master.path(), &drives, Save::QuoteOnly).unwrap();

    // Identical mathematical results across every subset and rule
    assert_eq!(dense.definite_histogram(), sparse.definite_histogram());
    assert_eq!(dense.projects(), sparse.projects());
    assert_eq!(
        dense.all_nonempty_quotes(PricingRule::FreeMixing).unwrap(),
        sparse.all_nonempty_quotes(PricingRule::FreeMixing).unwrap()
    );
    assert_eq!(
        dense
            .all_nonempty_quotes(PricingRule::OneBasePerProject)
            .unwrap(),
        sparse
            .all_nonempty_quotes(PricingRule::OneBasePerProject)
            .unwrap()
    );

    let dm = dense.metrics();
    let sm = sparse.metrics();

    // Both share 1 donor listing per master directory and avoid target listings in absent subtrees.
    assert_eq!(dm.donor_listings, sm.donor_listings);
    assert_eq!(dm.target_listings, sm.target_listings);
    assert_eq!(dm.comparison_bytes, sm.comparison_bytes);
    assert_eq!(dm.retained_names, 0);
    assert_eq!(sm.retained_names, 0);

    // Sparse base-retiring eliminates ~2/3 of admitted lane entries on the 3-drive wide absent branch
    // (200 absent files + 10 absent subdirs seen by 1 inventory lane instead of 3, plus B retired on partial_no_b!).
    let expected_entry_savings = (200 + 10) * 2 + 10; // 430 fewer admitted entries!
    assert_eq!(
        dm.admitted_lane_entries - sm.admitted_lane_entries,
        expected_entry_savings
    );
}
