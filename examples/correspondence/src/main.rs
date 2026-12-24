//! Runnable demonstration of *Pick Two* and *Directory Linker* on `diff-dirs` `0.13.0` RFC2 seams.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use diff_dirs_examples_correspondence::linker::{
    LayerSpec, LinkerOptions, census_layers, census_layers_with_filter, resolve_contested_round2,
};
use diff_dirs_examples_correspondence::pick_two::{
    DriveSpec, PricingRule, Save, TieBreak, survey_dense, survey_dense_with_withhold, survey_sparse,
};
use diff_dirs_transfer_sync::{CopyPolicy, seed_leaves};
use diff_dirs_tree_api::NoCheck;
use tempfile::tempdir;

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

fn main() {
    println!("=== Program 1: Pick Two (6-file master + 3 drives) ===");
    let master_dir = tempdir().expect("master tempdir");
    let drive_a = tempdir().expect("drive A tempdir");
    let drive_b = tempdir().expect("drive B tempdir");
    let drive_c = tempdir().expect("drive C tempdir");
    let spool_dir = tempdir().expect("spool tempdir");

    // Master S
    write_bytes(&master_dir.path().join("north/day"), b"12345678"); // 8B
    write_bytes(&master_dir.path().join("north/night"), b"abcdef"); // 6B
    write_bytes(&master_dir.path().join("south/day"), b"1234567"); // 7B
    write_bytes(&master_dir.path().join("south/night"), b"12345"); // 5B
    write_bytes(&master_dir.path().join("common/legend"), b"OK"); // 2B
    write_bytes(&master_dir.path().join("common/calibration"), b"X"); // 1B
    fs::create_dir_all(master_dir.path().join("common/empty")).expect("empty subdir");
    let night_mtime = fs::metadata(master_dir.path().join("north/night"))
        .unwrap()
        .modified()
        .unwrap();

    // Drive A: north/day (good), north/night (same len + mtime, WRONG bytes), south/day (good), common/legend (good), extra file
    write_bytes(&drive_a.path().join("north/day"), b"12345678");
    write_same_mtime(&drive_a.path().join("north/night"), b"WRONG!", night_mtime);
    write_bytes(&drive_a.path().join("south/day"), b"1234567");
    write_bytes(&drive_a.path().join("common/legend"), b"OK");
    write_bytes(&drive_a.path().join("north/extra_on_a"), b"ignored");

    // Drive B: north/day (good), north/night (good), lacks south/ entirely, common/legend (good)
    write_bytes(&drive_b.path().join("north/day"), b"12345678");
    write_bytes(&drive_b.path().join("north/night"), b"abcdef");
    write_bytes(&drive_b.path().join("common/legend"), b"OK");

    // Drive C: blocking directory at north/day, north/night (good), south/night (good), common/legend (good)
    fs::create_dir_all(drive_c.path().join("north/day")).expect("blocking dir on C");
    write_bytes(&drive_c.path().join("north/night"), b"abcdef");
    write_bytes(&drive_c.path().join("south/night"), b"12345");
    write_bytes(&drive_c.path().join("common/legend"), b"OK");

    let drives = vec![
        DriveSpec::new("A", drive_a.path()),
        DriveSpec::new("B", drive_b.path()),
        DriveSpec::new("C", drive_c.path()),
    ];
    let spool_path = spool_dir.path().join("witnesses.tsv");
    let survey = survey_dense(master_dir.path(), &drives, Save::Witnesses(&spool_path))
        .expect("dense survey");

    for (subset, free_bounds) in survey.all_nonempty_quotes(PricingRule::FreeMixing).unwrap() {
        let one_base = survey
            .quote(
                &subset.iter().map(String::as_str).collect::<Vec<_>>(),
                PricingRule::OneBasePerProject,
            )
            .unwrap();
        println!(
            "  subset {:15} | free_mixing = {:2}B ({} files) | one_base_per_project = {:2}B ({} files)",
            subset.join("+"),
            free_bounds.upper.bytes,
            free_bounds.upper.files,
            one_base.bytes,
            one_base.files,
        );
    }

    // Decisive-unknown Round 1 -> Round 2 while drives are still attached
    let mut r1 = survey_dense_with_withhold(
        master_dir.path(),
        &drives,
        Save::QuoteOnly,
        |drive_id, rel| drive_id == "A" && rel == Path::new("north/night"),
    )
    .expect("Round 1 withheld survey");
    let lex_decision = r1.choose(2, PricingRule::OneBasePerProject).unwrap();
    let pref_c_before = r1
        .choose_with_tie_break(
            2,
            PricingRule::OneBasePerProject,
            &TieBreak::PreferDrive("C".to_owned()),
        )
        .unwrap();
    println!(
        "  Round 1 (withhold A:north/night): lex settled={} chosen={:?} decisive={}; prefer-C settled={} decisive={}",
        lex_decision.settled,
        lex_decision.chosen_drives,
        lex_decision.decisive_unknowns.len(),
        pref_c_before.settled,
        pref_c_before.decisive_unknowns.len(),
    );
    let r2_report = r1
        .resolve_decisive_round2(
            master_dir.path(),
            &drives,
            &pref_c_before.decisive_unknowns,
            None,
        )
        .expect("Round 2 resolution");
    let pref_c_after = r1
        .choose_with_tie_break(
            2,
            PricingRule::OneBasePerProject,
            &TieBreak::PreferDrive("C".to_owned()),
        )
        .unwrap();
    println!(
        "  Round 2 (Focused Manifest): donor_listings={} target_listings={} comparisons={} bytes={} -> prefer-C settled={} chosen={:?}",
        r2_report.donor_listings,
        r2_report.target_listings,
        r2_report.comparisons_evaluated,
        r2_report.comparison_bytes,
        pref_c_after.settled,
        pref_c_after.chosen_drives,
    );

    // Unplug all candidate drives BEFORE choosing and materializing supplements!
    drop(drive_a);
    drop(drive_b);
    drop(drive_c);

    let free_trip = survey.choose(2, PricingRule::FreeMixing).unwrap();
    let base_trip = survey.choose(2, PricingRule::OneBasePerProject).unwrap();
    let free_paths = survey.supplement(&free_trip, &spool_path).unwrap();
    let base_paths = survey.supplement(&base_trip, &spool_path).unwrap();

    let free_patch = tempdir().unwrap();
    let base_patch = tempdir().unwrap();
    seed_leaves(
        master_dir.path(),
        free_patch.path(),
        &free_paths,
        CopyPolicy::Copy,
        NoCheck,
    )
    .unwrap();
    seed_leaves(
        master_dir.path(),
        base_patch.path(),
        &base_paths,
        CopyPolicy::Copy,
        NoCheck,
    )
    .unwrap();
    println!(
        "  Post-unplug FreeMixing winner: {:?} -> supplement {:?}",
        free_trip.chosen_drives, free_paths
    );
    println!(
        "  Post-unplug OneBasePerProject winner: {:?} -> supplement {:?}",
        base_trip.chosen_drives, base_paths
    );

    // Wide absent branch: dense vs sparse
    let wide_master = tempdir().unwrap();
    let wa = tempdir().unwrap();
    let wb = tempdir().unwrap();
    let wc = tempdir().unwrap();
    write_bytes(&wide_master.path().join("shared/keep"), b"keep");
    write_bytes(&wa.path().join("shared/keep"), b"keep");
    write_bytes(&wb.path().join("shared/keep"), b"keep");
    write_bytes(&wc.path().join("shared/keep"), b"keep");
    for d in 0..10 {
        for f in 0..20 {
            write_bytes(
                &wide_master
                    .path()
                    .join(format!("absent_wide/sub_{d:02}/file_{f:02}")),
                b"0123456789",
            );
        }
    }
    let w_drives = vec![
        DriveSpec::new("A", wa.path()),
        DriveSpec::new("B", wb.path()),
        DriveSpec::new("C", wc.path()),
    ];
    let dense_wide = survey_dense(wide_master.path(), &w_drives, Save::QuoteOnly).unwrap();
    let sparse_wide = survey_sparse(wide_master.path(), &w_drives, Save::QuoteOnly).unwrap();
    println!(
        "  Wide absent (200 absent files / 10 subdirs): dense admitted_entries={} groups={} donor_listings={} target_listings={} comparisons={} bytes={} retained={} | sparse admitted_entries={} groups={} donor_listings={} target_listings={} comparisons={} bytes={} retained={}",
        dense_wide.metrics().admitted_lane_entries,
        dense_wide.metrics().groups_presented,
        dense_wide.metrics().donor_listings,
        dense_wide.metrics().target_listings,
        dense_wide.metrics().comparisons_evaluated,
        dense_wide.metrics().comparison_bytes,
        dense_wide.metrics().retained_names,
        sparse_wide.metrics().admitted_lane_entries,
        sparse_wide.metrics().groups_presented,
        sparse_wide.metrics().donor_listings,
        sparse_wide.metrics().target_listings,
        sparse_wide.metrics().comparisons_evaluated,
        sparse_wide.metrics().comparison_bytes,
        sparse_wide.metrics().retained_names,
    );
    println!(
        "  Pick Two 6-file full survey: donor_listings={} target_listings={} comparisons={} bytes={} admitted_entries={} spooled_rows={}",
        survey.metrics().donor_listings,
        survey.metrics().target_listings,
        survey.metrics().comparisons_evaluated,
        survey.metrics().comparison_bytes,
        survey.metrics().admitted_lane_entries,
        survey.metrics().spooled_witness_rows,
    );

    println!("\n=== Program 2: Directory Linker (SDK + compiler + sysroot) ===");
    let sdk = tempdir().unwrap();
    let compiler = tempdir().unwrap();
    let sysroot = tempdir().unwrap();

    // Unique files (never opened in Round 1 or Round 2)
    write_bytes(&sdk.path().join("bin/sdk-tool"), b"sdk-only-binary-payload");
    write_bytes(&compiler.path().join("bin/cc"), b"compiler-binary-payload");
    write_bytes(&sysroot.path().join("lib/libc.so"), b"sysroot-libc-payload");
    // Byte-identical overlap across SDK & sysroot
    write_bytes(&sdk.path().join("lib/libz.so"), b"zlib-1.3.1-exact-bytes");
    write_bytes(
        &sysroot.path().join("lib/libz.so"),
        b"zlib-1.3.1-exact-bytes",
    );
    // True content collision across compiler & sysroot
    write_bytes(&compiler.path().join("lib/libstdc++.so"), b"gcc-14-runtime");
    write_bytes(&sysroot.path().join("lib/libstdc++.so"), b"gcc-13-runtime");
    // Leaf vs directory shadow conflict: compiler has file `include`, SDK has dir `include/sdk.h`
    write_bytes(&compiler.path().join("include"), b"shadowing-file");
    write_bytes(&sdk.path().join("include/sdk.h"), b"// header");

    let layers = vec![
        LayerSpec::required("sdk", sdk.path()),
        LayerSpec::required("compiler", compiler.path()),
        LayerSpec::required("sysroot", sysroot.path()),
    ];
    let census = census_layers(&layers, LinkerOptions::default()).unwrap();
    let r2_linker = resolve_contested_round2(&census, &layers).unwrap();
    println!(
        "  Round 1 (TargetCensus): donor_listings={} target_listings={} comparisons={} bytes={} single_owners={} shadows={} contested_files={}",
        census.metrics.donor_listings,
        census.metrics.target_listings,
        census.metrics.comparisons_evaluated,
        census.metrics.comparison_bytes,
        census.single_owner_leaves.len(),
        census.shadow_conflicts.len(),
        census.contested_files.len(),
    );
    println!(
        "  Round 2 (Contested Focused Manifest): pairs={} donor_listings={} target_listings={} comparisons={} bytes={} verdicts={:?}",
        r2_linker.pairs_walked,
        r2_linker.donor_listings,
        r2_linker.target_listings,
        r2_linker.comparisons_evaluated,
        r2_linker.comparison_bytes,
        r2_linker.verdicts,
    );

    // Astra's missing-member completeness contrast
    let la = tempdir().unwrap();
    let lb = tempdir().unwrap();
    write_bytes(&la.path().join("lib/z"), b"only-a");
    fs::create_dir_all(lb.path().join("lib")).unwrap();
    let pair_layers = vec![
        LayerSpec::required("A", la.path()),
        LayerSpec::required("B", lb.path()),
    ];
    let run1 = census_layers(&pair_layers, LinkerOptions::default()).unwrap();
    write_bytes(&lb.path().join("lib/z"), b"hidden-in-b");
    let run2 = census_layers_with_filter(&pair_layers, LinkerOptions::default(), |layer, rel| {
        !(layer == "B" && rel == Path::new("lib/z"))
    })
    .unwrap();
    println!(
        "  Missing-member test: Run 1 (B truly absent) -> {:?} | Run 2 (B declined lib/z) -> {:?}",
        run1.single_owner("lib/z").unwrap().uniqueness,
        run2.single_owner("lib/z").unwrap().uniqueness,
    );

    // 20-tree disjoint vs identical row-cursor probe ratio
    let disjoint_dirs: Vec<_> = (0..20).map(|_| tempdir().unwrap()).collect();
    for (i, d) in disjoint_dirs.iter().enumerate() {
        for f in 0..10 {
            write_bytes(&d.path().join(format!("pkg/l{i:02}_f{f:02}")), b"x");
        }
    }
    let disjoint_layers: Vec<LayerSpec> = disjoint_dirs
        .iter()
        .enumerate()
        .map(|(i, d)| LayerSpec::required(format!("L{i:02}"), d.path()))
        .collect();
    let disjoint = census_layers(&disjoint_layers, LinkerOptions::default()).unwrap();

    let identical_dirs: Vec<_> = (0..20).map(|_| tempdir().unwrap()).collect();
    for d in &identical_dirs {
        for f in 0..10 {
            write_bytes(&d.path().join(format!("pkg/shared_{f:02}")), b"x");
        }
    }
    let identical_layers: Vec<LayerSpec> = identical_dirs
        .iter()
        .enumerate()
        .map(|(i, d)| LayerSpec::required(format!("I{i:02}"), d.path()))
        .collect();
    let identical = census_layers(&identical_layers, LinkerOptions::default()).unwrap();
    println!(
        "  20-tree correspondences_with probes: disjoint rows={} members={} slot_probes={} ({:.2} probes/member) | identical rows={} members={} slot_probes={} ({:.2} probes/member)",
        disjoint.metrics.rows_visited,
        disjoint.metrics.emitted_row_members,
        disjoint.metrics.slot_probes,
        disjoint.metrics.slot_probes as f64 / disjoint.metrics.emitted_row_members as f64,
        identical.metrics.rows_visited,
        identical.metrics.emitted_row_members,
        identical.metrics.slot_probes,
        identical.metrics.slot_probes as f64 / identical.metrics.emitted_row_members as f64,
    );
}
