use diff_dirs_perf_fixture::layout::{
    self, Category, Difference, Limits, Relation, Scope, inventory,
};
use diff_dirs_perf_fixture::mutation::Operation;
use diff_dirs_perf_fixture::plan::EntryKind;
use diff_dirs_perf_fixture::spec::{ContentKind, MutationClass, OptionalPolicy};
use diff_dirs_perf_fixture::{FixtureSpec, Preset, generate, materialize, verify};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

fn scratch(label: &str) -> PathBuf {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("perf/fixture/tests/layout.rs").is_file())
        .unwrap();
    let root = std::env::var_os("DIFF_DIRS_FIXTURE_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| checkout.join(".test-agent/comparison-fixture/layout-tests"));
    fs::create_dir_all(&root).unwrap();
    let path = root.join(format!(
        "{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    path
}

#[test]
fn layout_real_capture_has_reflinks_cow_independent_bytes_sparse_and_stable_domains() {
    let scratch = scratch("fixture");
    let root = scratch.join("fixture");
    let mut spec = FixtureSpec::preset(Preset::Tiny, 1701, 4);
    spec.optional_policy = OptionalPolicy::AllowUnsupported;
    let plan = generate(spec).unwrap();
    let ready = match materialize(&plan, &root) {
        Ok(ready) => ready,
        Err(e) if e.to_string().contains("required reflink failed") => {
            eprintln!(
                "CAPABILITY SKIP: required reflinks unavailable: {e}; retained {}",
                scratch.display()
            );
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let capture = scratch.join("capture");
    let result = inventory::capture(&root, &capture, inventory::Options::default()).unwrap();
    let first = inventory::read_capture(&capture).unwrap();
    assert_eq!(
        first.coverage.io_failures, 0,
        "unexpected acquisition I/O failures: {:?}",
        first.files
    );
    assert_eq!(result.ready_identity, ready.identity().unwrap());
    assert_eq!(
        verify(&root).unwrap().identity().unwrap(),
        ready.identity().unwrap()
    );
    assert_eq!(
        fs::metadata(capture.join("layout.json")).unwrap().mode() & 0o777,
        0o444
    );
    assert_eq!(
        fs::metadata(capture.join("capture.json")).unwrap().mode() & 0o777,
        0o444
    );
    assert!(inventory::capture(&root, &capture, inventory::Options::default()).is_err());
    assert!(
        inventory::capture(
            &root,
            &root.join("refused-evidence"),
            inventory::Options::default()
        )
        .is_err()
    );
    assert!(!root.join("refused-evidence").exists());
    let old_coverage: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("oracle/layout-coverage.json")).unwrap())
            .unwrap();
    assert_eq!(old_coverage["status"], "not-assessed");
    let Some(probe) = first
        .files
        .values()
        .find_map(|e| e.observation().filter(|o| o.before.is_some()))
    else {
        eprintln!(
            "CAPABILITY SKIP: no Btrfs fd domain available; coverage {}",
            serde_json::to_string(&first.coverage).unwrap()
        );
        return;
    };
    assert!(probe.before.as_ref().unwrap().domain.unique_mount_id > 0);
    assert_eq!(probe.before, probe.after);
    assert!(probe.before.as_ref().unwrap().subvolume_id > 0);
    let mut supported_clean = 0;
    let mut exercised: BTreeMap<MutationClass, u64> = BTreeMap::new();
    let mut deferred: BTreeMap<MutationClass, u64> = BTreeMap::new();
    let paths: BTreeMap<_, _> = plan.entries.iter().map(|e| (e.path.as_str(), e)).collect();
    for row in &first.references {
        let Some(full) = &row.full else {
            continue;
        };
        if row.destination == "d0" && *full == Relation::Equal {
            supported_clean += 1;
        }
        for class in &row.mutation_classes {
            if !matches!(
                class,
                MutationClass::EqualIndependent
                    | MutationClass::CowEqual
                    | MutationClass::CowChanged
                    | MutationClass::HoleFill
                    | MutationClass::HolePunch
            ) {
                continue;
            }
            match full {
                Relation::Unsupported { .. } | Relation::Unresolved { .. } => {
                    *deferred.entry(*class).or_default() += 1;
                }
                Relation::Different { .. } => {
                    *exercised.entry(*class).or_default() += 1;
                    if matches!(
                        class,
                        MutationClass::EqualIndependent
                            | MutationClass::CowEqual
                            | MutationClass::HoleFill
                            | MutationClass::HolePunch
                    ) {
                        assert!(
                            diff_dirs_perf_fixture::oracle::exact_files(
                                &root.join("source").join(&row.path),
                                &root
                                    .join("destinations")
                                    .join(&row.destination)
                                    .join(&row.path)
                            )
                            .unwrap()
                        );
                    }
                    // Only claim an intact logical layout prefix where the actual
                    // planned CoW range starts after it and the source prefix is supported.
                    if matches!(class, MutationClass::CowEqual | MutationClass::CowChanged) {
                        let mutation = plan
                            .destinations
                            .iter()
                            .find(|d| d.id == row.destination)
                            .unwrap()
                            .mutations
                            .iter()
                            .find(|m| m.path == row.path)
                            .unwrap();
                        if let Operation::Cow { range, .. } = mutation.op
                            && range.offset >= 32768
                        {
                            assert!(matches!(
                                row.prefix_32k,
                                Some(Relation::PrefixMatch {
                                    full_follow_up_required: true,
                                    ..
                                })
                            ));
                        }
                    }
                }
                Relation::Equal => {
                    // Filesystems may optimize zero/equal writes: retain observed
                    // realization instead of requiring every intent to change a map.
                    eprintln!(
                        "REALIZATION: {} {:?} did not change the supported map",
                        row.path, class
                    );
                }
                Relation::PrefixMatch { .. } => {
                    panic!("full supported relation must not be prefix-only")
                }
            }
        }
    }
    assert!(
        supported_clean > 0,
        "no supported clean cohort: {:?}",
        first.coverage
    );
    for class in [
        MutationClass::EqualIndependent,
        MutationClass::CowEqual,
        MutationClass::CowChanged,
        MutationClass::HoleFill,
        MutationClass::HolePunch,
    ] {
        if exercised.get(&class).copied().unwrap_or(0) == 0 {
            eprintln!(
                "CAPABILITY/REALIZATION SKIP: no supported changed-layout {:?} cohort; unsupported/unresolved {}",
                class,
                deferred.get(&class).unwrap_or(&0)
            );
        }
    }
    let all_hole = plan
        .entries
        .iter()
        .find(|e| {
            e.size().is_some_and(|n| n > 0)
                && e.payload().is_some_and(|p| p.kind == ContentKind::AllHole)
        })
        .unwrap();
    let all_hole = first.files[&format!("source/{}", all_hole.path)]
        .observation()
        .unwrap();
    assert_eq!(
        layout::relation(all_hole, all_hole, Scope::Full),
        Relation::Equal
    );
    assert_eq!(all_hole.raw_extents(), 0);
    assert_eq!(all_hole.coverage_end, all_hole.size.unwrap());
    let second = inventory::inventory(&root, &ready, inventory::Options::default()).unwrap();
    let stability = inventory::stable(&first, &second).unwrap();
    assert!(stability.changed.is_empty(), "{stability:?}");
    assert!(!stability.stable_supported.is_empty());
    assert_eq!(
        stability.stable_supported.len() + stability.uncertified.len(),
        first.files.len()
    );
    if !stability.uncertified.is_empty() {
        assert!(!stability.complete_and_stable());
    }
    let limited = scratch.join("cli-limited");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_diff-dirs-perf-fixture"))
        .arg("layout-capture")
        .arg(&root)
        .arg("--output")
        .arg(&limited)
        .args(["--max-total-extents", "4"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let limited_inventory = inventory::read_capture(&limited).unwrap();
    assert!(limited_inventory.coverage.not_acquired > 0);
    assert!(limited_inventory.coverage.raw_extents <= 4);
    let failure = scratch.join("entry-budget-failure");
    assert!(
        inventory::capture(
            &root,
            &failure,
            inventory::Options {
                max_entries: 1,
                ..inventory::Options::default()
            }
        )
        .is_err()
    );
    assert!(failure.join("failure.json").is_file());
    assert!(!failure.join("capture.json").exists());
    // Actual prefix acquisition, bounded progress and page limits, using an
    // observed supported multi-extent CoW case rather than a copied normalizer.
    let candidate = first.files.iter().find_map(|(key, evidence)| {
        evidence
            .observation()
            .filter(|o| {
                o.raw_extents() > 1
                    && o.size.is_some_and(|n| n > 32768)
                    && layout::relation(o, o, Scope::Full) == Relation::Equal
            })
            .map(|o| (key, o))
    });
    if let Some((key, full)) = candidate {
        let prefix = layout::acquire(
            &root.join(key),
            Scope::Prefix { end: 16384 },
            Limits::default(),
        )
        .unwrap();
        assert_eq!(prefix.coverage_end, 16384);
        assert!(
            prefix
                .pages
                .iter()
                .all(|p| p.input_flags == layout::SYNC && p.start + p.length == 16384)
        );
        assert!(matches!(
            layout::relation(&prefix, full, Scope::Prefix { end: 16384 }),
            Relation::PrefixMatch { .. }
        ));
        assert!(matches!(
            layout::relation(&prefix, full, Scope::Full),
            Relation::Unresolved { .. }
        ));
        let bounded = layout::acquire(
            &root.join(key),
            Scope::Full,
            Limits {
                page_extents: 1,
                max_pages: 1,
                max_extents: 256,
            },
        )
        .unwrap();
        assert!(matches!(
            layout::relation(&bounded, full, Scope::Full),
            Relation::Unresolved {
                issue: layout::Issue {
                    reason: layout::Reason::PageLimit,
                    ..
                }
            }
        ));
        let paged = layout::acquire(
            &root.join(key),
            Scope::Full,
            Limits {
                page_extents: 1,
                ..Limits::default()
            },
        )
        .unwrap();
        assert!(paged.pages.len() > 1);
        assert_eq!(layout::relation(&paged, full, Scope::Full), Relation::Equal);
        assert!(
            paths
                .values()
                .any(|e| matches!(e.entry, EntryKind::File { .. }))
        );
    } else {
        eprintln!(
            "CAPABILITY SKIP: no supported multi-extent case for actual pagination limit test"
        );
    }
    eprintln!(
        "EXECUTED: Btrfs layout capture {}; supported clean {supported_clean}, class differences {exercised:?}, unsupported classes {deferred:?}, coverage {}",
        capture.display(),
        serde_json::to_string(&first.coverage).unwrap()
    );
}

#[test]
fn layout_real_error_causes_and_wrong_filesystem_are_not_equal_maps() {
    let scratch = scratch("errors");
    let error =
        layout::acquire(&scratch.join("absent"), Scope::Full, Limits::default()).unwrap_err();
    assert_eq!(error.source.raw_os_error(), Some(libc::ENOENT));
    assert_eq!(error.operation, "lstat admission");
    assert!(
        std::error::Error::source(&error)
            .unwrap()
            .downcast_ref::<std::io::Error>()
            .is_some()
    );
    std::os::unix::fs::symlink("absent", scratch.join("link")).unwrap();
    let link = layout::acquire(&scratch.join("link"), Scope::Full, Limits::default()).unwrap();
    assert!(matches!(
        link.terminal,
        Some(layout::Issue {
            reason: layout::Reason::NotRegular,
            ..
        })
    ));
    let tmpfs = tempfile::NamedTempFile::new_in("/tmp/opencode").unwrap();
    let observed = layout::acquire(tmpfs.path(), Scope::Full, Limits::default()).unwrap();
    if observed.filesystem_type != Some(0x9123683e) {
        assert!(matches!(
            observed.terminal,
            Some(layout::Issue {
                category: Category::Unsupported,
                reason: layout::Reason::Filesystem,
                ..
            })
        ));
        assert!(matches!(
            layout::relation(&observed, &observed, Scope::Full),
            Relation::Unsupported { .. }
        ));
    } else {
        eprintln!("CAPABILITY SKIP: /tmp/opencode is Btrfs, wrong-filesystem test not exercised");
    }
}

#[test]
fn layout_real_same_mounted_instance_cross_subvolume_domain_and_object_identity() {
    let scratch = scratch("subvolumes");
    for name in ["left", "right"] {
        let output = match std::process::Command::new("btrfs")
            .args(["subvolume", "create"])
            .arg(scratch.join(name))
            .output()
        {
            Ok(output) => output,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("CAPABILITY SKIP: btrfs CLI unavailable for owned subvolume setup");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        fs::write(scratch.join(format!("{name}.stdout")), &output.stdout).unwrap();
        fs::write(scratch.join(format!("{name}.stderr")), &output.stderr).unwrap();
        if !output.status.success() {
            eprintln!(
                "CAPABILITY SKIP: owned subvolume creation unavailable: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
    }
    let source = scratch.join("left/file");
    let target = scratch.join("right/file");
    let mut rng = diff_dirs_perf_fixture::rng::SplitMix64(71);
    let bytes: Vec<_> = (0..8192)
        .flat_map(|_| rng.next_u64().to_le_bytes())
        .collect();
    fs::write(&source, bytes).unwrap();
    fs::File::open(&source).unwrap().sync_all().unwrap();
    diff_dirs_perf_runner::fixture::clone_tree(&source, &target).unwrap();
    let a = layout::acquire(&source, Scope::Full, Limits::default()).unwrap();
    let b = layout::acquire(&target, Scope::Full, Limits::default()).unwrap();
    let (Some(ba), Some(bb)) = (&a.before, &b.before) else {
        eprintln!(
            "CAPABILITY SKIP: Btrfs domain acquisition unavailable: {:?} {:?}",
            a.terminal, b.terminal
        );
        return;
    };
    assert_eq!(ba.domain, bb.domain);
    assert_ne!(ba.subvolume_id, bb.subvolume_id);
    assert_ne!(ba.device, bb.device);
    match layout::relation(&a, &b, Scope::Full) {
        Relation::Equal => eprintln!(
            "EXECUTED: cross-subvolume same unique mount {} fsid {:?}, subvolumes {} / {}, devices {} / {}, inodes {} / {}",
            ba.domain.unique_mount_id,
            ba.domain.filesystem_id,
            ba.subvolume_id,
            bb.subvolume_id,
            ba.device,
            bb.device,
            ba.inode,
            bb.inode
        ),
        other => eprintln!(
            "CAPABILITY SKIP: cross-subvolume domain binding worked, linear map not supported: {other:?}"
        ),
    }
    // Same-length/mtime-preserved actual CoW rewrite has equal logical bytes but
    // the stable-start checker must see either a new stamp or mapping evidence.
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&target)
        .unwrap();
    let before = file.metadata().unwrap();
    let mut block = [0; 4096];
    file.read_exact_at(&mut block, 49152).unwrap();
    file.write_all_at(&block, 49152).unwrap();
    file.sync_all().unwrap();
    file.set_times(fs::FileTimes::new().set_modified(before.modified().unwrap()))
        .unwrap();
    let after = layout::acquire(&target, Scope::Full, Limits::default()).unwrap();
    let source_after = layout::acquire(&source, Scope::Full, Limits::default()).unwrap();
    assert_eq!(a.before, source_after.before);
    if matches!(layout::relation(&b, &b, Scope::Full), Relation::Equal)
        && matches!(
            layout::relation(&after, &after, Scope::Full),
            Relation::Equal
        )
    {
        assert!(matches!(
            layout::relation(&b, &after, Scope::Full),
            Relation::Different {
                difference: Difference::Address,
                ..
            }
        ));
        assert!(diff_dirs_perf_fixture::oracle::exact_files(&source, &target).unwrap());
    } else {
        eprintln!("CAPABILITY SKIP: partial-CoW cross-subvolume map unsupported after rewrite");
    }
}
