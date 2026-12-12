use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use observe_walk::{
    Available, ChildChoice, CommitPlan, Comparison, ComparisonRecipe, Coverage, DeclaredEntry,
    DirectoryInput, FsBackend, InstrumentedFs, Kind, LaneCommit, LaneError, LaneOutcome, LaneSpec,
    ObservationPolicy, ObserveAll, PolicyError, RootAdmission, RootBinding, ShapeDecision,
    ShapeInput, Side, SideDemands, Sides, SourceObservation, Step, Walker, WalkerError,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "diff-dirs-slice1-{}-{}-{}",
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

/// Build Canonical Fixture 1:
/// Donor: `new/{a (0640), empty/ (0710), link -> a}`
/// Target A: empty root (lacks `new/`)
/// Target B: `new/{empty/, a/old}` (paired `new`, type collision on `new/a`)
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
struct ReadOnlyAppState {
    groups_seen: Vec<PathBuf>,
    finishes: Vec<(usize, PathBuf, usize, Coverage)>,
    type_collisions: Vec<(usize, PathBuf, Kind, Kind)>,
}

/// Witness 1: Fixture 1(a) — Read-only both lanes (A-missing, B-paired) in ONE shared walk.
/// Proves:
/// - Compile-time zero-sync dependency (this test crate imports ONLY `observe-walk`).
/// - 1 donor listing per directory (`donor_readdir == 3`: root, `new`, `new/empty`).
/// - Postorder `Step::Finish` including empty directories (`new/empty` for A and B).
/// - `&mut ReadOnlyAppState` borrowed freely across `Group` and `Finish` arms.
/// - `peak_live_batches == 1`, `active_live_batches == 0`, `peak_queued_prepared_batches == 0`.
#[test]
fn witness_1a_fixture1_readonly_both_lanes_shared_walk() {
    let tmp = TempDir::new("w1a");
    let (donor, target_a, target_b) = build_fixture_1(tmp.path());
    let fs = InstrumentedFs::new();

    let mut walker = Walker::bind_roots(
        ObserveAll {
            descend_one_sided: true,
        },
        fs,
        donor,
        vec![
            LaneSpec {
                target_root: target_a,
                root_state: (),
                root_acc: 0usize,
            },
            LaneSpec {
                target_root: target_b,
                root_state: (),
                root_acc: 0usize,
            },
        ],
        DirectoryInput::Physical,
    )
    .expect("bind_roots");

    let mut app = ReadOnlyAppState::default();

    while let Some(step) = walker.next_step().expect("next_step") {
        match step {
            Step::Group(visit) => {
                // Assert at most 1 live batch while GroupVisit is held.
                assert_eq!(visit.metrics().active_live_batches, 1);
                assert_eq!(visit.metrics().queued_prepared_batches, 0);
                app.groups_seen.push(visit.relative().to_path_buf());

                let mut plan = CommitPlan::default();
                for lane_id in visit.participating_lanes() {
                    let lane = visit.lane(lane_id).unwrap();
                    let mut child_descents = Vec::new();
                    let mut local_count = 0usize;

                    for idx in 0..lane.len() {
                        let entry = lane.entry(idx);
                        local_count += 1;
                        if let Comparison::TypeCollision { source, target } = entry.comparison {
                            app.type_collisions
                                .push((lane_id, entry.rel.to_path_buf(), source, target));
                        }
                        if let Some(desc) = lane.default_descent(idx) {
                            child_descents.push(ChildChoice {
                                name: entry.name.to_os_string(),
                                sides: desc.sides,
                                context: desc.context,
                                state: (),
                                acc: 0usize,
                            });
                        }
                    }

                    plan.lanes.push(LaneCommit {
                        lane: lane_id,
                        child_descents,
                        extra_pruned_children: 0,
                    });
                    // Update accumulator directly inside visit via a scoped borrow below.
                    let _ = local_count;
                }

                // Prove we can mutate lane_acc_mut AND app in the same arm cleanly.
                let mut visit = visit;
                for lane_id in visit.participating_lanes() {
                    let count = visit.lane(lane_id).unwrap().len();
                    *visit.lane_acc_mut(lane_id).unwrap() += count;
                }
                visit.commit(plan);
            }
            Step::Finish(finish) => {
                // Fold child accumulator into parent accumulator seamlessly via `parent_acc`!
                if let Some(parent_acc) = finish.parent_acc {
                    *parent_acc += finish.acc;
                }
                app.finishes
                    .push((finish.lane, finish.relative, finish.acc, finish.coverage));
            }
            Step::Cleanup(_) => panic!("unexpected cleanup in healthy read-only walk"),
        }
    }

    let counters = walker.fs().counters();
    let metrics = walker.metrics();
    println!(
        "[METRICS w1a_fixture1_ro] donor_readdir={} target_readdir={} donor_lstat={} target_lstat={} donor_read_link={} peak_live_batches={} peak_queued_prepared={} peak_route_nodes={}",
        counters.donor_readdir,
        counters.target_readdir,
        counters.donor_lstat,
        counters.target_lstat,
        counters.donor_read_link,
        metrics.peak_live_batches,
        metrics.peak_queued_prepared_batches,
        metrics.peak_route_nodes,
    );

    // 1 donor listing per directory: `""`, `"new"`, `"new/empty"`.
    assert_eq!(counters.donor_readdir, 3, "expected exactly 1 donor readdir per dir");
    // Target A: root only (`new` is source-only). Target B: root, `new`, `new/a`, `new/empty`.
    assert_eq!(counters.target_readdir, 5);
    assert_eq!(counters.donor_read_link, 0, "read-only stat walk never reads link text");

    // Memory/batch invariants:
    assert_eq!(metrics.active_live_batches, 0);
    assert_eq!(metrics.peak_live_batches, 1);
    assert_eq!(metrics.peak_queued_prepared_batches, 0);

    // B saw the type collision at `new/a` (donor File vs target Directory).
    assert_eq!(
        app.type_collisions,
        vec![(1, PathBuf::from("new/a"), Kind::File, Kind::Directory)]
    );

    // Postorder finishes include empty dirs (`new/empty` for both A and B) and `new/a` for B.
    let finished_coords: Vec<(usize, PathBuf)> =
        app.finishes.iter().map(|(l, p, _, _)| (*l, p.clone())).collect();
    assert_eq!(
        finished_coords,
        vec![
            (1, PathBuf::from("new/a")),
            (0, PathBuf::from("new/empty")),
            (1, PathBuf::from("new/empty")),
            (0, PathBuf::from("new")),
            (1, PathBuf::from("new")),
            (0, PathBuf::from("")),
            (1, PathBuf::from("")),
        ]
    );

    // Folded total entries:
    // Lane A: root(1: new) + new(3: a, empty, link) + new/empty(0) = 4
    // Lane B: root(1: new) + new(3: a, empty, link) + new/a(1: old) + new/empty(0) = 5
    let root_a = app.finishes.iter().find(|(l, p, _, _)| *l == 0 && p.as_os_str().is_empty()).unwrap();
    let root_b = app.finishes.iter().find(|(l, p, _, _)| *l == 1 && p.as_os_str().is_empty()).unwrap();
    assert_eq!(root_a.2, 4);
    assert_eq!(root_b.2, 5);
    assert_eq!(walker.outcomes(), &[LaneOutcome::Completed, LaneOutcome::Completed]);
}

/// Witness 2: `AcquisitionCell` Cross-Lane Isolation Contract.
/// - Part A: Lane A enriches `literal_link` and hits an injected I/O error ->
///   Lane B's `kind`/`attributes`/`StatKey` in the SAME live cell STILL succeed,
///   and Lane B sees `literal_link == Available::NotRequested`.
/// - Part B: Lane A enriches `literal_link` and SUCCEEDS ->
///   Lane B STILL sees `literal_link == Available::NotRequested` (no silent leakage!).
#[test]
fn witness_2_acquisition_cell_cross_lane_isolation() {
    // Part A: injected read_link error on donor `new/link`
    {
        let tmp = TempDir::new("w2a");
        let (donor, target_a, target_b) = build_fixture_1(tmp.path());
        let fs = InstrumentedFs::new();
        fs.inject_read_link_error(Side::Donor, "new/link", "simulated EIO on symlink");

        let mut walker = Walker::bind_roots(
            ObserveAll {
                descend_one_sided: true,
            },
            fs,
            donor,
            vec![
                LaneSpec {
                    target_root: target_a,
                    root_state: (),
                    root_acc: (),
                },
                LaneSpec {
                    target_root: target_b,
                    root_state: (),
                    root_acc: (),
                },
            ],
            DirectoryInput::Physical,
        )
        .unwrap();

        let mut verified = false;
        while let Some(step) = walker.next_step().unwrap() {
            match step {
                Step::Group(mut visit) => {
                    if visit.relative() == Path::new("new") {
                        let link_idx = {
                            let lane_a = visit.lane(0).unwrap();
                            (0..lane_a.len())
                                .find(|&i| lane_a.entry(i).name == OsStr::new("link"))
                                .expect("link entry")
                        };

                        // Lane A demands literal_link and hits injected I/O error.
                        let err = visit.enrich_donor_link(0, link_idx).unwrap_err();
                        assert!(err.message.contains("simulated EIO"));

                        // Lane A sees Failed("read_link") on literal_link, but kind & attributes remain Present!
                        let a_entry = visit.lane(0).unwrap().entry(link_idx);
                        let a_src = a_entry.source.observed().unwrap().unwrap();
                        assert_eq!(a_src.kind, Available::Present(Kind::Symlink));
                        assert!(a_src.attributes.present().is_some());
                        assert_eq!(a_src.literal_link, Available::Failed("read_link"));

                        // Lane B in the EXACT SAME shared donor cell is completely unpoisoned
                        // AND still masked to `Available::NotRequested` for literal_link!
                        let b_entry = visit.lane(1).unwrap().entry(link_idx);
                        let b_src = b_entry.source.observed().unwrap().unwrap();
                        assert_eq!(b_src.kind, Available::Present(Kind::Symlink));
                        assert!(b_src.attributes.present().is_some());
                        assert_eq!(b_src.literal_link, Available::NotRequested);

                        verified = true;
                    }
                    let plan = default_commit_plan(&visit);
                    visit.commit(plan);
                }
                Step::Finish(_) | Step::Cleanup(_) => {}
            }
        }
        assert!(verified);
    }

    // Part B: successful late read_link for Lane A MUST NOT leak into Lane B
    {
        let tmp = TempDir::new("w2b");
        let (donor, target_a, target_b) = build_fixture_1(tmp.path());
        let fs = InstrumentedFs::new();

        let mut walker = Walker::bind_roots(
            ObserveAll {
                descend_one_sided: true,
            },
            fs,
            donor,
            vec![
                LaneSpec {
                    target_root: target_a,
                    root_state: (),
                    root_acc: (),
                },
                LaneSpec {
                    target_root: target_b,
                    root_state: (),
                    root_acc: (),
                },
            ],
            DirectoryInput::Physical,
        )
        .unwrap();

        let mut verified = false;
        while let Some(step) = walker.next_step().unwrap() {
            match step {
                Step::Group(mut visit) => {
                    if visit.relative() == Path::new("new") {
                        let link_idx = {
                            let lane_a = visit.lane(0).unwrap();
                            (0..lane_a.len())
                                .find(|&i| lane_a.entry(i).name == OsStr::new("link"))
                                .expect("link entry")
                        };

                        let target = visit.enrich_donor_link(0, link_idx).unwrap();
                        assert_eq!(target, PathBuf::from("a"));

                        // Lane A sees Present("a").
                        let a_src = visit.lane(0).unwrap().entry(link_idx).source.observed().unwrap().unwrap();
                        assert_eq!(a_src.literal_link, Available::Present(Path::new("a")));

                        // Lane B STILL sees NotRequested!
                        let b_src = visit.lane(1).unwrap().entry(link_idx).source.observed().unwrap().unwrap();
                        assert_eq!(b_src.literal_link, Available::NotRequested);

                        verified = true;
                    }
                    let plan = default_commit_plan(&visit);
                    visit.commit(plan);
                }
                Step::Finish(_) | Step::Cleanup(_) => {}
            }
        }
        assert!(verified);
    }
}

/// Witness 3: Explicit `bind_roots` refusal & root-level pruning BEFORE first listing
/// (eliminating synthetic 1-slot `RootGated`).
#[test]
fn witness_3_explicit_root_binding_prune_and_refuse_before_listing() {
    struct RootGatePolicy {
        refuse_lane: Option<usize>,
        prune_lane: Option<usize>,
    }

    impl ObservationPolicy for RootGatePolicy {
        type Context = u32;

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<u32>, PolicyError> {
            if self.refuse_lane == Some(root.lane) {
                return Err(PolicyError(format!("root refused for lane {}", root.lane)));
            }
            if self.prune_lane == Some(root.lane) {
                return Ok(RootAdmission::Prune);
            }
            Ok(RootAdmission::Enter {
                context: (root.lane as u32) + 10,
                sides: Sides::BOTH,
            })
        }

        fn shape(&self, _ctx: &u32, _input: ShapeInput<'_>) -> Result<ShapeDecision<u32>, PolicyError> {
            Ok(ShapeDecision::compare(ComparisonRecipe::StatKey, SideDemands::NONE))
        }
    }

    let tmp = TempDir::new("w3");
    let (donor, target_a, target_b) = build_fixture_1(tmp.path());

    // Case A: All lanes pruned at root -> 0 readdir syscalls!
    let fs_prune = InstrumentedFs::new();
    let mut w_prune = Walker::bind_roots(
        RootGatePolicy {
            refuse_lane: None,
            prune_lane: Some(0),
        },
        fs_prune,
        donor.clone(),
        vec![LaneSpec {
            target_root: target_a.clone(),
            root_state: (),
            root_acc: (),
        }],
        DirectoryInput::Physical,
    )
    .unwrap();
    assert!(w_prune.next_step().unwrap().is_none());
    assert_eq!(w_prune.fs().counters().donor_readdir, 0);
    assert_eq!(w_prune.fs().counters().target_readdir, 0);
    assert_eq!(w_prune.outcomes(), &[LaneOutcome::PrunedAtRoot]);

    // Case B: Lane 1 refused at root -> fails during `bind_roots` with 0 readdir syscalls!
    let fs_refuse = InstrumentedFs::new();
    let res = Walker::bind_roots(
        RootGatePolicy {
            refuse_lane: Some(1),
            prune_lane: None,
        },
        fs_refuse.clone(),
        donor,
        vec![
            LaneSpec {
                target_root: target_a,
                root_state: (),
                root_acc: (),
            },
            LaneSpec {
                target_root: target_b,
                root_state: (),
                root_acc: (),
            },
        ],
        DirectoryInput::Physical,
    );
    assert!(matches!(res, Err(WalkerError::Policy(_))));
    assert_eq!(fs_refuse.counters().donor_readdir, 0);
    assert_eq!(fs_refuse.counters().target_readdir, 0);
}

/// Witness 4: Uncommitted `GroupVisit` Drop Semantics.
/// Dropping `visit` without calling `commit()` drops the live slab (`active_live_batches -> 0`),
/// leaves the group pending so the next `next_step()` re-presents it, and NEVER advances or
/// emits `Step::Finish`. Explicit `abort_lane` then unwinds open frames via `Step::Cleanup`.
#[test]
fn witness_4_uncommitted_group_visit_drop_semantics() {
    let tmp = TempDir::new("w4");
    let (donor, target_a, _) = build_fixture_1(tmp.path());
    let fs = InstrumentedFs::new();

    let mut walker = Walker::bind_roots(
        ObserveAll {
            descend_one_sided: true,
        },
        fs,
        donor,
        vec![LaneSpec {
            target_root: target_a,
            root_state: "root-scope",
            root_acc: 0usize,
        }],
        DirectoryInput::Physical,
    )
    .unwrap();

    // 1. Pull root group and drop WITHOUT committing.
    {
        let step = walker.next_step().unwrap().unwrap();
        match step {
            Step::Group(visit) => {
                assert_eq!(visit.relative(), Path::new(""));
                assert_eq!(visit.metrics().active_live_batches, 1);
            }
            _ => panic!("expected root GroupVisit"),
        }
        // Dropped here without commit!
    }

    assert_eq!(walker.metrics().active_live_batches, 0);
    assert_eq!(walker.metrics().uncommitted_drops, 1);
    assert_eq!(walker.metrics().groups_committed, 0);
    assert_eq!(walker.metrics().finishes_emitted, 0);

    // 2. Pull again -> exact same root coordinate is re-presented! Commit it to descend into `new`.
    {
        let step = walker.next_step().unwrap().unwrap();
        match step {
            Step::Group(visit) => {
                assert_eq!(visit.relative(), Path::new(""));
                let plan = CommitPlan {
                    lanes: vec![LaneCommit {
                        lane: 0,
                        child_descents: vec![ChildChoice {
                            name: OsString::from("new"),
                            sides: Sides::SOURCE_ONLY,
                            context: (),
                            state: "new-scope",
                            acc: 0,
                        }],
                        extra_pruned_children: 0,
                    }],
                };
                visit.commit(plan);
            }
            _ => panic!("expected re-presented root GroupVisit"),
        }
    }

    // 3. Pull `new/`, drop uncommitted, then explicitly abort lane 0.
    {
        let step = walker.next_step().unwrap().unwrap();
        match step {
            Step::Group(visit) => {
                assert_eq!(visit.relative(), Path::new("new"));
            }
            _ => panic!("expected `new` GroupVisit"),
        }
    }
    assert_eq!(walker.metrics().uncommitted_drops, 2);
    assert_eq!(walker.metrics().finishes_emitted, 0);

    walker.abort_lane(0, LaneError::new("caller_abort", "new", "cancelled by caller"), 0);

    // Unwind must emit Cleanup for `new`, then `""`, and ZERO Finishes!
    let mut cleanups = Vec::new();
    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Cleanup(c) => cleanups.push((c.relative, c.state)),
            Step::Finish(_) => panic!("aborted lane must NEVER receive Step::Finish"),
            Step::Group(_) => panic!("aborted single lane must not present more groups"),
        }
    }
    assert_eq!(
        cleanups,
        vec![
            (PathBuf::from("new"), "new-scope"),
            (PathBuf::from(""), "root-scope"),
        ]
    );
    assert_eq!(walker.metrics().finishes_emitted, 0);
    assert_eq!(walker.metrics().cleanups_emitted, 2);
}

/// Witness 5 (Fixture 4): Manifest / Declared Input Contract.
/// An owned-obsolete target leaf with `source_requested: false` receives
/// `SourceObservation::NotRequested` with **0 donor lookups** (even if a file of that name
/// exists on the donor!) and NEVER converts `NotRequested` into `Absent`.
#[test]
fn witness_5_fixture4_manifest_not_requested_zero_donor_lookups() {
    let tmp = TempDir::new("w5");
    let donor = tmp.path().join("donor");
    let target = tmp.path().join("target");
    fs::create_dir_all(&donor).unwrap();
    fs::create_dir_all(&target).unwrap();

    fs::write(donor.join("kept.txt"), b"same").unwrap();
    fs::write(target.join("kept.txt"), b"same").unwrap();
    // Place `obsolete.txt` on BOTH target AND donor to prove the walker does NOT stat donor!
    fs::write(donor.join("obsolete.txt"), b"donor-untouched").unwrap();
    fs::write(target.join("obsolete.txt"), b"target-obsolete").unwrap();
    // Place an undeclared file in both to prove Exact mode does zero readdir!
    fs::write(donor.join("undeclared.txt"), b"ignored").unwrap();
    fs::write(target.join("undeclared.txt"), b"ignored").unwrap();

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        vec![
            DeclaredEntry {
                name: OsString::from("kept.txt"),
                source_requested: true,
                target_requested: true,
            },
            DeclaredEntry {
                name: OsString::from("obsolete.txt"),
                source_requested: false,
                target_requested: true,
            },
        ],
    );

    let fs_backend = InstrumentedFs::new();
    let mut walker = Walker::bind_roots(
        ObserveAll {
            descend_one_sided: false,
        },
        fs_backend,
        donor,
        vec![LaneSpec {
            target_root: target,
            root_state: (),
            root_acc: (),
        }],
        DirectoryInput::DeclaredExact(manifest),
    )
    .unwrap();

    let mut seen_obsolete = false;
    let mut seen_kept = false;

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                let lane = visit.lane(0).unwrap();
                assert_eq!(lane.len(), 2, "only declared entries observed");

                for entry in lane.entries() {
                    if entry.name == OsStr::new("obsolete.txt") {
                        assert!(
                            matches!(entry.source, SourceObservation::NotRequested),
                            "NotRequested must NEVER convert to Observed(None)/Absent"
                        );
                        assert_eq!(
                            entry.target.unwrap().kind,
                            Available::Present(Kind::File)
                        );
                        assert_eq!(entry.comparison, Comparison::Unassessed);
                        seen_obsolete = true;
                    } else if entry.name == OsStr::new("kept.txt") {
                        assert!(matches!(entry.source, SourceObservation::Observed(Some(_))));
                        seen_kept = true;
                    }
                }
                visit.commit(CommitPlan::default());
            }
            Step::Finish(_) => {}
            Step::Cleanup(_) => panic!("unexpected cleanup"),
        }
    }

    assert!(seen_obsolete && seen_kept);
    let counters = walker.fs().counters();
    println!(
        "[METRICS w5_fixture4_manifest] donor_readdir={} target_readdir={} donor_lstat={} target_lstat={} peak_live_batches={} peak_queued_prepared={}",
        counters.donor_readdir,
        counters.target_readdir,
        counters.donor_lstat,
        counters.target_lstat,
        walker.metrics().peak_live_batches,
        walker.metrics().peak_queued_prepared_batches,
    );
    assert_eq!(counters.donor_readdir, 0, "DeclaredExact must not readdir donor");
    assert_eq!(counters.target_readdir, 0, "DeclaredExact must not readdir target");

    // Verify ZERO donor lstats on `obsolete.txt` or `undeclared.txt`.
    let donor_lstats: Vec<PathBuf> = walker
        .fs()
        .lstat_paths()
        .into_iter()
        .filter(|(s, _)| *s == Side::Donor)
        .map(|(_, p)| p)
        .collect();
    assert!(
        !donor_lstats.contains(&PathBuf::from("obsolete.txt")),
        "donor lstats unexpectedly touched obsolete.txt: {donor_lstats:?}"
    );
    assert!(
        !donor_lstats.contains(&PathBuf::from("undeclared.txt")),
        "donor lstats unexpectedly touched undeclared.txt: {donor_lstats:?}"
    );
}

fn default_commit_plan<P, S, A, B>(visit: &observe_walk::GroupVisit<'_, P, S, A, B>) -> CommitPlan<P::Context, S, A>
where
    P: ObservationPolicy,
    S: Default,
    A: Default,
    B: FsBackend,
{
    let mut plan = CommitPlan::default();
    for lane_id in visit.participating_lanes() {
        let lane = visit.lane(lane_id).unwrap();
        let mut child_descents = Vec::new();
        for idx in 0..lane.len() {
            let entry = lane.entry(idx);
            if let Some(desc) = lane.default_descent(idx) {
                child_descents.push(ChildChoice {
                    name: entry.name.to_os_string(),
                    sides: desc.sides,
                    context: desc.context.clone(),
                    state: S::default(),
                    acc: A::default(),
                });
            }
        }
        plan.lanes.push(LaneCommit {
            lane: lane_id,
            child_descents,
            extra_pruned_children: 0,
        });
    }
    plan
}
