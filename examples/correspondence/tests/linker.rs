use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use diff_dirs_examples_correspondence::linker::{
    LayerSpec, LinkerOptions, OverlapVerdict, UniquenessClaim, census_layers,
    census_layers_with_filter, resolve_contested_round2,
};
use diff_dirs_tree_api::Kind;
use tempfile::tempdir;

fn write_bytes(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    let mut f = File::create(path).expect("create file");
    f.write_all(data).expect("write bytes");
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
fn sdk_compiler_sysroot_peer_union_and_immediate_shadow_conflict() {
    let sdk = tempdir().unwrap();
    let compiler = tempdir().unwrap();
    let sysroot = tempdir().unwrap();

    // Unique files across layers
    write_bytes(&sdk.path().join("bin/sdk-tool"), b"sdk-tool-bytes");
    write_bytes(&compiler.path().join("bin/cc"), b"cc-bytes");
    write_bytes(&sysroot.path().join("lib/libc.so"), b"libc-bytes");

    // Contested regular files
    write_bytes(&sdk.path().join("lib/libz.so"), b"zlib-same");
    write_bytes(&sysroot.path().join("lib/libz.so"), b"zlib-same");
    write_bytes(&compiler.path().join("lib/libstdc++.so"), b"gcc-14");
    write_bytes(&sysroot.path().join("lib/libstdc++.so"), b"gcc-13");

    // Leaf-vs-directory shadow conflict: `compiler` has regular file `include`, `sdk` has dir `include/sdk.h`
    write_bytes(&compiler.path().join("include"), b"not-a-dir");
    write_bytes(&sdk.path().join("include/sdk.h"), b"// hidden header");

    let layers = vec![
        LayerSpec::required("sdk", sdk.path()),
        LayerSpec::required("compiler", compiler.path()),
        LayerSpec::required("sysroot", sysroot.path()),
    ];

    // Default: stop immediately on shadow without descending into `sdk/include/`.
    let census = census_layers(&layers, LinkerOptions::default()).unwrap();

    // Verify TargetCensus touches ZERO donor listings/metadata and Round 1 reads ZERO file bytes!
    assert_eq!(census.metrics.donor_listings, 0);
    assert_eq!(census.metrics.donor_metadata_acquisitions, 0);
    assert_eq!(census.metrics.comparisons_evaluated, 0);
    assert_eq!(census.metrics.comparison_bytes, 0);
    assert!(census.all_required_layers_completed);
    assert!(census.has_complete_tree_uniqueness());

    // Shadow conflict detected immediately
    assert_eq!(census.shadow_conflicts.len(), 1);
    assert_eq!(census.shadow_conflicts[0].path, PathBuf::from("include"));
    assert_eq!(census.shadow_conflicts[0].dir_layers, vec!["sdk"]);
    assert_eq!(
        census.shadow_conflicts[0].non_dir_layers,
        vec![("compiler".to_owned(), Kind::File)]
    );
    assert!(
        census.single_owner("include/sdk.h").is_none(),
        "shadowed dir was not descended"
    );

    // Single-owner leaves
    assert_eq!(census.single_owner("bin/sdk-tool").unwrap().owner, "sdk");
    assert_eq!(
        census.single_owner("bin/sdk-tool").unwrap().uniqueness,
        UniquenessClaim::UniqueInTrees
    );
    assert_eq!(census.single_owner("bin/cc").unwrap().owner, "compiler");
    assert_eq!(census.single_owner("lib/libc.so").unwrap().owner, "sysroot");

    // Contested files
    assert_eq!(census.contested_files.len(), 2);

    // Optional: descending shadowed dir inventories the hidden header too
    let with_hidden = census_layers(
        &layers,
        LinkerOptions {
            descend_shadowed_dirs: true,
        },
    )
    .unwrap();
    assert_eq!(with_hidden.shadow_conflicts.len(), 1);
    assert_eq!(
        with_hidden.single_owner("include/sdk.h").unwrap().owner,
        "sdk"
    );
}

#[test]
fn astra_missing_member_completeness_distinction() {
    let layer_a = tempdir().unwrap();
    let layer_b = tempdir().unwrap();

    // Run 1: A claims `lib/z`, B lists `lib/` completely with NO `z`.
    write_bytes(&layer_a.path().join("lib/z"), b"from-a");
    fs::create_dir_all(layer_b.path().join("lib")).unwrap();

    let layers = vec![
        LayerSpec::required("A", layer_a.path()),
        LayerSpec::required("B", layer_b.path()),
    ];

    let run1 = census_layers(&layers, LinkerOptions::default()).unwrap();
    let leaf1 = run1
        .single_owner("lib/z")
        .expect("lib/z claimed by A in Run 1");
    assert_eq!(leaf1.owner, "A");
    assert_eq!(
        leaf1.uniqueness,
        UniquenessClaim::UniqueInTrees,
        "Run 1 supports 'unique in these trees'"
    );
    assert!(run1.has_complete_tree_uniqueness());

    // Run 2: B HAS `lib/z` on disk, but B's policy declines/prunes `lib/z` in `names()`.
    write_bytes(&layer_b.path().join("lib/z"), b"hidden-in-b");
    let run2 = census_layers_with_filter(&layers, LinkerOptions::default(), |layer, rel| {
        !(layer == "B" && rel == Path::new("lib/z"))
    })
    .unwrap();
    let leaf2 = run2
        .single_owner("lib/z")
        .expect("lib/z still appears as sparse row {A} in Run 2");
    assert_eq!(leaf2.owner, "A");
    assert_eq!(
        leaf2.uniqueness,
        UniquenessClaim::UniqueAmongExposedClaimsOnly,
        "Run 2 sparse row {{A}} supports ONLY 'unique among exposed claims', NOT 'unique in these trees'"
    );
    assert!(!run2.has_complete_tree_uniqueness());
    assert!(run2.metrics.total_pruned_names >= 1);

    // Run 2b: B declines `lib` at root -> descendants of `lib/` also downgrade to exposed-claims-only.
    let run2b = census_layers_with_filter(&layers, LinkerOptions::default(), |layer, rel| {
        !(layer == "B" && rel == Path::new("lib"))
    })
    .unwrap();
    let leaf2b = run2b.single_owner("lib/z").expect("lib/z exposed by A");
    assert_eq!(
        leaf2b.uniqueness,
        UniquenessClaim::UniqueAmongExposedClaimsOnly
    );
}

#[cfg(unix)]
#[test]
fn failed_required_layer_withholds_unique_in_trees() {
    let layer_a = tempdir().unwrap();
    let layer_b = tempdir().unwrap();

    write_bytes(&layer_a.path().join("lib/z"), b"from-a");
    fs::create_dir_all(layer_b.path().join("lib")).unwrap();
    let _guard = ChmodGuard::set(layer_b.path().join("lib"), 0o000, 0o700);

    // Required layer B fails -> MUST withhold `UniqueInTrees`!
    let required_layers = vec![
        LayerSpec::required("A", layer_a.path()),
        LayerSpec::required("B", layer_b.path()),
    ];
    let run_req = census_layers(&required_layers, LinkerOptions::default()).unwrap();
    assert!(!run_req.all_required_layers_completed);
    assert_eq!(run_req.failed_layers.len(), 1);
    assert_eq!(run_req.failed_layers[0].layer, "B");
    assert!(run_req.failed_layers[0].required);
    let leaf_req = run_req
        .single_owner("lib/z")
        .expect("A's claim still observed");
    assert_eq!(
        leaf_req.uniqueness,
        UniquenessClaim::UniqueAmongExposedClaimsOnly
    );
    assert!(!run_req.has_complete_tree_uniqueness());

    // Optional layer B fails -> recorded in `failed_layers`, does not withhold required-layer claim.
    let optional_layers = vec![
        LayerSpec::required("A", layer_a.path()),
        LayerSpec::optional("B", layer_b.path()),
    ];
    let run_opt = census_layers(&optional_layers, LinkerOptions::default()).unwrap();
    assert!(run_opt.all_required_layers_completed);
    assert_eq!(run_opt.failed_layers.len(), 1);
    assert!(!run_opt.failed_layers[0].required);
    assert_eq!(
        run_opt.single_owner("lib/z").unwrap().uniqueness,
        UniquenessClaim::UniqueInTrees
    );
}

#[test]
fn contested_only_round2_never_opens_single_owner_leaves() {
    let sdk = tempdir().unwrap();
    let compiler = tempdir().unwrap();
    let sysroot = tempdir().unwrap();

    // 50 large single-owner files (4 KiB each = 200 KiB total) that MUST NEVER be opened!
    let big_payload = vec![b'U'; 4096];
    for i in 0..20 {
        write_bytes(
            &sdk.path().join(format!("share/sdk_unique_{i:02}.dat")),
            &big_payload,
        );
    }
    for i in 0..15 {
        write_bytes(
            &compiler.path().join(format!("share/cc_unique_{i:02}.dat")),
            &big_payload,
        );
    }
    for i in 0..15 {
        write_bytes(
            &sysroot.path().join(format!("share/sys_unique_{i:02}.dat")),
            &big_payload,
        );
    }

    // Contested 1 (2-way byte-identical): lib/libz.so (20B) across sdk & sysroot
    write_bytes(&sdk.path().join("lib/libz.so"), b"0123456789abcdefghij");
    write_bytes(&sysroot.path().join("lib/libz.so"), b"0123456789abcdefghij");

    // Contested 2 (2-way same-length content collision): lib/libstdc++.so (10B) across compiler & sysroot
    write_bytes(&compiler.path().join("lib/libstdc++.so"), b"GCC14_LIBS");
    write_bytes(&sysroot.path().join("lib/libstdc++.so"), b"GCC13_LIBS");

    // Contested 3 (3-way partial match): share/license.txt (12B) where sdk == compiler != sysroot
    write_bytes(&sdk.path().join("share/license.txt"), b"APACHE-2.0!!");
    write_bytes(&compiler.path().join("share/license.txt"), b"APACHE-2.0!!");
    write_bytes(&sysroot.path().join("share/license.txt"), b"MIT-LICENSE!");

    let layers = vec![
        LayerSpec::required("sdk", sdk.path()),
        LayerSpec::required("compiler", compiler.path()),
        LayerSpec::required("sysroot", sysroot.path()),
    ];

    let census = census_layers(&layers, LinkerOptions::default()).unwrap();
    assert_eq!(census.single_owner_leaves.len(), 50);
    assert_eq!(census.contested_files.len(), 3);
    assert_eq!(
        census.metrics.comparisons_evaluated, 0,
        "Round 1 must read 0 bytes"
    );
    assert_eq!(census.metrics.comparison_bytes, 0);

    let r2 = resolve_contested_round2(&census, &layers).unwrap();
    assert_eq!(
        r2.donor_listings, 0,
        "Round 2 DeclaredExact must perform 0 donor listings"
    );
    assert_eq!(
        r2.target_listings, 0,
        "Round 2 DeclaredExact must perform 0 target listings"
    );
    // Pairs: (sdk, sysroot) checks libz.so & license.txt (2 comparisons),
    //        (compiler, sysroot) checks libstdc++.so (1 comparison),
    //        (sdk, compiler) checks license.txt (1 comparison) => 4 comparisons total!
    assert_eq!(r2.pairs_walked, 3);
    assert_eq!(r2.comparisons_evaluated, 4);
    // Logical comparison bytes: 2*20 + 2*10 + 2*12 + 2*12 = 40 + 20 + 24 + 24 = 108 bytes
    // (compared to >200,000 bytes in single-owner files never touched!).
    assert_eq!(r2.comparison_bytes, 108);

    assert_eq!(
        r2.verdicts[Path::new("lib/libz.so")],
        OverlapVerdict::ByteIdentical {
            reference_layer: "sdk".to_owned(),
            matching_layers: vec!["sysroot".to_owned()],
        }
    );
    assert_eq!(
        r2.verdicts[Path::new("lib/libstdc++.so")],
        OverlapVerdict::ContentCollision {
            reference_layer: "compiler".to_owned(),
            identical_to_reference: vec![],
            differing_from_reference: vec!["sysroot".to_owned()],
        }
    );
    assert_eq!(
        r2.verdicts[Path::new("share/license.txt")],
        OverlapVerdict::ContentCollision {
            reference_layer: "sdk".to_owned(),
            identical_to_reference: vec!["compiler".to_owned()],
            differing_from_reference: vec!["sysroot".to_owned()],
        }
    );
}

#[test]
fn twenty_tree_disjoint_vs_identical_row_cursor_probe_ratio() {
    // Astra's measurement question (post-013-fronts-response0.gpt63a.md:148-150):
    // measure head probes per emitted member on 20 disjoint vs 20 identical trees!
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
    assert_eq!(disjoint.single_owner_leaves.len(), 200);
    assert!(disjoint.contested_files.is_empty());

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
    assert!(identical.single_owner_leaves.is_empty());
    assert_eq!(identical.contested_files.len(), 10);

    // With Wave 5's sparse integer-slot-ID `correspondences_with` + reused `CorrespondenceScratch`:
    // - 20 identical trees stay at ~1.00 slot probe per emitted member (Aligned fast path).
    // - 20 disjoint trees drop dramatically below Wave 2's linear 9.64 probes/member (~2.4 probes/member).
    let identical_ratio =
        identical.metrics.slot_probes as f64 / identical.metrics.emitted_row_members as f64;
    let disjoint_ratio =
        disjoint.metrics.slot_probes as f64 / disjoint.metrics.emitted_row_members as f64;
    assert!(
        identical_ratio <= 1.05,
        "expected ~1.00 slot probes/member on 20 identical trees, got {identical_ratio:.2}"
    );
    assert!(
        disjoint_ratio <= 3.0,
        "expected sparse slot-cursor probes/member <= 3.0 on 20 disjoint trees (down from 9.64 linear), got {disjoint_ratio:.2}"
    );
}
