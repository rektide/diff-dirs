use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use effect_stream::{
    DirectoryScope, EffectError, EffectPolicy, EntryEffect, LaneFrame, MirrorEffectPolicy,
    PreparedEntry, PreparedGroup, WriterFaults, open_child_frame,
};
use observe_walk::{
    Available, ChildChoice, CommitPlan, Comparison, ComparisonRecipe, Demand, DirectoryInput,
    EarlyHints, EnrichableLane, ExtentSharing, FsBackend, InstrumentedFs, Kind, LaneCommit,
    LaneError, LaneOutcome, LaneSpec, NameAdmission, ObservationPolicy, ObserveAll, PolicyError,
    RootAdmission, RootBinding, ShapeDecision, ShapeInput, Side, SideDemands, SidePresence, Sides,
    SourceObservation, Step, Walker,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "diff-dirs-slice1-fx-{}-{}-{}",
            tag,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create tempdir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        fn make_writable(p: &Path) {
            if let Ok(meta) = fs::symlink_metadata(p)
                && meta.is_dir()
            {
                let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o700));
                if let Ok(rd) = fs::read_dir(p) {
                    for e in rd.flatten() {
                        make_writable(&e.path());
                    }
                }
            }
        }
        make_writable(&self.path);
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn build_fixture_1(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let donor = root.join("donor");
    let target_a = root.join("target_a");
    let target_b = root.join("target_b");

    fs::create_dir_all(donor.join("new/empty")).unwrap();
    fs::write(donor.join("new/a"), b"donor-file-a").unwrap();
    fs::set_permissions(donor.join("new/a"), fs::Permissions::from_mode(0o640)).unwrap();
    fs::set_permissions(donor.join("new/empty"), fs::Permissions::from_mode(0o710)).unwrap();
    symlink("a", donor.join("new/link")).unwrap();

    fs::create_dir_all(&target_a).unwrap();

    fs::create_dir_all(target_b.join("new/empty")).unwrap();
    fs::create_dir_all(target_b.join("new/a")).unwrap();
    fs::write(target_b.join("new/a/old"), b"target-b-old").unwrap();

    (donor, target_a, target_b)
}

#[derive(Default)]
struct StreamAppState {
    a_finishes: Vec<PathBuf>,
    a_cleanups: Vec<PathBuf>,
    b_finishes: Vec<(PathBuf, usize)>,
    b_collisions: Vec<PathBuf>,
    a_total_visible_completed: usize,
    a_total_renewed_owned: usize,
    b_total_renewed_owned: usize,
    observed_comparisons: Vec<(usize, PathBuf, Comparison)>,
}

/// Witness 6 (Fixture 1(b)): A-writer + B-read-only assessor in ONE shared walk.
/// Proves:
/// - 1 donor listing per directory (`donor_readdir == 3`), 0 queued future prepared batches,
///   `peak_live_batches == 1`.
/// - A opens a streaming `DirectoryScope` on pre-order entry to `new/`, applies children
///   streamingly as `GroupVisit`s arrive, finalizes exact modes (`0640`, `0710`) on `Step::Finish`.
/// - B folds its own read-only counts from the exact same live donor observations without
///   mutating Target B or ever constructing mirror actions.
#[test]
fn witness_6_fixture1b_mixed_writer_a_and_readonly_b_single_walk() {
    let tmp = TempDir::new("w6");
    let (donor, target_a, target_b) = build_fixture_1(tmp.path());
    let fs_backend = InstrumentedFs::new();
    let faults = WriterFaults::new();
    let effect_policy = MirrorEffectPolicy {
        private_absent_roots: false,
        renew_unshared_equal_files: false,
    };

    let mut walker = Walker::bind_roots(
        ObserveAll {
            descend_one_sided: true,
        },
        fs_backend,
        donor,
        vec![
            LaneSpec {
                target_root: target_a.clone(),
                root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
                root_acc: 0usize,
            },
            LaneSpec {
                target_root: target_b.clone(),
                root_state: LaneFrame::ReadOnly,
                root_acc: 0usize,
            },
        ],
        DirectoryInput::Physical,
    )
    .unwrap();

    let mut app = StreamAppState::default();

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(mut visit) => {
                assert_eq!(visit.metrics().active_live_batches, 1);
                assert_eq!(visit.metrics().queued_prepared_batches, 0);

                let mut plan = CommitPlan::default();
                let lanes = visit.participating_lanes();

                for lane_id in lanes {
                    let is_writer = visit.lane_state_mut(lane_id).unwrap().is_writer();
                    if is_writer {
                        // Writer lane A: lower live `EnrichableLane` -> immediate `PreparedGroup`.
                        let prepared = {
                            let mut lane_mut = visit.lane_mut(lane_id).unwrap();
                            effect_policy.prepare(&mut lane_mut)
                        };
                        match prepared {
                            Ok(group) => {
                                let mut child_descents = Vec::new();
                                let scope = visit.lane_state_mut(lane_id).unwrap().as_writer_mut().unwrap();
                                for entry in &group.entries {
                                    scope.apply_leaf(entry, &faults).expect("apply leaf");
                                    if let Some((sides, ctx, child_scope)) =
                                        open_child_frame(scope, entry, &faults).expect("open child")
                                    {
                                        child_descents.push(ChildChoice {
                                            name: entry.name.clone(),
                                            sides,
                                            context: ctx,
                                            state: LaneFrame::Writer(child_scope),
                                            acc: 0,
                                        });
                                    }
                                }
                                plan.lanes.push(LaneCommit {
                                    lane: lane_id,
                                    child_descents,
                                    extra_pruned_children: 0,
                                });
                            }
                            Err(e) => {
                                visit.fail_lane(
                                    lane_id,
                                    LaneError::new(e.stage, e.relative, e.message),
                                    0,
                                );
                            }
                        }
                    } else {
                        // Read-only lane B: ZERO `EffectPolicy`, ZERO `Action` construction!
                        let lane = visit.lane(lane_id).unwrap();
                        let count = lane.len();
                        let mut child_descents = Vec::new();
                        for idx in 0..count {
                            let entry = lane.entry(idx);
                            if matches!(entry.comparison, Comparison::TypeCollision { .. }) {
                                app.b_collisions.push(entry.rel.to_path_buf());
                            }
                            if let Some(desc) = lane.default_descent(idx) {
                                child_descents.push(ChildChoice {
                                    name: entry.name.to_os_string(),
                                    sides: desc.sides,
                                    context: desc.context,
                                    state: LaneFrame::ReadOnly,
                                    acc: 0,
                                });
                            }
                        }
                        *visit.lane_acc_mut(lane_id).unwrap() += count;
                        plan.lanes.push(LaneCommit {
                            lane: lane_id,
                            child_descents,
                            extra_pruned_children: 0,
                        });
                    }
                }
                visit.commit(plan);
            }
            Step::Finish(mut finish) => match finish.state {
                LaneFrame::Writer(mut scope) => {
                    let completed = scope.finalize(&faults).expect("finalize");
                    app.a_total_visible_completed += completed;
                    app.a_finishes.push(finish.relative);
                }
                LaneFrame::ReadOnly => {
                    if let Some(parent_acc) = finish.parent_acc.as_deref_mut() {
                        *parent_acc += finish.acc;
                    }
                    app.b_finishes.push((finish.relative, finish.acc));
                }
            },
            Step::Cleanup(_) => panic!("unexpected cleanup"),
        }
    }

    let counters = walker.fs().counters();
    let metrics = walker.metrics();

    // Shared donor acquisition & zero queued batches!
    println!(
        "[METRICS w6_fixture1b] donor_readdir={} target_readdir={} donor_lstat={} target_lstat={} donor_read_link={} peak_live_batches={} peak_queued_prepared={} peak_route_nodes={}",
        counters.donor_readdir,
        counters.target_readdir,
        counters.donor_lstat,
        counters.target_lstat,
        counters.donor_read_link,
        metrics.peak_live_batches,
        metrics.peak_queued_prepared_batches,
        metrics.peak_route_nodes,
    );
    assert_eq!(counters.donor_readdir, 3, "1 donor listing per dir across A-writer + B-assessor");
    assert_eq!(counters.donor_read_link, 1, "only A enriched literal_link for new/link");
    assert_eq!(metrics.peak_live_batches, 1);
    assert_eq!(metrics.active_live_batches, 0);
    assert_eq!(metrics.peak_queued_prepared_batches, 0);

    // Verify real filesystem output on Target A:
    assert_eq!(fs::read(target_a.join("new/a")).unwrap(), b"donor-file-a");
    assert_eq!(
        fs::symlink_metadata(target_a.join("new/a")).unwrap().mode() & 0o7777,
        0o640
    );
    assert_eq!(
        fs::symlink_metadata(target_a.join("new/empty")).unwrap().mode() & 0o7777,
        0o710
    );
    assert_eq!(
        fs::read_link(target_a.join("new/link")).unwrap(),
        PathBuf::from("a")
    );

    // Target B was untouched and folded its own read-only results!
    assert!(!target_b.join("new/link").exists());
    assert_eq!(app.b_collisions, vec![PathBuf::from("new/a")]);
    assert_eq!(app.a_finishes, vec![PathBuf::from("new/empty"), PathBuf::from("new"), PathBuf::from("")]);
    assert_eq!(app.b_finishes.last().unwrap(), &(PathBuf::from(""), 5));
    assert_eq!(walker.outcomes(), &[LaneOutcome::Completed, LaneOutcome::Completed]);
}

/// Witness 7 (Fixture 1(c)): Late Failure Witness — Visible Scope AND Private Stage.
/// Inject failure reading `new/link` AFTER A has opened `new/` and written `new/a`.
/// Proves:
/// - A NEVER receives `Step::Finish` for `new/` or `root`.
/// - A receives mandatory postorder `Step::Cleanup` for `new/` then `root`.
/// - Both primary failure AND secondary cleanup failure are preserved in `LaneOutcome::Failed`.
/// - Visible scope reports honest `visible_completed` (> 0); unpublished private stage reports
///   `visible_completed == 0` and removes all private stage files including `0550` dirs.
/// - B finishes completely and independently!
#[test]
fn witness_7_fixture1c_late_failure_cleanup_vs_finish_separation() {
    // Subcase A: Visible scope + late failure after writing `new/a` + secondary cleanup error.
    {
        let tmp = TempDir::new("w7a");
        let (donor, target_a, target_b) = build_fixture_1(tmp.path());
        let fs_backend = InstrumentedFs::new();
        fs_backend.inject_read_link_error(Side::Donor, "new/link", "late EIO reading new/link");

        let faults = WriterFaults::new();
        faults.inject_cleanup_error("new", "secondary EPERM restoring mode during cleanup");

        let mut walker = Walker::bind_roots(
            ObserveAll {
                descend_one_sided: true,
            },
            fs_backend,
            donor,
            vec![
                LaneSpec {
                    target_root: target_a.clone(),
                    root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
                    root_acc: 0usize,
                },
                LaneSpec {
                    target_root: target_b.clone(),
                    root_state: LaneFrame::ReadOnly,
                    root_acc: 0usize,
                },
            ],
            DirectoryInput::Physical,
        )
        .unwrap();

        let mut app = StreamAppState::default();
        let mut a_visible_running_total = 0usize;

        while let Some(step) = walker.next_step().unwrap() {
            match step {
                Step::Group(mut visit) => {
                    let mut plan = CommitPlan::default();
                    for lane_id in visit.participating_lanes() {
                        if visit.lane_state_mut(lane_id).unwrap().is_writer() {
                            // Stream entry-by-entry so `new/a` is written BEFORE `new/link` fails!
                            let mut child_descents = Vec::new();
                            let entry_count = visit.lane(lane_id).unwrap().len();
                            let mut failed = None;

                            for idx in 0..entry_count {
                                let (name, rel, src_kind, src_abs, mode, dir_sides, default_ctx) = {
                                    let l = visit.lane(lane_id).unwrap();
                                    let e = l.entry(idx);
                                    let s = e.source.observed().flatten();
                                    (
                                        e.name.to_os_string(),
                                        e.rel.to_path_buf(),
                                        s.map(|v| v.kind),
                                        s.map(|v| v.abs.to_path_buf()),
                                        s.and_then(|v| v.attributes.present().map(|m| m.mode)),
                                        e.directory_sides(),
                                        l.default_descent(idx).map(|d| d.context).unwrap_or(()),
                                    )
                                };

                                match src_kind {
                                    Some(Available::Present(Kind::File)) => {
                                        let pe: PreparedEntry<()> = PreparedEntry {
                                            index: idx,
                                            name,
                                            rel,
                                            comparison: Comparison::SourceOnly,
                                            effect: EntryEffect::CreateFile {
                                                source_abs: src_abs.unwrap(),
                                                mode: mode.unwrap_or(0o644),
                                            },
                                        };
                                        let scope = visit.lane_state_mut(lane_id).unwrap().as_writer_mut().unwrap();
                                        scope.apply_leaf(&pe, &faults).unwrap();
                                        a_visible_running_total += 1;
                                    }
                                    Some(Available::Present(Kind::Directory)) => {
                                        let pe: PreparedEntry<()> = PreparedEntry {
                                            index: idx,
                                            name: name.clone(),
                                            rel,
                                            comparison: Comparison::SourceOnly,
                                            effect: EntryEffect::CreateDir {
                                                mode: mode.unwrap_or(0o755),
                                                sides: dir_sides,
                                                child_context: default_ctx,
                                                private_root: false,
                                            },
                                        };
                                        let scope = visit.lane_state_mut(lane_id).unwrap().as_writer_mut().unwrap();
                                        if let Some((sides, ctx, child_scope)) =
                                            open_child_frame(scope, &pe, &faults).unwrap()
                                        {
                                            a_visible_running_total += 1;
                                            child_descents.push(ChildChoice {
                                                name,
                                                sides,
                                                context: ctx,
                                                state: LaneFrame::Writer(child_scope),
                                                acc: 0,
                                            });
                                        }
                                    }
                                    Some(Available::Present(Kind::Symlink)) => {
                                        // Enrich literal_link on live cell -> triggers injected EIO!
                                        match visit.enrich_donor_link(lane_id, idx) {
                                            Ok(target) => {
                                                let pe: PreparedEntry<()> = PreparedEntry {
                                                    index: idx,
                                                    name,
                                                    rel,
                                                    comparison: Comparison::SourceOnly,
                                                    effect: EntryEffect::CreateSymlink {
                                                        link_target: target,
                                                    },
                                                };
                                                let scope = visit
                                                    .lane_state_mut(lane_id)
                                                    .unwrap()
                                                    .as_writer_mut()
                                                    .unwrap();
                                                scope.apply_leaf(&pe, &faults).unwrap();
                                                a_visible_running_total += 1;
                                            }
                                            Err(err) => {
                                                failed = Some(LaneError::new(
                                                    "enrich_literal_link",
                                                    rel,
                                                    err.message,
                                                ));
                                                break;
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }

                            if let Some(err) = failed {
                                visit.fail_lane(lane_id, err, a_visible_running_total);
                            } else {
                                plan.lanes.push(LaneCommit {
                                    lane: lane_id,
                                    child_descents,
                                    extra_pruned_children: 0,
                                });
                            }
                        } else {
                            // B remains completely healthy and unpoisoned!
                            let lane = visit.lane(lane_id).unwrap();
                            let count = lane.len();
                            let mut child_descents = Vec::new();
                            for idx in 0..count {
                                let entry = lane.entry(idx);
                                if let Some(desc) = lane.default_descent(idx) {
                                    child_descents.push(ChildChoice {
                                        name: entry.name.to_os_string(),
                                        sides: desc.sides,
                                        context: desc.context,
                                        state: LaneFrame::ReadOnly,
                                        acc: 0,
                                    });
                                }
                            }
                            *visit.lane_acc_mut(lane_id).unwrap() += count;
                            plan.lanes.push(LaneCommit {
                                lane: lane_id,
                                child_descents,
                                extra_pruned_children: 0,
                            });
                        }
                    }
                    visit.commit(plan);
                }
                Step::Finish(mut finish) => match finish.state {
                    LaneFrame::Writer(_) => {
                        app.a_finishes.push(finish.relative);
                    }
                    LaneFrame::ReadOnly => {
                        if let Some(parent_acc) = finish.parent_acc.as_deref_mut() {
                            *parent_acc += finish.acc;
                        }
                        app.b_finishes.push((finish.relative, finish.acc));
                    }
                },
                Step::Cleanup(mut cleanup) => {
                    assert_eq!(cleanup.lane, 0);
                    app.a_cleanups.push(cleanup.relative.clone());
                    if let LaneFrame::Writer(ref mut scope) = cleanup.state
                        && let Err(sec) = scope.cleanup_on_failure(&faults)
                    {
                        cleanup.record_secondary_error(sec);
                    }
                }
            }
        }

        // A NEVER received Step::Finish for `new/` or `root`!
        assert!(app.a_finishes.is_empty(), "failed lane A must NEVER receive Step::Finish");
        // A's mandatory postorder cleanup ran for `new` then `""`!
        assert_eq!(app.a_cleanups, vec![PathBuf::from("new"), PathBuf::from("")]);
        // Earlier visible mutations (`new/` and `new/a`) exist on disk and are honestly reported!
        assert!(target_a.join("new/a").exists());

        match walker.lane_outcome(0).unwrap() {
            LaneOutcome::Failed {
                primary,
                secondary_cleanup,
                visible_completed,
            } => {
                assert_eq!(primary.stage, "enrich_literal_link");
                assert_eq!(primary.relative, PathBuf::from("new/link"));
                assert_eq!(secondary_cleanup.len(), 1);
                assert!(secondary_cleanup[0].message.contains("secondary EPERM"));
                // `new` mkdir + `new/a` write + `new/empty` mkdir (sorted before `new/link`!) = 3 visible mutations
                assert_eq!(*visible_completed, 3);
            }
            other => panic!("expected LaneOutcome::Failed for A, got {other:?}"),
        }

        // B finished completely and independently!
        assert_eq!(walker.lane_outcome(1), Some(&LaneOutcome::Completed));
        assert_eq!(app.b_finishes.last().unwrap(), &(PathBuf::from(""), 5));
    }

    // Subcase B: Unpublished PrivateStage -> writes inside private stage earn `visible_completed == 0`,
    // and cleanup deletes the entire private stage cleanly (even with a `0550` interior dir!).
    {
        let tmp = TempDir::new("w7b");
        let (donor, target_a, target_b) = build_fixture_1(tmp.path());
        // Make `new/empty` read-only `0550` on donor to prove private cleanup handles restricted dirs!
        fs::set_permissions(donor.join("new/empty"), fs::Permissions::from_mode(0o550)).unwrap();

        let fs_backend = InstrumentedFs::new();
        fs_backend.inject_read_link_error(Side::Donor, "new/link", "private-stage late EIO");
        let faults = WriterFaults::new();
        let effect_policy = MirrorEffectPolicy {
            private_absent_roots: true,
            renew_unshared_equal_files: false,
        };

        let mut walker = Walker::bind_roots(
            ObserveAll {
                descend_one_sided: true,
            },
            fs_backend,
            donor,
            vec![
                LaneSpec {
                    target_root: target_a.clone(),
                    root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
                    root_acc: 0usize,
                },
                LaneSpec {
                    target_root: target_b.clone(),
                    root_state: LaneFrame::ReadOnly,
                    root_acc: 0usize,
                },
            ],
            DirectoryInput::Physical,
        )
        .unwrap();

        let mut a_finishes = Vec::new();
        let mut a_cleanups = Vec::new();

        while let Some(step) = walker.next_step().unwrap() {
            match step {
                Step::Group(mut visit) => {
                    let mut plan = CommitPlan::default();
                    for lane_id in visit.participating_lanes() {
                        if visit.lane_state_mut(lane_id).unwrap().is_writer() {
                            let prepared = {
                                let mut lane_mut = visit.lane_mut(lane_id).unwrap();
                                effect_policy.prepare(&mut lane_mut)
                            };
                            match prepared {
                                Ok(group) => {
                                    let mut child_descents = Vec::new();
                                    let scope = visit.lane_state_mut(lane_id).unwrap().as_writer_mut().unwrap();
                                    for entry in &group.entries {
                                        scope.apply_leaf(entry, &faults).unwrap();
                                        if let Some((sides, ctx, child_scope)) =
                                            open_child_frame(scope, entry, &faults).unwrap()
                                        {
                                            child_descents.push(ChildChoice {
                                                name: entry.name.clone(),
                                                sides,
                                                context: ctx,
                                                state: LaneFrame::Writer(child_scope),
                                                acc: 0,
                                            });
                                        }
                                    }
                                    plan.lanes.push(LaneCommit {
                                        lane: lane_id,
                                        child_descents,
                                        extra_pruned_children: 0,
                                    });
                                }
                                Err(e) => {
                                    visit.fail_lane(
                                        lane_id,
                                        LaneError::new(e.stage, e.relative, e.message),
                                        0,
                                    );
                                }
                            }
                        } else {
                            let lane = visit.lane(lane_id).unwrap();
                            let mut child_descents = Vec::new();
                            for idx in 0..lane.len() {
                                let entry = lane.entry(idx);
                                if let Some(desc) = lane.default_descent(idx) {
                                    child_descents.push(ChildChoice {
                                        name: entry.name.to_os_string(),
                                        sides: desc.sides,
                                        context: desc.context,
                                        state: LaneFrame::ReadOnly,
                                        acc: 0,
                                    });
                                }
                            }
                            plan.lanes.push(LaneCommit {
                                lane: lane_id,
                                child_descents,
                                extra_pruned_children: 0,
                            });
                        }
                    }
                    visit.commit(plan);
                }
                Step::Finish(finish) => {
                    if finish.lane == 0 {
                        a_finishes.push(finish.relative);
                    }
                }
                Step::Cleanup(mut cleanup) => {
                    a_cleanups.push(cleanup.relative.clone());
                    if let LaneFrame::Writer(ref mut scope) = cleanup.state {
                        let is_private = scope.private_stage.is_some();
                        let res = scope.cleanup_on_failure(&faults);
                        if let Err(sec) = res {
                            cleanup.record_secondary_error(sec);
                        }
                        if is_private {
                            cleanup.set_visible_completed(0);
                        }
                    }
                }
            }
        }

        assert!(a_finishes.is_empty());
        assert_eq!(a_cleanups, vec![PathBuf::from("new"), PathBuf::from("")]);
        assert!(!target_a.join("new").exists(), "unpublished private root must not exist");
        assert!(
            !target_a.join(".diff-dirs-stage-new").exists(),
            "private stage directory must be cleaned up"
        );
        match walker.lane_outcome(0).unwrap() {
            LaneOutcome::Failed {
                visible_completed,
                secondary_cleanup,
                ..
            } => {
                assert_eq!(*visible_completed, 0, "unpublished private stage reports 0 visible progress");
                assert!(secondary_cleanup.is_empty());
            }
            other => panic!("expected Failed for A, got {other:?}"),
        }
        assert_eq!(walker.lane_outcome(1), Some(&LaneOutcome::Completed));
    }
}

/// Witness 8 (Fixture 1(d)): Uncommitted `GroupVisit` drop in streaming sync context ->
/// re-presented cleanly, ZERO writes, ZERO finishes.
#[test]
fn witness_8_fixture1d_uncommitted_drop_zero_writes_zero_finish() {
    let tmp = TempDir::new("w8");
    let (donor, target_a, _) = build_fixture_1(tmp.path());
    let fs_backend = InstrumentedFs::new();

    let mut walker = Walker::bind_roots(
        ObserveAll {
            descend_one_sided: true,
        },
        fs_backend,
        donor,
        vec![LaneSpec {
            target_root: target_a.clone(),
            root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
            root_acc: (),
        }],
        DirectoryInput::Physical,
    )
    .unwrap();

    // Pull root and drop without committing.
    {
        let step = walker.next_step().unwrap().unwrap();
        assert!(matches!(step, Step::Group(_)));
    }
    assert!(!target_a.join("new").exists(), "no writes on uncommitted drop");
    assert_eq!(walker.metrics().finishes_emitted, 0);
    assert_eq!(walker.metrics().active_live_batches, 0);

    // Re-presented on next pull.
    let step = walker.next_step().unwrap().unwrap();
    match step {
        Step::Group(visit) => assert_eq!(visit.relative(), Path::new("")),
        _ => panic!("expected re-presented root GroupVisit"),
    }
}

/// Future-JW style observation context separating `Search` (routing ancestors) from
/// `SelectedMirror` (payload subtrees like `node_modules` and `cache`).
#[derive(Clone, Debug, PartialEq, Eq)]
enum JwRegion {
    SearchRoot,
    SearchPackages,
    SearchPackageDir,
    SelectedMirror,
}

/// Realistic Future-JW Monorepo `ObservationPolicy` (ZERO `Action` / sync types!).
struct FutureJwObservation;

impl ObservationPolicy for FutureJwObservation {
    type Context = JwRegion;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<JwRegion>, PolicyError> {
        Ok(RootAdmission::Enter {
            context: JwRegion::SearchRoot,
            sides: Sides {
                source: root.source_kind == Some(Kind::Directory),
                target: root.target_kind == Some(Kind::Directory),
            },
        })
    }

    fn names(
        &self,
        ctx: &JwRegion,
        _parent_rel: &Path,
        name: &OsStr,
        _presence: SidePresence,
        source_early: Option<EarlyHints>,
        _target_early: Option<EarlyHints>,
    ) -> NameAdmission {
        match ctx {
            JwRegion::SearchRoot => {
                // Zero-alloc borrowed `&OsStr` pruning BEFORE any child stat!
                if name == OsStr::new(".jj")
                    || name == OsStr::new(".git")
                    || name == OsStr::new("src")
                {
                    return NameAdmission::Prune;
                }
                if name == OsStr::new("packages") || name == OsStr::new("cache") {
                    NameAdmission::Observe
                } else {
                    NameAdmission::Prune
                }
            }
            JwRegion::SearchPackages => {
                // Only directories under `packages/` can contain `packages/*/node_modules`.
                if source_early.and_then(|e| e.kind) == Some(Kind::Directory) {
                    NameAdmission::Observe
                } else {
                    NameAdmission::Prune
                }
            }
            JwRegion::SearchPackageDir => {
                // Inside `packages/<pkg>/`, prune README.md etc. pre-stat; only observe `node_modules`.
                if name == OsStr::new("node_modules") {
                    NameAdmission::Observe
                } else {
                    NameAdmission::Prune
                }
            }
            JwRegion::SelectedMirror => NameAdmission::Observe,
        }
    }

    fn shape(
        &self,
        ctx: &JwRegion,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<JwRegion>, PolicyError> {
        let src_dir = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        );
        let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
        let src_present = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(_))
        );
        let tgt_present = matches!(input.target_kind, Available::Present(_));

        match ctx {
            JwRegion::SearchRoot => {
                if input.name == OsStr::new("packages") && src_dir {
                    Ok(ShapeDecision::compare(
                        ComparisonRecipe::StatKey,
                        SideDemands {
                            source: Demand::ATTRIBUTES,
                            target: Demand::NONE,
                            extents: false,
                        },
                    )
                    .with_descent(
                        Sides {
                            source: true,
                            target: tgt_dir,
                        },
                        JwRegion::SearchPackages,
                    ))
                } else if input.name == OsStr::new("cache") && src_dir {
                    Ok(ShapeDecision::compare(
                        ComparisonRecipe::StatKey,
                        SideDemands {
                            source: Demand::ATTRIBUTES,
                            target: Demand::NONE,
                            extents: false,
                        },
                    )
                    .with_descent(
                        Sides {
                            source: true,
                            target: tgt_dir,
                        },
                        JwRegion::SelectedMirror,
                    ))
                } else {
                    Ok(ShapeDecision::omit())
                }
            }
            JwRegion::SearchPackages => {
                if src_dir {
                    Ok(ShapeDecision::compare(
                        ComparisonRecipe::StatKey,
                        SideDemands {
                            source: Demand::ATTRIBUTES,
                            target: Demand::NONE,
                            extents: false,
                        },
                    )
                    .with_descent(
                        Sides {
                            source: true,
                            target: tgt_dir,
                        },
                        JwRegion::SearchPackageDir,
                    ))
                } else {
                    Ok(ShapeDecision::omit())
                }
            }
            JwRegion::SearchPackageDir => {
                if input.name == OsStr::new("node_modules") && src_dir {
                    Ok(ShapeDecision::compare(
                        ComparisonRecipe::StatKey,
                        SideDemands {
                            source: Demand::ATTRIBUTES,
                            target: Demand::NONE,
                            extents: false,
                        },
                    )
                    .with_descent(
                        Sides {
                            source: true,
                            target: tgt_dir,
                        },
                        JwRegion::SelectedMirror,
                    ))
                } else {
                    Ok(ShapeDecision::omit())
                }
            }
            JwRegion::SelectedMirror => {
                let demands = SideDemands {
                    source: Demand {
                        attributes: src_present,
                        literal_link: false,
                    },
                    target: Demand {
                        attributes: tgt_present,
                        literal_link: false,
                    },
                    extents: false,
                };
                let mut decision = ShapeDecision::compare(ComparisonRecipe::StatKeyAndExtents, demands);
                if src_dir {
                    decision = decision.with_descent(
                        Sides {
                            source: true,
                            target: tgt_dir,
                        },
                        JwRegion::SelectedMirror,
                    );
                }
                Ok(decision)
            }
        }
    }
}

/// Future-JW `EffectPolicy`:
/// - In `Search*` regions, missing ancestor dirs become lazy `CreateDirIfNeeded` (so
///   `packages/empty_pkg` is NEVER created on Target A, while `packages/app` materializes
///   lazily only when `packages/app/node_modules` has real effects!).
/// - In `SelectedMirror`, `Comparison::Equal` + `ExtentSharing::NotShared` lowers to
///   explicit `EntryEffect::RenewOwned` WITHOUT falsifying `Comparison::Equal`!
struct FutureJwEffect {
    private_mirror_roots: bool,
}

impl EffectPolicy<JwRegion> for FutureJwEffect {
    fn prepare<B: FsBackend>(
        &self,
        lane: &mut EnrichableLane<'_, JwRegion, B>,
    ) -> Result<PreparedGroup<JwRegion>, EffectError> {
        let lane_id = lane.lane();
        let relative = lane.relative().to_path_buf();
        let region = lane.context().clone();
        let count = lane.len();
        let mut entries = Vec::with_capacity(count);

        for idx in 0..count {
            let (name, rel, comparison, extents, dir_sides, src_kind, src_abs, src_mode, omitted) = {
                let e = lane.entry(idx);
                let s = e.source.observed().flatten();
                (
                    e.name.to_os_string(),
                    e.rel.to_path_buf(),
                    e.comparison,
                    e.extents,
                    e.directory_sides(),
                    s.map(|v| v.kind),
                    s.map(|v| v.abs.to_path_buf()),
                    s.and_then(|v| v.attributes.present().map(|m| m.mode)),
                    e.omitted,
                )
            };
            if omitted {
                continue;
            }
            let default_descent = lane.default_descent(idx).cloned();

            let effect = match (&region, src_kind) {
                (JwRegion::SearchRoot | JwRegion::SearchPackages, Some(Available::Present(Kind::Directory))) => {
                    let desc = default_descent.expect("search descent");
                    if !dir_sides.target {
                        EntryEffect::CreateDirIfNeeded {
                            mode: src_mode.unwrap_or(0o755),
                            sides: desc.sides,
                            child_context: desc.context,
                        }
                    } else {
                        EntryEffect::EnterPairedDir {
                            mode: None,
                            sides: desc.sides,
                            child_context: desc.context,
                        }
                    }
                }
                (JwRegion::SearchPackageDir, Some(Available::Present(Kind::Directory))) => {
                    let desc = default_descent.expect("node_modules descent");
                    if !dir_sides.target {
                        EntryEffect::CreateDir {
                            mode: src_mode.unwrap_or(0o755),
                            sides: desc.sides,
                            child_context: desc.context,
                            private_root: self.private_mirror_roots,
                        }
                    } else {
                        EntryEffect::EnterPairedDir {
                            mode: Some(src_mode.unwrap_or(0o755)),
                            sides: desc.sides,
                            child_context: desc.context,
                        }
                    }
                }
                (JwRegion::SelectedMirror, Some(Available::Present(Kind::Directory))) => {
                    let desc = default_descent.expect("mirror dir descent");
                    if !dir_sides.target {
                        EntryEffect::CreateDir {
                            mode: src_mode.unwrap_or(0o755),
                            sides: desc.sides,
                            child_context: desc.context,
                            private_root: false,
                        }
                    } else {
                        EntryEffect::EnterPairedDir {
                            mode: Some(src_mode.unwrap_or(0o755)),
                            sides: desc.sides,
                            child_context: desc.context,
                        }
                    }
                }
                (JwRegion::SelectedMirror, Some(Available::Present(Kind::File))) => {
                    let source_abs = src_abs.unwrap();
                    let mode = src_mode.unwrap_or(0o644);
                    match comparison {
                        Comparison::SourceOnly => EntryEffect::CreateFile { source_abs, mode },
                        Comparison::Different => EntryEffect::UpdateFile { source_abs, mode },
                        Comparison::Equal if extents == Available::Present(ExtentSharing::NotShared) => {
                            EntryEffect::RenewOwned {
                                source_abs,
                                mode,
                                reason: "extent_not_shared",
                            }
                        }
                        _ => EntryEffect::Keep,
                    }
                }
                _ => EntryEffect::Keep,
            };

            entries.push(PreparedEntry {
                index: idx,
                name,
                rel,
                comparison,
                effect,
            });
        }

        Ok(PreparedGroup {
            lane: lane_id,
            relative,
            entries,
        })
    }
}

fn build_fixture_2_monorepo(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let donor = root.join("donor");
    let target_a = root.join("target_a");
    let target_b = root.join("target_b");

    // Donor tree:
    fs::create_dir_all(donor.join(".jj")).unwrap();
    fs::write(donor.join(".jj/sentinel"), b"jj").unwrap();
    fs::create_dir_all(donor.join(".git")).unwrap();
    fs::write(donor.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
    fs::create_dir_all(donor.join("src")).unwrap();
    fs::write(donor.join("src/huge.rs"), b"fn main() {}\n").unwrap();
    fs::create_dir_all(donor.join("packages/empty_pkg")).unwrap();
    fs::write(donor.join("packages/empty_pkg/README.md"), b"empty").unwrap();
    fs::create_dir_all(donor.join("packages/app/node_modules/pkg")).unwrap();
    fs::write(donor.join("packages/app/node_modules/pkg/index.js"), b"module.exports = 1;\n").unwrap();
    fs::set_permissions(
        donor.join("packages/app/node_modules/pkg/index.js"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    fs::create_dir_all(donor.join("packages/app/node_modules/readonly")).unwrap();
    fs::set_permissions(
        donor.join("packages/app/node_modules/readonly"),
        fs::Permissions::from_mode(0o550),
    )
    .unwrap();
    fs::create_dir_all(donor.join("cache")).unwrap();
    fs::write(donor.join("cache/unchanged.bin"), b"identical-bytes").unwrap();
    fs::set_permissions(
        donor.join("cache/unchanged.bin"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();

    // Target A: lacks `packages/`, has equal `cache/unchanged.bin` (identical bytes + mode + mtime).
    fs::create_dir_all(target_a.join("cache")).unwrap();
    fs::copy(donor.join("cache/unchanged.bin"), target_a.join("cache/unchanged.bin")).unwrap();
    copy_mtime(&donor.join("cache/unchanged.bin"), &target_a.join("cache/unchanged.bin"));

    // Target B: has paired `packages/app/node_modules/{pkg/index.js, readonly/}` + `cache/unchanged.bin`.
    fs::create_dir_all(target_b.join("packages/app/node_modules/pkg")).unwrap();
    fs::copy(
        donor.join("packages/app/node_modules/pkg/index.js"),
        target_b.join("packages/app/node_modules/pkg/index.js"),
    )
    .unwrap();
    copy_mtime(
        &donor.join("packages/app/node_modules/pkg/index.js"),
        &target_b.join("packages/app/node_modules/pkg/index.js"),
    );
    fs::create_dir_all(target_b.join("packages/app/node_modules/readonly")).unwrap();
    fs::create_dir_all(target_b.join("cache")).unwrap();
    fs::copy(donor.join("cache/unchanged.bin"), target_b.join("cache/unchanged.bin")).unwrap();
    copy_mtime(&donor.join("cache/unchanged.bin"), &target_b.join("cache/unchanged.bin"));

    (donor, target_a, target_b)
}

fn copy_mtime(src: &Path, dst: &Path) {
    let m = fs::metadata(src).unwrap();
    let mtime = m.modified().unwrap();
    let f = fs::OpenOptions::new().write(true).open(dst).unwrap();
    f.set_modified(mtime).unwrap();
    fs::set_permissions(dst, fs::Permissions::from_mode(m.mode() & 0o7777)).unwrap();
}

/// Witness 9 (Fixture 2): Realistic Future-JW Monorepo Policy Witness.
/// Proves:
/// - **0 child stats** under `.jj`, `.git`, `src` (borrowed `&OsStr` pre-stat `names()` pruning).
/// - `packages/empty_pkg` is NEVER created on Target A (`CreateIfNeeded` lazy materialization).
/// - `packages/app` materializes lazily on Target A ONLY when `packages/app/node_modules` has real effects.
/// - `cache/unchanged.bin` is observed as `Comparison::Equal` yet lowered by `EffectPolicy` to
///   explicit `EntryEffect::RenewOwned` (without falsifying `Comparison::Equal`!).
/// - `readonly/` (`0550`) interior mode is finalized accurately on Target A (and cleaned up cleanly
///   even under injected failure in a private stage!).
#[test]
fn witness_9_fixture2_future_jw_monorepo_policy() {
    let tmp = TempDir::new("w9");
    let (donor, target_a, target_b) = build_fixture_2_monorepo(tmp.path());
    let fs_backend = InstrumentedFs::new();
    // Simulate Btrfs FIEMAP reporting `cache/unchanged.bin` is NOT extent-shared with donor.
    fs_backend.mark_non_shared_extent("cache/unchanged.bin");

    let faults = WriterFaults::new();
    let effect_policy = FutureJwEffect {
        private_mirror_roots: false,
    };

    let mut walker = Walker::bind_roots(
        FutureJwObservation,
        fs_backend,
        donor,
        vec![
            LaneSpec {
                target_root: target_a.clone(),
                root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
                root_acc: (),
            },
            LaneSpec {
                target_root: target_b.clone(),
                root_state: LaneFrame::Writer(DirectoryScope::root(target_b.clone())),
                root_acc: (),
            },
        ],
        DirectoryInput::Physical,
    )
    .unwrap();

    let mut app = StreamAppState::default();

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(mut visit) => {
                assert_eq!(visit.metrics().active_live_batches, 1);
                assert_eq!(visit.metrics().queued_prepared_batches, 0);

                let mut plan = CommitPlan::default();
                for lane_id in visit.participating_lanes() {
                    // Record neutral comparisons BEFORE effect lowering.
                    {
                        let lane = visit.lane(lane_id).unwrap();
                        for entry in lane.entries() {
                            app.observed_comparisons.push((
                                lane_id,
                                entry.rel.to_path_buf(),
                                entry.comparison,
                            ));
                        }
                    }

                    let prepared = {
                        let mut lane_mut = visit.lane_mut(lane_id).unwrap();
                        effect_policy.prepare(&mut lane_mut).expect("prepare")
                    };

                    let mut child_descents = Vec::new();
                    let scope = visit.lane_state_mut(lane_id).unwrap().as_writer_mut().unwrap();
                    for entry in &prepared.entries {
                        scope.apply_leaf(entry, &faults).expect("apply leaf");
                        if let Some((sides, ctx, child_scope)) =
                            open_child_frame(scope, entry, &faults).expect("open child")
                        {
                            child_descents.push(ChildChoice {
                                name: entry.name.clone(),
                                sides,
                                context: ctx,
                                state: LaneFrame::Writer(child_scope),
                                acc: (),
                            });
                        }
                    }
                    plan.lanes.push(LaneCommit {
                        lane: lane_id,
                        child_descents,
                        extra_pruned_children: 0,
                    });
                }
                visit.commit(plan);
            }
            Step::Finish(finish) => {
                if let LaneFrame::Writer(mut scope) = finish.state {
                    let completed = scope.finalize(&faults).expect("finalize");
                    if finish.lane == 0 {
                        app.a_total_visible_completed += completed;
                        app.a_total_renewed_owned += scope.renewed_owned;
                    } else {
                        app.b_total_renewed_owned += scope.renewed_owned;
                    }
                }
            }
            Step::Cleanup(_) => panic!("unexpected cleanup in healthy monorepo walk"),
        }
    }

    // 1. Assert ZERO child stats under `.jj`, `.git`, `src`, or `packages/empty_pkg/README.md`!
    let lstats = walker.fs().lstat_paths();
    for (side, rel) in &lstats {
        let s = rel.to_string_lossy();
        assert!(
            !s.starts_with(".jj") && !s.starts_with(".git") && !s.starts_with("src"),
            "pruned subtree was unexpectedly statted: ({side:?}, {s})"
        );
        assert!(
            s != "packages/empty_pkg/README.md",
            "pruned file inside SearchPackageDir was unexpectedly statted"
        );
    }

    // 2. `packages/empty_pkg` was NEVER created on Target A (`CreateIfNeeded` lazy materialization)!
    assert!(
        !target_a.join("packages/empty_pkg").exists(),
        "empty_pkg must never materialize on A"
    );

    // 3. `packages/app` materialized lazily on A and populated `node_modules` with exact modes!
    assert!(target_a.join("packages/app/node_modules/pkg/index.js").exists());
    assert_eq!(
        fs::symlink_metadata(target_a.join("packages/app/node_modules/pkg/index.js"))
            .unwrap()
            .mode()
            & 0o7777,
        0o644
    );
    assert_eq!(
        fs::symlink_metadata(target_a.join("packages/app/node_modules/readonly"))
            .unwrap()
            .mode()
            & 0o7777,
        0o550
    );

    // 4. `cache/unchanged.bin` was observed as `Comparison::Equal` (NOT falsified as Different!)
    //    AND lowered to `EntryEffect::RenewOwned` on both A and B!
    for lane_id in [0usize, 1usize] {
        let cmp = app
            .observed_comparisons
            .iter()
            .find(|(l, p, _)| *l == lane_id && p == Path::new("cache/unchanged.bin"))
            .expect("cache/unchanged.bin observed");
        assert_eq!(
            cmp.2,
            Comparison::Equal,
            "observation must stay Comparison::Equal even when EffectPolicy lowers to RenewOwned"
        );
    }
    assert_eq!(app.a_total_renewed_owned, 1);
    assert_eq!(app.b_total_renewed_owned, 1);

    // 5. Retention & sharing bounds:
    let counters = walker.fs().counters();
    let metrics = walker.metrics();
    println!(
        "[METRICS w9_fixture2] donor_readdir={} target_readdir={} donor_lstat={} target_lstat={} extent_probes={} peak_live_batches={} peak_queued_prepared={} peak_route_nodes={}",
        counters.donor_readdir,
        counters.target_readdir,
        counters.donor_lstat,
        counters.target_lstat,
        counters.extent_probes,
        metrics.peak_live_batches,
        metrics.peak_queued_prepared_batches,
        metrics.peak_route_nodes,
    );
    assert_eq!(metrics.active_live_batches, 0);
    assert_eq!(metrics.peak_live_batches, 1);
    assert_eq!(metrics.peak_queued_prepared_batches, 0);
    assert_eq!(walker.outcomes(), &[LaneOutcome::Completed, LaneOutcome::Completed]);
}

/// Witness 9(b): Adversarial `0550` interior directory (containing a file and ALREADY
/// finalized to `0550` on `Step::Finish`) cleaned up inside an unpublished private stage
/// when a later sibling directory `z_dir/fail.txt` fails.
#[test]
fn witness_9b_fixture2_readonly_0550_private_stage_cleanup_on_failure() {
    let tmp = TempDir::new("w9b");
    let (donor, target_a, _) = build_fixture_2_monorepo(tmp.path());
    // Put a file inside `readonly/` BEFORE sealing donor `readonly/` to 0550!
    fs::set_permissions(
        donor.join("packages/app/node_modules/readonly"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    fs::write(
        donor.join("packages/app/node_modules/readonly/locked.txt"),
        b"inside-0550-dir",
    )
    .unwrap();
    fs::set_permissions(
        donor.join("packages/app/node_modules/readonly"),
        fs::Permissions::from_mode(0o550),
    )
    .unwrap();
    // Add `z_dir/fail.txt` (sorts AFTER `readonly/`!) so `readonly/` finishes & chmods to
    // `0550` BEFORE `z_dir/fail.txt` fails!
    fs::create_dir_all(donor.join("packages/app/node_modules/z_dir")).unwrap();
    fs::write(donor.join("packages/app/node_modules/z_dir/fail.txt"), b"boom").unwrap();

    let fs_backend = InstrumentedFs::new();
    let faults = WriterFaults::new();
    faults.inject_write_error(
        "packages/app/node_modules/z_dir/fail.txt",
        "disk full after readonly/ finalized to 0550",
    );

    let effect_policy = FutureJwEffect {
        private_mirror_roots: true,
    };

    let mut walker = Walker::bind_roots(
        FutureJwObservation,
        fs_backend,
        donor,
        vec![LaneSpec {
            target_root: target_a.clone(),
            root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
            root_acc: (),
        }],
        DirectoryInput::Physical,
    )
    .unwrap();

    let mut cleanups = Vec::new();
    let mut readonly_finalized_to_0550 = false;
    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(mut visit) => {
                let mut plan = CommitPlan::default();
                let prepared = {
                    let mut lane_mut = visit.lane_mut(0).unwrap();
                    effect_policy.prepare(&mut lane_mut).unwrap()
                };
                let mut child_descents = Vec::new();
                let mut failed = None;
                {
                    let scope = visit.lane_state_mut(0).unwrap().as_writer_mut().unwrap();
                    for entry in &prepared.entries {
                        if let Err(e) = scope.apply_leaf(entry, &faults) {
                            failed = Some(LaneError::new(e.stage, e.relative, e.message));
                            break;
                        }
                        match open_child_frame(scope, entry, &faults) {
                            Ok(Some((sides, ctx, child_scope))) => {
                                child_descents.push(ChildChoice {
                                    name: entry.name.clone(),
                                    sides,
                                    context: ctx,
                                    state: LaneFrame::Writer(child_scope),
                                    acc: (),
                                });
                            }
                            Ok(None) => {}
                            Err(e) => {
                                failed = Some(LaneError::new(e.stage, e.relative, e.message));
                                break;
                            }
                        }
                    }
                }
                if let Some(err) = failed {
                    visit.fail_lane(0, err, 0);
                } else {
                    plan.lanes.push(LaneCommit {
                        lane: 0,
                        child_descents,
                        extra_pruned_children: 0,
                    });
                }
                visit.commit(plan);
            }
            Step::Finish(finish) => {
                if let LaneFrame::Writer(mut scope) = finish.state {
                    scope.finalize(&faults).expect("finalize");
                    if finish.relative == Path::new("packages/app/node_modules/readonly") {
                        let mode = fs::symlink_metadata(&scope.physical_path).unwrap().mode() & 0o7777;
                        assert_eq!(mode, 0o550);
                        readonly_finalized_to_0550 = true;
                    }
                }
            }
            Step::Cleanup(mut cleanup) => {
                cleanups.push((cleanup.relative.clone(), cleanup.was_visited));
                if let LaneFrame::Writer(ref mut scope) = cleanup.state
                    && let Err(sec) = scope.cleanup_on_failure(&faults)
                {
                    cleanup.record_secondary_error(sec);
                }
            }
        }
    }

    assert!(
        readonly_finalized_to_0550,
        "readonly/ must have been finalized to 0550 before z_dir/fail.txt failed"
    );
    assert!(!target_a.join("packages/app/node_modules").exists());
    assert!(!target_a.join("packages/app/.diff-dirs-stage-node_modules").exists());
    match walker.lane_outcome(0).unwrap() {
        LaneOutcome::Failed {
            secondary_cleanup,
            visible_completed,
            ..
        } => {
            assert!(
                secondary_cleanup.is_empty(),
                "0550 interior dir (with locked.txt) inside private stage must clean up cleanly"
            );
            assert_eq!(*visible_completed, 0);
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    // Note: `packages/empty_pkg` was a pre-opened pending sibling (`was_visited == false`)
    // pushed when `packages/` committed; unwinding it before `packages/` ensures pre-opened
    // sibling scopes (e.g. private stages or created dirs) can never leak on sibling failure!
    assert_eq!(
        cleanups,
        vec![
            (PathBuf::from("packages/app/node_modules/z_dir"), true),
            (PathBuf::from("packages/app/node_modules"), true),
            (PathBuf::from("packages/app"), true),
            (PathBuf::from("packages/empty_pkg"), false),
            (PathBuf::from("packages"), true),
            (PathBuf::from(""), true),
        ]
    );
}

/// Witness 10: Finalization failure inside `Step::Finish` (`fail_finalization`) unwinds all
/// open ancestors via `Step::Cleanup` and NEVER delivers `Step::Finish` to `root`.
#[test]
fn witness_10_finish_finalization_failure_unwinds_ancestors() {
    let tmp = TempDir::new("w10");
    let (donor, target_a, _) = build_fixture_1(tmp.path());
    let fs_backend = InstrumentedFs::new();
    let faults = WriterFaults::new();
    faults.inject_finalize_error("new", "EEXIST on atomic publish of new");

    let effect_policy = MirrorEffectPolicy {
        private_absent_roots: true,
        renew_unshared_equal_files: false,
    };

    let mut walker = Walker::bind_roots(
        ObserveAll {
            descend_one_sided: true,
        },
        fs_backend,
        donor,
        vec![LaneSpec {
            target_root: target_a.clone(),
            root_state: LaneFrame::Writer(DirectoryScope::root(target_a.clone())),
            root_acc: (),
        }],
        DirectoryInput::Physical,
    )
    .unwrap();

    let mut finishes = Vec::new();
    let mut cleanups = Vec::new();
    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(mut visit) => {
                let prepared = {
                    let mut lane_mut = visit.lane_mut(0).unwrap();
                    effect_policy.prepare(&mut lane_mut).unwrap()
                };
                let mut child_descents = Vec::new();
                {
                    let scope = visit.lane_state_mut(0).unwrap().as_writer_mut().unwrap();
                    for entry in &prepared.entries {
                        scope.apply_leaf(entry, &faults).unwrap();
                        if let Some((sides, ctx, child_scope)) =
                            open_child_frame(scope, entry, &faults).unwrap()
                        {
                            child_descents.push(ChildChoice {
                                name: entry.name.clone(),
                                sides,
                                context: ctx,
                                state: LaneFrame::Writer(child_scope),
                                acc: (),
                            });
                        }
                    }
                }
                visit.commit(CommitPlan {
                    lanes: vec![LaneCommit {
                        lane: 0,
                        child_descents,
                        extra_pruned_children: 0,
                    }],
                });
            }
            Step::Finish(mut finish) => {
                let rel = finish.relative.clone();
                if let LaneFrame::Writer(ref mut scope) = finish.state {
                    match scope.finalize(&faults) {
                        Ok(_) => finishes.push(rel),
                        Err(e) => {
                            // Clean up the failed private stage immediately and unwind ancestors!
                            let _ = scope.cleanup_on_failure(&faults);
                            finish.fail_finalization(LaneError::new(e.stage, e.relative, e.message), 0);
                        }
                    }
                }
            }
            Step::Cleanup(mut cleanup) => {
                cleanups.push((cleanup.relative.clone(), cleanup.was_visited));
                if let LaneFrame::Writer(ref mut scope) = cleanup.state
                    && let Err(sec) = scope.cleanup_on_failure(&faults)
                {
                    cleanup.record_secondary_error(sec);
                }
            }
        }
    }

    // `new/empty` finished inside the private stage, then `new` failed to publish ->
    // `root` ("") MUST receive `Step::Cleanup`, NOT `Step::Finish`!
    assert_eq!(finishes, vec![PathBuf::from("new/empty")]);
    assert_eq!(cleanups, vec![(PathBuf::from(""), true)]);
    assert!(!target_a.join("new").exists());
    assert!(!target_a.join(".diff-dirs-stage-new").exists());
    assert!(matches!(
        walker.lane_outcome(0),
        Some(LaneOutcome::Failed { visible_completed: 0, .. })
    ));
}
