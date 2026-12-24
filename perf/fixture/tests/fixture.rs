use diff_dirs_perf_fixture::mutation::Operation;
use diff_dirs_perf_fixture::oracle;
use diff_dirs_perf_fixture::plan::{EntryKind, depth};
use diff_dirs_perf_fixture::rng::{SplitMix64, derive};
use diff_dirs_perf_fixture::spec::{MutationClass, OptionalPolicy, Quotas};
use diff_dirs_perf_fixture::{FixtureSpec, Preset, generate, materialize, verify};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::PathBuf;

#[test]
fn specified_rng_vectors_and_domain_framing() {
    let mut rng = SplitMix64(0);
    assert_eq!(
        (0..5).map(|_| rng.next_u64()).collect::<Vec<_>>(),
        [
            0xe220a8397b1dcdaf,
            0x6e789e6aa1b965f4,
            0x06c45d188009454f,
            0xf88bb8a8724c81ec,
            0x1b39896a51a8749b,
        ]
    );
    assert_ne!(derive(1701, &["a", "bc"]), derive(1701, &["ab", "c"]));
    assert_ne!(derive(1701, &["sizes"]), derive(1701, &["shape"]));
    assert_eq!(derive(1701, &["destination", "d1"]), 0xeb234d4a938a361d);
    let mut rng = SplitMix64(1);
    for end in [1, 3, 17, u64::MAX] {
        for _ in 0..100 {
            assert!(rng.below(end) < end);
        }
    }
}

#[test]
fn canonical_seed_replay_stream_independence_and_exact_depth() {
    let a = generate(FixtureSpec::preset(Preset::Tiny, 1701, 4)).unwrap();
    assert_eq!(
        a.identity().unwrap(),
        "d6db4828f8dd0733e4a936413eb9b2feae764a3b46705339bd90132c8963816e"
    );
    let b = generate(FixtureSpec::preset(Preset::Tiny, 1701, 8)).unwrap();
    assert_eq!(a.entries, b.entries);
    assert_eq!(a.destinations, b.destinations[..4]);
    assert_eq!(a, generate(a.spec.clone()).unwrap());
    assert_eq!(a.bytes().unwrap().last(), Some(&b'\n'));
    assert_eq!(a.totals.files, 96);
    assert_eq!(a.totals.directories, 25);
    assert_eq!(a.totals.links, 4);
    assert_eq!(a.totals.max_depth, 6);
    assert!(a.entries.iter().any(|e| depth(&e.path) == 6));
    assert_ne!(
        a.entries,
        generate(FixtureSpec::preset(Preset::Tiny, 1702, 4))
            .unwrap()
            .entries
    );
    for d in &a.destinations {
        assert_eq!(d.mutations.len() as u64, d.quotas.requested);
        let paths: BTreeSet<_> = d.mutations.iter().map(|m| &m.path).collect();
        assert_eq!(paths.len(), d.mutations.len());
        for m in &d.mutations {
            match m.class {
                MutationClass::BytesEarly => assert!(matches!(
                    m.op,
                    Operation::Xor {
                        offset: 0..16384,
                        mask: 1..=255
                    }
                )),
                MutationClass::BytesBetweenPrefixes => assert!(matches!(
                    m.op,
                    Operation::Xor {
                        offset: 16384..32768,
                        mask: 1..=255
                    }
                )),
                MutationClass::BytesLate => assert!(matches!(
                    m.op,
                    Operation::Xor {
                        offset: 32769..,
                        mask: 1..=255
                    }
                )),
                _ => {}
            }
        }
    }
}

#[test]
fn presets_are_substantial_valid_and_budgeted() {
    for (preset, files, dirs, links, deepest) in [
        (Preset::Mixed, 20_000, 2_000, 200, 12),
        (Preset::DeepWide, 100_000, 8_000, 1_000, 32),
    ] {
        let plan = generate(FixtureSpec::preset(preset, 1701, 4)).unwrap();
        assert_eq!(
            (
                plan.totals.files,
                plan.totals.directories,
                plan.totals.links,
                plan.totals.max_depth
            ),
            (files, dirs + 1, links, deepest)
        );
        assert!(plan.totals.logical_bytes > 128 << 20);
        assert!(plan.totals.logical_bytes <= plan.spec.budgets.source_logical_bytes);
        assert!(plan.totals.written_bytes <= plan.spec.budgets.source_written_bytes);
        assert!(
            plan.entries
                .iter()
                .filter(|e| matches!(e.entry, EntryKind::Directory) && depth(&e.path) > 3)
                .count()
                > 20
        );
        assert_eq!(plan.destinations[1].quotas.requested, files * 10 / 10000);
        assert_eq!(plan.destinations[3].quotas.requested, files * 4000 / 10000);
    }
}

#[test]
fn rejects_impossible_quotas_collisions_budgets_and_unsafe_replays() {
    let base = FixtureSpec::preset(Preset::Tiny, 1701, 4);
    let mut spec = base.clone();
    spec.shape.directories = 2;
    assert!(generate(spec).is_err());
    let mut spec = base.clone();
    spec.shape.directory_fanout = 1;
    assert!(generate(spec).is_err());
    let mut spec = base.clone();
    spec.budgets.source_logical_bytes = 1;
    assert!(generate(spec).unwrap_err().to_string().contains("planned"));
    let mut spec = base.clone();
    spec.budgets.mutation_write_bytes = 1;
    assert!(generate(spec).is_err());
    let mut spec = base.clone();
    spec.destinations[0].quotas = Quotas::Exact {
        counts: [(MutationClass::BytesLate, 97)].into(),
    };
    assert!(
        generate(spec)
            .unwrap_err()
            .to_string()
            .contains("quota shortage")
    );
    let mut plan = generate(base.clone()).unwrap();
    plan.destinations[1].mutations[1].path = plan.destinations[1].mutations[0].path.clone();
    assert!(plan.validate().is_err());
    let mut plan = generate(base.clone()).unwrap();
    plan.entries[1].path = "../escaped".into();
    assert!(plan.validate().is_err());
    let mut plan = generate(base.clone()).unwrap();
    plan.destinations[1].mutations[0].id = "../../escaped".into();
    assert!(plan.validate().is_err());
    let mut plan = generate(base).unwrap();
    plan.generator = "future".into();
    assert!(plan.validate().is_err());
}

#[test]
fn payload_seeks_match_streaming_including_non_aligned_headers() {
    let mut spec = FixtureSpec::preset(Preset::Tiny, 1701, 1);
    spec.common_header_bytes = 32771;
    let plan = generate(spec).unwrap();
    for entry in &plan.entries {
        if let EntryKind::File { size, payload } = &entry.entry {
            let mut all = vec![0; *size as usize];
            payload.render(0, &mut all);
            for (offset, count) in [(0, 17), (1, 4097), (4095, 4097), (16381, 101), (32763, 99)] {
                let end = (offset + count).min(all.len());
                if offset >= end {
                    continue;
                }
                let mut range = vec![0; end - offset];
                payload.render(offset as u64, &mut range);
                assert_eq!(range, all[offset..end], "{}", entry.id);
            }
        }
    }
}

#[test]
fn explicit_profiles_seed_overrides_flooring_and_subtrees() {
    let base = generate(FixtureSpec::preset(Preset::Tiny, 1701, 4)).unwrap();
    let mut spec = base.spec.clone();
    spec.destinations[1].seed = Some(42);
    let changed = generate(spec).unwrap();
    assert_eq!(base.entries, changed.entries);
    assert_ne!(
        base.destinations[1].mutations,
        changed.destinations[1].mutations
    );
    assert_eq!(base.destinations[2], changed.destinations[2]);
    let mut spec = base.spec.clone();
    spec.destinations[0].quotas = Quotas::Rate {
        basis_points: 10,
        weights: [(MutationClass::BytesLate, 1)].into(),
    };
    let zero = generate(spec).unwrap();
    assert_eq!(zero.destinations[0].quotas.numerator, 960);
    assert_eq!(zero.destinations[0].quotas.denominator, 10000);
    assert_eq!(zero.destinations[0].quotas.requested, 0);
    assert!(zero.destinations[0].mutations.is_empty());
    let mut spec = FixtureSpec::preset(Preset::Tiny, 1701, 1);
    spec.destinations[0].structural_subtrees = true;
    spec.destinations[0].quotas = Quotas::Exact {
        counts: [(MutationClass::Remove, 1), (MutationClass::Rename, 1)].into(),
    };
    let subtree = generate(spec).unwrap();
    assert!(
        subtree.destinations[0]
            .mutations
            .iter()
            .any(|m| m.affected_entries > 1)
    );
    let expected =
        oracle::expected_entries(&subtree.entries, &subtree.destinations[0], &BTreeSet::new())
            .unwrap();
    assert!(expected.len() < subtree.entries.len());
    let mut spec = FixtureSpec::preset(Preset::Tiny, 1701, 1);
    spec.shape.name_min = 20;
    spec.shape.name_max = 20;
    spec.destinations[0].quotas = Quotas::Exact {
        counts: [(MutationClass::Add, 40)].into(),
    };
    let many_adds = generate(spec).unwrap();
    assert_eq!(many_adds.destinations[0].mutations.len(), 40);
    assert!(
        many_adds.destinations[0].mutations.iter().all(|m| m
            .path
            .rsplit('/')
            .next()
            .unwrap()
            .len()
            == 20)
    );
}

#[test]
fn canonical_replay_rejects_mtime_overflow_without_panicking() {
    let mut spec = FixtureSpec::preset(Preset::Tiny, 1701, 1);
    spec.destinations[0].quotas = Quotas::Exact {
        counts: [(MutationClass::MtimeOnly, 1)].into(),
    };
    let plan = generate(spec).unwrap();
    let mutated_path = plan.destinations[0].mutations[0].path.clone();
    let delta = plan.spec.metadata.mtime_delta_seconds;
    let scratch = tempfile::tempdir_in("/tmp/opencode").unwrap();
    let replay_path = scratch.path().join("plan.json");
    fs::write(&replay_path, plan.bytes().unwrap()).unwrap();
    assert_eq!(
        diff_dirs_perf_fixture::Plan::read(&replay_path).unwrap(),
        plan
    );

    for source_seconds in [i64::MAX, i64::MAX - 1] {
        let mut replay = plan.clone();
        replay
            .entries
            .iter_mut()
            .find(|e| e.path == mutated_path)
            .unwrap()
            .mtime_seconds = source_seconds;
        // The malformed input explicitly requests the wrapped result. Replay must
        // reject the arithmetic, not panic in debug or accept wrapping in release.
        replay.destinations[0].mutations[0].op = Operation::Mtime {
            seconds: source_seconds.wrapping_add(delta),
        };
        fs::write(&replay_path, replay.bytes().unwrap()).unwrap();
        let error = std::panic::catch_unwind(|| diff_dirs_perf_fixture::Plan::read(&replay_path))
            .expect("canonical replay must return a validation error, not unwind")
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid mtime-only timestamp"),
            "{error}"
        );
        // The public destination planner has the neighboring addition too; unlike
        // generate(), callers can supply entries not derived from the bounded epoch.
        let error = diff_dirs_perf_fixture::mutation::plan_destination(
            &replay.spec,
            &replay.entries,
            &replay.spec.destinations[0],
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("invalid mtime-only timestamp"),
            "{error}"
        );
    }

    // Keep the existing replay schema: a representable result need not use the
    // generator's bounded epoch. This is a pure read/validation test, not an OS
    // timestamp representability claim or a physical fixture materialization.
    let mut boundary = plan;
    boundary
        .entries
        .iter_mut()
        .find(|e| e.path == mutated_path)
        .unwrap()
        .mtime_seconds = i64::MAX - delta;
    boundary.destinations[0].mutations[0].op = Operation::Mtime { seconds: i64::MAX };
    fs::write(&replay_path, boundary.bytes().unwrap()).unwrap();
    assert_eq!(
        diff_dirs_perf_fixture::Plan::read(&replay_path).unwrap(),
        boundary
    );
}

#[test]
fn cli_spec_plan_canonical_replay_and_plan_only_are_not_ready() {
    let scratch = tempfile::tempdir_in("/tmp/opencode").unwrap();
    let run = |args: &[&std::ffi::OsStr]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_diff-dirs-perf-fixture"))
            .args(args)
            .output()
            .unwrap()
    };
    let spec = scratch.path().join("spec.json");
    assert!(
        run(&["spec".as_ref(), "--output".as_ref(), spec.as_os_str()])
            .status
            .success()
    );
    let plan_path = scratch.path().join("plan.json");
    assert!(
        run(&[
            "plan".as_ref(),
            "--spec".as_ref(),
            spec.as_os_str(),
            "--output".as_ref(),
            plan_path.as_os_str()
        ])
        .status
        .success()
    );
    let plan = diff_dirs_perf_fixture::Plan::read(&plan_path).unwrap();
    assert_eq!(
        plan.identity().unwrap(),
        "d6db4828f8dd0733e4a936413eb9b2feae764a3b46705339bd90132c8963816e"
    );
    let root = scratch.path().join("plan-only");
    assert!(
        run(&[
            "materialize".as_ref(),
            "--plan".as_ref(),
            plan_path.as_os_str(),
            "--root".as_ref(),
            root.as_os_str(),
            "--plan-only".as_ref()
        ])
        .status
        .success()
    );
    assert!(root.join("report.json").is_file());
    assert!(!root.join("fixture.json").exists());
    assert!(!root.join("source").exists());
    assert!(verify(&root).is_err());
    assert!(
        !run(&[
            "materialize".as_ref(),
            "--plan".as_ref(),
            plan_path.as_os_str(),
            "--root".as_ref(),
            root.as_os_str(),
            "--plan-only".as_ref()
        ])
        .status
        .success()
    );
    let pretty = scratch.path().join("non-canonical.json");
    fs::write(&pretty, serde_json::to_string_pretty(&plan).unwrap()).unwrap();
    assert!(diff_dirs_perf_fixture::Plan::read(&pretty).is_err());
}

#[test]
fn real_required_reflinks_exact_oracle_and_retained_failures() {
    let parent = std::env::var_os("DIFF_DIRS_FIXTURE_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .find(|p| p.join("perf/fixture/src/lib.rs").is_file())
                .expect("fixture source checkout")
                .join(".test-agent/comparison-fixture/real-tests")
        });
    fs::create_dir_all(&parent).unwrap();
    // Keep failed/partial generated roots. This test never prunes an existing fixture.
    let root = parent.join(format!(
        "tiny-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut spec = FixtureSpec::preset(Preset::Tiny, 1701, 4);
    spec.optional_policy = OptionalPolicy::AllowUnsupported;
    let plan = generate(spec).unwrap();
    let ready = match materialize(&plan, &root) {
        Ok(ready) => ready,
        Err(error) if error.to_string().contains("required reflink failed") => {
            eprintln!(
                "CAPABILITY SKIP: real required-reflink fixture unavailable at {}: {error}; retained failure.json",
                root.display()
            );
            assert!(root.join("failure.json").is_file());
            assert!(!root.join("fixture.json").exists());
            return;
        }
        Err(error) => panic!("{}: {error}", root.display()),
    };
    assert_eq!(ready.state, "ready");
    assert!(ready.applied_mutations > 80);
    verify(&root).unwrap();
    assert!(materialize(&plan, &root).is_err());
    let source = root.join("source");
    for destination in &plan.destinations {
        let target = root.join("destinations").join(&destination.id);
        let reference = oracle::reference_rows(&source, &target, destination).unwrap();
        let by_path: BTreeMap<_, _> = reference.iter().map(|r| (r.path.as_str(), r)).collect();
        for mutation in &destination.mutations {
            if matches!(
                mutation.class,
                MutationClass::BytesEarly
                    | MutationClass::BytesBetweenPrefixes
                    | MutationClass::BytesLate
            ) {
                let row = by_path[mutation.path.as_str()];
                assert_eq!(
                    (row.size_equal, row.mtime_equal, row.bytes_equal),
                    (Some(true), Some(true), Some(false))
                );
                let a = fs::File::open(source.join(&mutation.path)).unwrap();
                let b = fs::File::open(target.join(&mutation.path)).unwrap();
                let Operation::Xor { offset, mask } = mutation.op else {
                    unreachable!()
                };
                let prefix = if mutation.class == MutationClass::BytesLate {
                    32768
                } else if mutation.class == MutationClass::BytesBetweenPrefixes {
                    16384
                } else {
                    0
                };
                let mut prefix_a = vec![0; prefix];
                let mut prefix_b = vec![0; prefix];
                a.read_exact_at(&mut prefix_a, 0).unwrap();
                b.read_exact_at(&mut prefix_b, 0).unwrap();
                assert_eq!(prefix_a, prefix_b);
                let mut old = [0];
                let mut new = [0];
                a.read_exact_at(&mut old, offset).unwrap();
                b.read_exact_at(&mut new, offset).unwrap();
                assert_eq!(old[0] ^ mask, new[0]);
            }
            if matches!(
                mutation.class,
                MutationClass::EqualIndependent
                    | MutationClass::CowEqual
                    | MutationClass::HolePunch
                    | MutationClass::HoleFill
            ) {
                assert_eq!(by_path[mutation.path.as_str()].bytes_equal, Some(true));
            }
            if mutation.class == MutationClass::EqualIndependent {
                assert_ne!(
                    fs::metadata(source.join(&mutation.path)).unwrap().ino(),
                    fs::metadata(target.join(&mutation.path)).unwrap().ino()
                );
            }
            if mutation.class == MutationClass::MtimeOnly {
                assert_eq!(
                    (
                        by_path[mutation.path.as_str()].bytes_equal,
                        by_path[mutation.path.as_str()].mtime_equal
                    ),
                    (Some(true), Some(false))
                );
            }
            if mutation.class == MutationClass::ModeOnly {
                assert_eq!(
                    (
                        by_path[mutation.path.as_str()].bytes_equal,
                        by_path[mutation.path.as_str()].mode_equal
                    ),
                    (Some(true), Some(false))
                );
            }
        }
    }
    // Preserved-stat tampering must still be caught by exact recipe reads.
    let e = plan
        .entries
        .iter()
        .find(|e| e.size().is_some_and(|n| n > 0))
        .unwrap();
    let path = root.join("destinations/d0").join(&e.path);
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let old = file.metadata().unwrap();
    let mut b = [0];
    file.read_exact_at(&mut b, 0).unwrap();
    b[0] ^= 1;
    file.write_all_at(&b, 0).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(old.modified().unwrap()))
        .unwrap();
    assert!(verify(&root).is_err());
    oracle::verify_tree(&source, &oracle::source_entries(&plan.entries), false).unwrap();
    eprintln!(
        "EXECUTED: real reflink/mutation/oracle fixture {}; applied {}, explicit optional skips {}",
        root.display(),
        ready.applied_mutations,
        ready.skipped_mutations
    );

    // tmpfs cannot reflink: absence must fail even under allow-unsupported.
    let refused = PathBuf::from("/tmp/opencode").join(format!(
        "fixture-refusal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let result = materialize(&plan, &refused);
    if let Err(error) = result {
        assert!(
            error.to_string().contains("required reflink failed"),
            "{error}"
        );
        assert!(refused.join("failure.json").is_file());
        assert!(!refused.join("fixture.json").exists());
        eprintln!(
            "EXECUTED: required reflink refusal on /tmp/opencode; retained {}",
            refused.display()
        );
    } else {
        eprintln!(
            "CAPABILITY SKIP: /tmp/opencode supports reflinks; negative reflink test not exercised"
        );
    }
}
