use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use diff_dirs_tree_inspect::observation::{
    Available, DeclaredDirectory, DeclaredEntry, DirectoryInput, EarlyHints, NameAdmission,
    ObservationPolicy, ObserveAll, PolicyError, RootAdmission, RootBinding, ShapeDecision,
    ShapeInput, SidePresence, Sides, SourceObservation,
};

use crate::test_support::{Fixture, file, set_time, timestamp};
use crate::{
    ChildChoice, CommitPlan, Comparison, ComparisonRecipe, Demand, Kind, LaneCommit, LaneError,
    LaneOutcome, LaneSpec, SideDemands, Step, Walker, WalkerConfig, WalkerError,
};

/// Test 1: Fixture 1(a) — Read-only A-missing + B-paired in ONE walk.
/// Verifies:
/// - 1 donor listing per directory (`donor_listings == 3`)
/// - ZERO target readdir, ZERO target lstat, ZERO target read_link, ZERO comparisons on source-only Lane A!
/// - Postorder `Finish` emitted for every visited directory including empty dirs
/// - `peak_live_batches <= 1`, `peak_queued_prepared_batches == 0`
#[test]
fn fixture_1a_readonly_missing_and_paired_shares_donor_and_zero_target_work_on_source_only() {
    let f = Fixture::new();
    let target_a = f.root.join("target-a-missing"); // deliberately absent on disk!
    let target_b = f.root.join("target-b-paired");
    fs::create_dir(&target_b).unwrap();

    // Donor tree: "", "sub", "sub/empty" (3 donor directories)
    file(&f.original.join("a"), b"same");
    fs::create_dir_all(f.original.join("sub/empty")).unwrap();
    file(&f.original.join("sub/x"), b"new-content");
    #[cfg(unix)]
    std::os::unix::fs::symlink("a", f.original.join("link")).unwrap();

    // Target B tree: "", "only_b", "sub", "sub/empty", "sub/extra_dir"
    file(&target_b.join("a"), b"same");
    set_time(&f.original.join("a"), timestamp());
    set_time(&target_b.join("a"), timestamp());
    fs::create_dir_all(target_b.join("sub/empty")).unwrap();
    file(&target_b.join("sub/x"), b"old");
    fs::create_dir_all(target_b.join("only_b")).unwrap();
    file(&target_b.join("only_b/z"), b"only-b");

    let mut walker = Walker::bind_roots(
        ObserveAll::including_one_sided(),
        &f.original,
        vec![LaneSpec::new(&target_a), LaneSpec::new(&target_b)],
    )
    .unwrap();

    let mut finishes: [Vec<PathBuf>; 2] = [Vec::new(), Vec::new()];
    let mut b_a_comparison = None;
    let mut b_x_comparison = None;

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                assert_eq!(visit.metrics().active_live_batches, 1);
                if let Some(lane_b) = visit.lane(1) {
                    for e in lane_b.entries() {
                        if e.rel == Path::new("a") {
                            b_a_comparison = Some(e.comparison);
                        }
                        if e.rel == Path::new("sub/x") {
                            b_x_comparison = Some(e.comparison);
                        }
                    }
                }
                visit.commit_default();
            }
            Step::Finish(finish) => {
                finishes[finish.lane].push(finish.relative);
            }
            Step::Cleanup(cleanup) => {
                panic!(
                    "unexpected cleanup on healthy fixture 1(a): {:?}",
                    cleanup.primary_error
                );
            }
        }
    }

    assert_eq!(
        walker.outcomes(),
        &[LaneOutcome::Completed, LaneOutcome::Completed]
    );
    assert_eq!(b_a_comparison, Some(Comparison::Equal));
    assert_eq!(b_x_comparison, Some(Comparison::Different));

    // Postorder Finish including empty dir `sub/empty`.
    assert_eq!(
        finishes[0],
        vec![
            PathBuf::from("sub/empty"),
            PathBuf::from("sub"),
            PathBuf::new()
        ]
    );
    assert_eq!(
        finishes[1],
        vec![
            PathBuf::from("only_b"),
            PathBuf::from("sub/empty"),
            PathBuf::from("sub"),
            PathBuf::new(),
        ]
    );

    let m = walker.metrics();
    assert_eq!(
        m.observation.donor_listings, 3,
        "strictly 1 donor listing per donor dir"
    );
    assert_eq!(
        m.observation.lanes[0].target_listings, 0,
        "0 target readdir on source-only lane A"
    );
    assert_eq!(
        m.observation.lanes[0].target_metadata_acquisitions, 0,
        "0 target lstat on source-only lane A"
    );
    assert_eq!(
        m.observation.lanes[0].target_link_acquisitions, 0,
        "0 target read_link on source-only lane A"
    );
    assert_eq!(
        m.observation.lanes[0].comparisons_evaluated, 0,
        "0 leaf comparisons on source-only lane A"
    );
    assert!(m.observation.lanes[1].target_listings >= 4);
    assert!(m.observation.lanes[1].comparisons_evaluated >= 2);
    assert!(m.peak_live_batches <= 1);
    assert_eq!(m.active_live_batches, 0);
    assert_eq!(m.peak_queued_prepared_batches, 0);
    assert_eq!(m.active_route_nodes, 0);
}

/// Test 3: Explicit `bind_roots` pre-listing prune and refuse (`0` listings).
#[test]
fn bind_roots_prunes_or_refuses_before_any_directory_listing() {
    struct RootGatePolicy {
        refuse_lane: Option<usize>,
        prune_lane: Option<usize>,
    }
    impl ObservationPolicy for RootGatePolicy {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            if self.refuse_lane == Some(root.lane) {
                return Err(PolicyError::new("root refused by policy"));
            }
            if self.prune_lane == Some(root.lane) {
                return Ok(RootAdmission::Prune);
            }
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::omit())
        }
    }

    let f = Fixture::new();
    f.both_file("x", b"x");

    // 3a: Pruned at root -> 0 listings, immediate Ok(None).
    let mut pruned = Walker::bind_roots(
        RootGatePolicy {
            refuse_lane: None,
            prune_lane: Some(0),
        },
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();
    assert!(pruned.next_step().unwrap().is_none());
    assert_eq!(pruned.outcomes(), &[LaneOutcome::PrunedAtRoot]);
    assert_eq!(pruned.metrics().observation.donor_listings, 0);
    assert_eq!(pruned.metrics().observation.target_listings, 0);

    // 3b: Refused at root -> Err(WalkerError::Policy) before any listing.
    let err = Walker::bind_roots(
        RootGatePolicy {
            refuse_lane: Some(0),
            prune_lane: None,
        },
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap_err();
    assert!(matches!(err, WalkerError::Policy(p) if p.0.contains("root refused")));

    // 3c: Symlink root rejected at bind_roots before any listing.
    #[cfg(unix)]
    {
        let link_root = f.root.join("symlink-root");
        std::os::unix::fs::symlink(&f.target, &link_root).unwrap();
        let err = Walker::bind_roots(
            RootGatePolicy {
                refuse_lane: None,
                prune_lane: None,
            },
            &f.original,
            vec![LaneSpec::new(&link_root)],
        )
        .unwrap_err();
        assert!(matches!(
            err,
            WalkerError::Observe(crate::Error::NotDirectory { .. })
        ));
    }
}

/// Test 4: Uncommitted `GroupVisit` drop semantics + `fail_lane` postorder `Step::Cleanup`
/// (including `was_visited == false` pre-opened sibling unwinding + secondary cleanup error)
/// + `abort_all` + `Finish::fail_finalization`.
#[test]
fn uncommitted_drop_and_postorder_cleanup_including_unvisited_siblings_and_finish_failure() {
    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    fs::create_dir(&target_b).unwrap();
    for d in ["a", "b"] {
        f.both_dir(d);
        fs::create_dir(target_b.join(d)).unwrap();
        file(&f.original.join(d).join("leaf"), b"v");
        file(&f.target.join(d).join("leaf"), b"v");
        file(&target_b.join(d).join("leaf"), b"v");
    }

    // 4a + 4b: Uncommitted drop at root, then fail Lane 0 inside "a" while "b" is a
    //          pre-opened pending sibling (`was_visited == false`), while Lane 1 finishes cleanly!
    let mut walker = Walker::bind_roots(
        ObserveAll::paired_only(),
        &f.original,
        vec![
            LaneSpec::with_state(&f.target, "root-state-0".to_string(), 0usize),
            LaneSpec::with_state(&target_b, "root-state-1".to_string(), 0usize),
        ],
    )
    .unwrap();

    // Drop root GroupVisit without committing!
    {
        let Some(Step::Group(visit)) = walker.next_step().unwrap() else {
            panic!("expected root group");
        };
        assert_eq!(visit.relative(), Path::new(""));
        assert_eq!(visit.metrics().active_live_batches, 1);
        // drop without commit!
    }
    let after_drop = walker.metrics();
    assert_eq!(
        after_drop.active_live_batches, 0,
        "uncommitted drop must release live slab"
    );
    assert_eq!(after_drop.uncommitted_drops, 1);
    assert_eq!(after_drop.groups_committed, 0);
    assert_eq!(after_drop.finishes_emitted, 0);

    let mut cleanups_0: Vec<(PathBuf, bool, String)> = Vec::new();
    let mut finishes_0: Vec<PathBuf> = Vec::new();
    let mut finishes_1: Vec<PathBuf> = Vec::new();

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(mut visit) => {
                let rel = visit.relative().to_path_buf();
                if rel == Path::new("") {
                    // Commit both siblings "a" and "b" with pre-opened FrameState!
                    let mut plan = CommitPlan::default();
                    for lane in visit.participating_lanes() {
                        plan.lanes.push(LaneCommit {
                            lane,
                            child_descents: vec![
                                ChildChoice {
                                    name: OsString::from("a"),
                                    sides: Sides::BOTH,
                                    context: (),
                                    state: format!("preopened-a-{lane}"),
                                    acc: 1,
                                },
                                ChildChoice {
                                    name: OsString::from("b"),
                                    sides: Sides::BOTH,
                                    context: (),
                                    state: format!("preopened-b-{lane}"),
                                    acc: 2,
                                },
                            ],
                            extra_pruned_children: 0,
                        });
                    }
                    visit.commit(plan);
                } else if rel == Path::new("a") {
                    // Fail Lane 0 during "a"; Lane 1 remains healthy!
                    visit.fail_lane(0, LaneError::new("apply", "a", "simulated failure in a"), 1);
                    visit.commit(CommitPlan {
                        lanes: vec![LaneCommit {
                            lane: 1,
                            child_descents: Vec::new(),
                            extra_pruned_children: 0,
                        }],
                    });
                } else {
                    visit.commit(CommitPlan::default());
                }
            }
            Step::Finish(finish) => {
                if finish.lane == 0 {
                    finishes_0.push(finish.relative);
                } else {
                    finishes_1.push(finish.relative);
                }
            }
            Step::Cleanup(cleanup) => {
                assert_eq!(cleanup.lane, 0);
                let rel = cleanup.relative.clone();
                let was_visited = cleanup.was_visited;
                let state = cleanup.state.clone();
                cleanups_0.push((rel.clone(), was_visited, state));
                if rel == Path::new("a") {
                    cleanup.finish(
                        Some(LaneError::new("cleanup", "a", "secondary cleanup error")),
                        Some(2),
                    );
                } else {
                    cleanup.finish(None, None);
                }
            }
        }
    }

    // Lane 0 MUST receive ZERO Finishes and strict postorder Cleanup including unvisited sibling "b"!
    assert!(
        finishes_0.is_empty(),
        "failed lane must never receive Finish"
    );
    assert_eq!(
        cleanups_0,
        vec![
            (PathBuf::from("a"), true, "preopened-a-0".to_string()),
            (PathBuf::from("b"), false, "preopened-b-0".to_string()),
            (PathBuf::new(), true, "root-state-0".to_string()),
        ]
    );
    match walker.lane_outcome(0).unwrap() {
        LaneOutcome::Failed {
            primary,
            secondary_cleanup,
            visible_completed,
        } => {
            assert_eq!(primary.stage, "apply");
            assert_eq!(secondary_cleanup.len(), 1);
            assert_eq!(secondary_cleanup[0].stage, "cleanup");
            assert_eq!(*visible_completed, 2);
        }
        other => panic!("expected Failed outcome for Lane 0, got {other:?}"),
    }
    // Lane 1 completes independently!
    assert_eq!(walker.lane_outcome(1), Some(&LaneOutcome::Completed));
    assert_eq!(
        finishes_1,
        vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::new()]
    );

    // 4c: Soft `abort_all` unwinds all open frames for both lanes via `Step::Cleanup`.
    let mut walker2 = Walker::bind_roots(
        ObserveAll::paired_only(),
        &f.original,
        vec![LaneSpec::new(&f.target), LaneSpec::new(&target_b)],
    )
    .unwrap();
    // Commit root so "a" and "b" are pending, then enter "a" and drop uncommitted before abort_all.
    if let Some(Step::Group(visit)) = walker2.next_step().unwrap() {
        visit.commit_default();
    }
    if let Some(Step::Group(visit)) = walker2.next_step().unwrap() {
        assert_eq!(visit.relative(), Path::new("a"));
        drop(visit);
    }
    walker2.abort_all("operator stop");
    let mut abort_cleanups = Vec::new();
    while let Some(step) = walker2.next_step().unwrap() {
        match step {
            Step::Cleanup(c) => abort_cleanups.push((c.lane, c.relative, c.was_visited)),
            Step::Group(_) | Step::Finish(_) => panic!("abort_all must emit only Cleanup steps"),
        }
    }
    assert_eq!(
        abort_cleanups,
        vec![
            (0, PathBuf::from("a"), true),
            (0, PathBuf::from("b"), false),
            (0, PathBuf::new(), true),
            (1, PathBuf::from("a"), true),
            (1, PathBuf::from("b"), false),
            (1, PathBuf::new(), true),
        ]
    );
    for lane_id in [0, 1] {
        match walker2.lane_outcome(lane_id) {
            Some(LaneOutcome::Failed { primary, .. }) => {
                assert!(
                    primary.is_abort(),
                    "abort_all lane {lane_id} error must report is_abort() == true"
                );
            }
            other => panic!("expected Failed outcome for aborted lane {lane_id}, got {other:?}"),
        }
    }
    assert!(LaneError::new("abort_all", "", "stop").is_abort());
    assert!(LaneError::new("abort_lane", "a", "stop").is_abort());
    assert!(!LaneError::new("apply", "a", "io error").is_abort());
    assert!(!LaneError::new("finalize", "a", "chmod failed").is_abort());

    // 4d: `Finish::fail_finalization` unwinds remaining open ancestors via Cleanup (no parent Finish!).
    let mut walker3 = Walker::bind_roots(
        ObserveAll::paired_only(),
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();
    let mut finishes_3 = Vec::new();
    let mut cleanups_3 = Vec::new();
    while let Some(step) = walker3.next_step().unwrap() {
        match step {
            Step::Group(visit) => visit.commit_default(),
            Step::Finish(mut finish) => {
                finishes_3.push(finish.relative.clone());
                if finish.relative == Path::new("a") {
                    finish.fail_finalization(
                        LaneError::new("finalize", "a", "chmod/publish failed"),
                        0,
                    );
                }
            }
            Step::Cleanup(cleanup) => {
                cleanups_3.push((cleanup.relative, cleanup.was_visited));
            }
        }
    }
    assert_eq!(finishes_3, vec![PathBuf::from("a")]);
    assert_eq!(
        cleanups_3,
        vec![(PathBuf::from("b"), false), (PathBuf::new(), true)],
        "failed Finish must unwind pending sibling and parent via Cleanup, never Finish parent"
    );
}

/// Test 5: Wide directory (250 sibling subdirectories) asserting live active-ancestry
/// `AdmittedRoute` peak stays O(depth) (`<= 4`), NOT `250+`!
#[test]
fn wide_directory_active_ancestry_route_peak_stays_o_depth() {
    let f = Fixture::new();
    const SIBLINGS: usize = 250;
    for i in 0..SIBLINGS {
        f.both_dir(format!("d{i:03}"));
    }

    let mut walker = Walker::bind_roots(
        ObserveAll::paired_only(),
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();
    let root_checks = walker.metrics().route_checks;

    let mut visited = 0usize;
    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                visited += 1;
                let m = visit.metrics();
                assert!(
                    m.active_route_nodes <= 4,
                    "live active routes must stay O(depth) <= 4, got {}",
                    m.active_route_nodes
                );
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(c) => panic!("unexpected cleanup: {:?}", c.primary_error),
        }
    }

    let m = walker.metrics();
    assert_eq!(visited, SIBLINGS + 1);
    assert_eq!(m.finishes_emitted, SIBLINGS + 1);
    assert_eq!(
        m.peak_route_nodes, 4,
        "depth 2 paired walk must peak at 4 routes, not 250+"
    );
    assert_eq!(m.active_route_nodes, 0, "all routes drop on pop");
    assert_eq!(m.peak_live_batches, 1);
    assert_eq!(m.active_live_batches, 0);
    // Each of the 250 child directories verifies strictly 1 component per side (2 checks/child)!
    assert_eq!(
        m.route_checks - root_checks,
        (SIBLINGS * 2) as u64,
        "each entered child must check only 1 new component per side"
    );
}

/// Test 7: Manifest `DeclaredExact` + `TargetCensus` with `SourceObservation::NotRequested`
/// (ZERO donor lookups on unrequested entries).
#[test]
fn manifest_declared_exact_and_target_census_respect_not_requested() {
    let f = Fixture::new();
    let ts = timestamp();
    f.both_file("keep.txt", b"same");
    set_time(&f.original.join("keep.txt"), ts);
    set_time(&f.target.join("keep.txt"), ts);
    file(&f.original.join("update.txt"), b"new-body");
    file(&f.target.join("update.txt"), b"old");
    // Present on BOTH sides, but marked `source_requested: false` (owned-obsolete leaf):
    // Walker MUST NOT stat donor `obsolete.txt`!
    file(
        &f.original.join("obsolete.txt"),
        b"donor-must-not-be-touched",
    );
    file(&f.target.join("obsolete.txt"), b"obsolete");
    // Unlisted files on both sides must NEVER be seen or stat'd!
    file(&f.original.join("unlisted_src.txt"), b"hidden");
    file(&f.target.join("unlisted_tgt.txt"), b"hidden");
    // Obsolete target directory scanned via TargetCensus (0 donor syscalls!).
    fs::create_dir_all(f.target.join("obsolete_dir")).unwrap();
    file(&f.target.join("obsolete_dir/child_a"), b"a");
    file(&f.target.join("obsolete_dir/child_b"), b"b");

    struct ManifestPolicy;
    impl ObservationPolicy for ManifestPolicy {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            let mut decision = ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands {
                    source: Demand {
                        attributes: matches!(
                            input.source_kind,
                            SourceObservation::Observed(Available::Present(_))
                        ),
                        literal_link: false,
                        xattrs: None,
                    },
                    target: Demand {
                        attributes: matches!(input.target_kind, Available::Present(_)),
                        literal_link: false,
                        xattrs: None,
                    },
                },
            );
            if input.name == "obsolete_dir"
                && input.target_kind == Available::Present(Kind::Directory)
            {
                decision = decision.with_descent(Sides::TARGET_ONLY, ());
            }
            Ok(decision)
        }
    }

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Exact(vec![
            DeclaredEntry {
                name: OsString::from("keep.txt"),
                source_requested: true,
                target_requested: true,
            },
            DeclaredEntry {
                name: OsString::from("update.txt"),
                source_requested: true,
                target_requested: true,
            },
            DeclaredEntry {
                name: OsString::from("obsolete.txt"),
                source_requested: false,
                target_requested: true,
            },
            DeclaredEntry {
                name: OsString::from("obsolete_dir"),
                source_requested: false,
                target_requested: true,
            },
        ]),
    );
    manifest.insert(
        PathBuf::from("obsolete_dir"),
        DeclaredDirectory::TargetCensus,
    );

    let config = WalkerConfig {
        input: DirectoryInput::manifest(manifest),
        ..WalkerConfig::default()
    };
    let mut walker = Walker::bind_roots_with_config(
        ManifestPolicy,
        &f.original,
        vec![LaneSpec::new(&f.target)],
        config,
    )
    .unwrap();

    type SeenEntry = (
        SourceObservation<Available<Kind>>,
        Available<Kind>,
        Comparison,
    );
    let mut seen: BTreeMap<PathBuf, SeenEntry> = BTreeMap::new();
    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                let lane = visit.lane(0).unwrap();
                for e in lane.entries() {
                    seen.insert(
                        e.rel.to_path_buf(),
                        (e.source_kind(), e.target_kind(), e.comparison),
                    );
                }
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(c) => panic!("unexpected cleanup: {:?}", c.primary_error),
        }
    }

    assert!(!seen.contains_key(Path::new("unlisted_src.txt")));
    assert!(!seen.contains_key(Path::new("unlisted_tgt.txt")));
    assert_eq!(
        seen[Path::new("keep.txt")],
        (
            SourceObservation::Observed(Available::Present(Kind::File)),
            Available::Present(Kind::File),
            Comparison::Equal,
        )
    );
    assert_eq!(
        seen[Path::new("update.txt")],
        (
            SourceObservation::Observed(Available::Present(Kind::File)),
            Available::Present(Kind::File),
            Comparison::Different,
        )
    );
    assert_eq!(
        seen[Path::new("obsolete.txt")],
        (
            SourceObservation::NotRequested,
            Available::Present(Kind::File),
            Comparison::NotAssessed,
        ),
        "SourceObservation::NotRequested must NEVER convert into Absent"
    );
    assert_eq!(
        seen[Path::new("obsolete_dir/child_a")],
        (
            SourceObservation::NotRequested,
            Available::Present(Kind::File),
            Comparison::NotAssessed,
        )
    );
    assert_eq!(
        seen[Path::new("obsolete_dir/child_b")],
        (
            SourceObservation::NotRequested,
            Available::Present(Kind::File),
            Comparison::NotAssessed,
        )
    );

    let m = walker.metrics();
    assert_eq!(
        m.observation.donor_listings, 0,
        "0 donor listings for Exact + TargetCensus"
    );
    assert_eq!(
        m.observation.target_listings, 1,
        "only obsolete_dir TargetCensus lists target"
    );
    assert_eq!(
        m.observation.donor_metadata_acquisitions, 2,
        "strictly 2 donor lookups (keep.txt + update.txt); ZERO on obsolete.txt, obsolete_dir, or census children"
    );
}

/// Test 8: Future-JW monorepo `ObservationPolicy` (`Search` -> `SelectedMirror`,
/// zero stats on `.jj`/`.git`/`src`/`README.md` via borrowed `names()`).
#[test]
fn future_jw_monorepo_policy_zero_stats_on_pruned_vcs_and_source_subtrees() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    enum OrdinaryRegion {
        Search,
        SelectedMirror { root_id: PathBuf },
    }

    struct JwMonorepoPolicy;

    impl ObservationPolicy for JwMonorepoPolicy {
        type Context = OrdinaryRegion;

        fn bind_root(
            &self,
            root: RootBinding<'_>,
        ) -> Result<RootAdmission<OrdinaryRegion>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: OrdinaryRegion::Search,
                sides: Sides {
                    source: root.source_kind == Some(Kind::Directory),
                    target: root.target_kind == Some(Kind::Directory),
                },
            })
        }

        fn names(
            &self,
            ctx: &OrdinaryRegion,
            parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            match ctx {
                OrdinaryRegion::Search => {
                    // Strictly borrowed `&OsStr` pruning — ZERO PathBuf allocations, ZERO stats!
                    if name == ".jj" || name == ".git" || name == "src" || name == "README.md" {
                        return NameAdmission::Prune;
                    }
                    // Only descend `packages` or select `node_modules` / `cache`.
                    let allowed = if parent.as_os_str().is_empty() {
                        name == "packages" || name == "cache"
                    } else if parent == Path::new("packages") {
                        true // package dirs like `app`, `empty_pkg`
                    } else {
                        name == "node_modules"
                    };
                    if allowed {
                        NameAdmission::Observe
                    } else {
                        NameAdmission::Prune
                    }
                }
                OrdinaryRegion::SelectedMirror { .. } => NameAdmission::Observe,
            }
        }

        fn shape(
            &self,
            ctx: &OrdinaryRegion,
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<OrdinaryRegion>, PolicyError> {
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
                OrdinaryRegion::Search => {
                    if input.name == "node_modules" || input.name == "cache" {
                        let root_id = if input.parent_rel.as_os_str().is_empty() {
                            PathBuf::from(input.name)
                        } else {
                            input.parent_rel.join(input.name)
                        };
                        let mut d = ShapeDecision::compare(
                            ComparisonRecipe::stat_key(),
                            SideDemands {
                                source: Demand {
                                    attributes: src_present,
                                    literal_link: false,
                                    xattrs: None,
                                },
                                target: Demand {
                                    attributes: tgt_present,
                                    literal_link: false,
                                    xattrs: None,
                                },
                            },
                        );
                        if src_dir || tgt_dir {
                            d = d.with_descent(
                                Sides {
                                    source: src_dir,
                                    target: tgt_dir,
                                },
                                OrdinaryRegion::SelectedMirror { root_id },
                            );
                        }
                        Ok(d)
                    } else if src_dir || tgt_dir {
                        // Search interior: descend without selecting files.
                        Ok(ShapeDecision::omit().with_descent(
                            Sides {
                                source: src_dir,
                                target: tgt_dir,
                            },
                            OrdinaryRegion::Search,
                        ))
                    } else {
                        Ok(ShapeDecision::omit())
                    }
                }
                OrdinaryRegion::SelectedMirror { root_id } => {
                    let mut d = ShapeDecision::compare(
                        ComparisonRecipe::stat_key(),
                        SideDemands {
                            source: Demand {
                                attributes: src_present,
                                literal_link: false,
                                xattrs: None,
                            },
                            target: Demand {
                                attributes: tgt_present,
                                literal_link: false,
                                xattrs: None,
                            },
                        },
                    );
                    if src_dir || tgt_dir {
                        d = d.with_descent(
                            Sides {
                                source: src_dir,
                                target: tgt_dir,
                            },
                            OrdinaryRegion::SelectedMirror {
                                root_id: root_id.clone(),
                            },
                        );
                    }
                    Ok(d)
                }
            }
        }
    }

    let f = Fixture::new();
    let ts = timestamp();
    // VCS + tracked source subtrees that MUST incur 0 stats!
    fs::create_dir_all(f.original.join(".jj/repo/store")).unwrap();
    file(&f.original.join(".jj/repo/store/huge"), b"vcs");
    fs::create_dir_all(f.original.join(".git/objects")).unwrap();
    file(&f.original.join(".git/objects/pack"), b"git");
    fs::create_dir_all(f.original.join("src")).unwrap();
    file(&f.original.join("src/main.rs"), b"fn main() {}");
    file(&f.original.join("src/lib.rs"), b"pub fn lib() {}");

    // Empty package (no node_modules; README.md pruned pre-stat!).
    fs::create_dir_all(f.original.join("packages/empty_pkg")).unwrap();
    file(&f.original.join("packages/empty_pkg/README.md"), b"readme");

    // App package with ignored node_modules (source-only on target) + tracked src/ (pruned!).
    fs::create_dir_all(f.original.join("packages/app/src")).unwrap();
    file(&f.original.join("packages/app/src/index.ts"), b"ts");
    fs::create_dir_all(f.original.join("packages/app/node_modules/pkg")).unwrap();
    file(
        &f.original.join("packages/app/node_modules/pkg/index.js"),
        b"module.exports = 1;",
    );

    // Cache paired on both sides (`unchanged.bin` equal, `changed.bin` different).
    f.both_dir("cache");
    f.both_file("cache/unchanged.bin", b"same-payload");
    set_time(&f.original.join("cache/unchanged.bin"), ts);
    set_time(&f.target.join("cache/unchanged.bin"), ts);
    file(&f.original.join("cache/changed.bin"), b"new-payload");
    file(&f.target.join("cache/changed.bin"), b"old");

    let mut walker = Walker::bind_roots(
        JwMonorepoPolicy,
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();

    let mut observed_selected: Vec<(PathBuf, PathBuf, Comparison)> = Vec::new();
    let mut visited_dirs: Vec<PathBuf> = Vec::new();

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                visited_dirs.push(visit.relative().to_path_buf());
                let lane = visit.lane(0).unwrap();
                if let OrdinaryRegion::SelectedMirror { root_id } = lane.context() {
                    for e in lane.entries() {
                        observed_selected.push((
                            root_id.clone(),
                            e.rel.to_path_buf(),
                            e.comparison,
                        ));
                    }
                }
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(c) => panic!("unexpected cleanup: {:?}", c.primary_error),
        }
    }

    // Pruned subtrees were NEVER entered!
    assert!(
        !visited_dirs
            .iter()
            .any(|p| p.starts_with(".jj") || p.starts_with(".git") || p.starts_with("src"))
    );
    assert!(
        !visited_dirs
            .iter()
            .any(|p| p == Path::new("packages/app/src"))
    );

    // Selected entries verified:
    assert!(observed_selected.contains(&(
        PathBuf::from("cache"),
        PathBuf::from("cache/unchanged.bin"),
        Comparison::Equal,
    )));
    assert!(observed_selected.contains(&(
        PathBuf::from("cache"),
        PathBuf::from("cache/changed.bin"),
        Comparison::Different,
    )));
    assert!(observed_selected.contains(&(
        PathBuf::from("packages/app/node_modules"),
        PathBuf::from("packages/app/node_modules/pkg/index.js"),
        Comparison::Different,
    )));

    // Verify ZERO stats occurred on `.jj`, `.git`, `src`, `packages/app/src`, `packages/empty_pkg/README.md`!
    // Admitted donor entries across the whole walk:
    //   "" -> cache, packages (2)
    //   "cache" -> changed.bin, unchanged.bin (2)
    //   "packages" -> app, empty_pkg (2)
    //   "packages/app" -> node_modules (1)
    //   "packages/app/node_modules" -> pkg (1)
    //   "packages/app/node_modules/pkg" -> index.js (1)
    //   "packages/empty_pkg" -> (0 admitted! README.md pruned!)
    // Total admitted donor entries = 9.
    let m = walker.metrics();
    assert!(
        m.observation.donor_metadata_acquisitions <= 9,
        "expected <= 9 donor stats (zero on pruned .jj/.git/src/README.md), got {}",
        m.observation.donor_metadata_acquisitions
    );
    assert!(
        m.observation.target_metadata_acquisitions <= 3,
        "expected <= 3 target stats (cache + 2 files; zero on source-only packages/node_modules), got {}",
        m.observation.target_metadata_acquisitions
    );
    assert_eq!(m.peak_live_batches, 1);
    assert_eq!(m.active_live_batches, 0);
    assert_eq!(m.active_route_nodes, 0);
}

/// Test 9: `Walker::resume_from_snapshot` chains `AdmittedRoute` parent pointers across
/// nested resumed frames so parent invalidation under `RevalidateOnChildMutation`
/// propagates to already-open resumed children.
#[test]
fn resume_from_snapshot_chains_admitted_route_parents_and_propagates_invalidation() {
    use diff_dirs_tree_inspect::RouteValidation;

    let f = Fixture::new();
    f.both_dir("a");
    f.both_dir("a/b");
    f.both_dir("a/b/c");
    f.both_file("a/b/c/leaf.txt", b"payload");

    let cfg = WalkerConfig {
        route_validation: RouteValidation::RevalidateOnChildMutation,
        ..WalkerConfig::default()
    };

    // Walk down through `""` and `"a"` so stack holds `["", "a", "a/b"]` (with `"a/b"` unvisited).
    let mut walker = Walker::bind_roots_with_config(
        ObserveAll::paired_only(),
        &f.original,
        vec![LaneSpec::new(&f.target)],
        cfg.clone(),
    )
    .unwrap();

    // Visit `""` -> commits pending child `"a"`.
    match walker.next_step().unwrap() {
        Some(Step::Group(visit)) => {
            assert_eq!(visit.relative(), Path::new(""));
            visit.commit_default();
        }
        _ => panic!("expected root group"),
    }
    // Visit `"a"` -> commits pending child `"a/b"`.
    match walker.next_step().unwrap() {
        Some(Step::Group(visit)) => {
            assert_eq!(visit.relative(), Path::new("a"));
            visit.commit_default();
        }
        _ => panic!("expected group a"),
    }
    // Enter `"a/b"` and drop uncommitted so stack has `["", "a", "a/b"]`!
    match walker.next_step().unwrap() {
        Some(Step::Group(visit)) => {
            assert_eq!(visit.relative(), Path::new("a/b"));
            drop(visit);
        }
        _ => panic!("expected group a/b"),
    }

    let snap_frames = walker.snapshot_frames();
    assert_eq!(
        snap_frames.len(),
        3,
        "expected 3 nested open frames: '', 'a', 'a/b'"
    );
    let outcomes = walker.outcomes().to_vec();

    // Resume in a fresh Walker with `RouteValidation::RevalidateOnChildMutation`.
    let mut resumed = Walker::resume_from_snapshot(
        ObserveAll::paired_only(),
        &f.original,
        vec![f.target.clone()],
        outcomes,
        snap_frames,
        |_lane, _rel, _sides, _ctx| (),
        |_lane, _rel| (),
        cfg,
    )
    .unwrap();

    let checks_after_resume = resumed.metrics().route_checks;

    // Next step presents `"a/b"` with chained parent routes `"" -> "a" -> "a/b"`.
    match resumed.next_step().unwrap() {
        Some(Step::Group(visit)) => {
            assert_eq!(visit.relative(), Path::new("a/b"));
            let src_route = visit.source_route().expect("resumed source route").clone();
            let tgt_route = visit.target_route(0).expect("resumed target route").clone();

            assert_eq!(
                src_route.depth(),
                3,
                "source route must chain through root -> a -> a/b"
            );
            assert_eq!(
                tgt_route.depth(),
                3,
                "target route must chain through root -> a -> a/b"
            );

            let tgt_parent = tgt_route.parent().expect("a/b must have parent 'a'");
            assert_eq!(tgt_parent.relative(), Path::new("a"));
            let tgt_root = tgt_parent.parent().expect("'a' must have root parent ''");
            assert_eq!(tgt_root.relative(), Path::new(""));
            assert!(tgt_route.is_route_valid());

            // Invalidate the resumed grandparent `""` via `note_child_mutation()`:
            // under `RevalidateOnChildMutation`, invalidation MUST propagate down to `"a/b"`!
            tgt_root.note_child_mutation();
            assert!(!tgt_root.is_route_valid());
            assert!(
                !tgt_parent.is_route_valid(),
                "invalidation must propagate to resumed child 'a'"
            );
            assert!(
                !tgt_route.is_route_valid(),
                "invalidation must propagate to resumed grandchild 'a/b'"
            );

            visit.commit_default();
        }
        _ => panic!("expected resumed group a/b"),
    }

    // Entering `"a/b/c"` after target parent invalidation MUST re-verify full target ancestry
    // (more than 1 target check + 1 source check)!
    match resumed.next_step().unwrap() {
        Some(Step::Group(visit)) => {
            assert_eq!(visit.relative(), Path::new("a/b/c"));
            let checks_after_c = visit.metrics().route_checks;
            assert!(
                checks_after_c - checks_after_resume > 2,
                "invalidated resumed ancestor must force full ancestry re-verification on child entry (delta = {})",
                checks_after_c - checks_after_resume
            );
            assert!(visit.target_route(0).unwrap().is_route_valid());
            visit.commit_default();
        }
        _ => panic!("expected group a/b/c"),
    }

    // Drain remaining finishes cleanly.
    let mut finishes = Vec::new();
    while let Some(step) = resumed.next_step().unwrap() {
        match step {
            Step::Finish(fin) => finishes.push(fin.relative),
            Step::Group(_) | Step::Cleanup(_) => panic!("unexpected step while draining"),
        }
    }
    assert_eq!(
        finishes,
        vec![
            PathBuf::from("a/b/c"),
            PathBuf::from("a/b"),
            PathBuf::from("a"),
            PathBuf::new(),
        ]
    );
    assert_eq!(resumed.outcomes(), &[LaneOutcome::Completed]);
}

/// Slice 4.3 Witness 1: Sequential `Walker` vs. `Frontier`-prefetched `Walker` across
/// `(J=1, K=0)`, `(J=4, K=0)`, `(J=1, K=4)`, `(J=4, K=4)` produce IDENTICAL DFS `Step::Group`,
/// `Step::Finish`, `Coverage`, `Step::Cleanup`, and counts across wide dirs, deep narrow trees,
/// pruned subtrees, and error-drain cases while enforcing hard `J`, `K`, and `K + 1` bounds!
#[cfg(feature = "parallel")]
#[test]
fn slice4_walker_prefetch_parity_and_hard_bounds_across_shapes() {
    use std::num::NonZeroUsize;
    use std::sync::Arc;

    use crate::{Coverage, ParallelLimits};

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Trace {
        groups: Vec<(PathBuf, usize, usize, usize)>,
        finishes: Vec<(usize, PathBuf, Coverage)>,
        cleanups: Vec<(usize, PathBuf, bool)>,
        outcomes: Vec<LaneOutcome>,
    }

    fn run_walk<P: ObservationPolicy<Context = ()>>(
        policy: P,
        src: &Path,
        targets: &[&Path],
        config: WalkerConfig,
        skip_clean_dir: Option<&Path>,
    ) -> (Trace, crate::WalkerMetrics) {
        let specs = targets.iter().map(|t| LaneSpec::new(*t)).collect();
        let mut walker = Walker::bind_roots_with_config(policy, src, specs, config).unwrap();
        let mut trace = Trace {
            groups: Vec::new(),
            finishes: Vec::new(),
            cleanups: Vec::new(),
            outcomes: Vec::new(),
        };
        while let Some(step) = walker.next_step().unwrap() {
            match step {
                Step::Group(visit) => {
                    assert_eq!(visit.metrics().active_live_batches, 1);
                    let rel = visit.relative().to_path_buf();
                    let mut eq = 0usize;
                    let mut diff = 0usize;
                    let mut entries = 0usize;
                    for lane_id in visit.participating_lanes() {
                        if let Some(obs) = visit.lane(lane_id) {
                            entries += obs.len();
                            for idx in 0..obs.len() {
                                match obs.entry_summary(idx).comparison {
                                    Comparison::Equal => eq += 1,
                                    Comparison::Different => diff += 1,
                                    _ => {}
                                }
                            }
                        }
                    }
                    trace.groups.push((rel.clone(), entries, eq, diff));
                    if let Some(skip) = skip_clean_dir {
                        let mut plan = CommitPlan::default();
                        for lane_id in visit.participating_lanes() {
                            let obs = visit.lane(lane_id).unwrap();
                            let mut descents = Vec::new();
                            let mut extra_pruned = 0usize;
                            for i in 0..obs.len() {
                                if let Some(d) = obs.default_descent(i) {
                                    let entry = obs.entry(i);
                                    if entry.rel == skip {
                                        extra_pruned += 1;
                                        continue;
                                    }
                                    descents.push(ChildChoice {
                                        name: entry.name.to_os_string(),
                                        sides: d.sides,
                                        context: d.context,
                                        state: (),
                                        acc: (),
                                    });
                                }
                            }
                            plan.lanes.push(LaneCommit {
                                lane: lane_id,
                                child_descents: descents,
                                extra_pruned_children: extra_pruned,
                            });
                        }
                        visit.commit(plan);
                    } else {
                        visit.commit_default();
                    }
                }
                Step::Finish(fin) => {
                    trace.finishes.push((fin.lane, fin.relative, fin.coverage));
                }
                Step::Cleanup(c) => {
                    trace.cleanups.push((c.lane, c.relative, c.was_visited));
                }
            }
        }
        trace.outcomes = walker.outcomes().to_vec();
        let metrics = walker.metrics();
        assert_eq!(metrics.active_live_batches, 0);
        assert!(metrics.peak_live_batches <= 1);
        (trace, metrics)
    }

    let pool = Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap(),
    );
    let limit_cases = [(1usize, 0usize), (4, 0), (1, 4), (4, 4)];

    // --- Shape A: Wide clean directory (40 sibling subdirs x 4 files) ---
    let f_wide = Fixture::new();
    for d in 0..40 {
        let sub = format!("pkg-{d:03}");
        f_wide.both_dir(&sub);
        for i in 0..4 {
            f_wide.both_file(format!("{sub}/f-{i}.txt"), b"equal-payload");
        }
    }
    let (seq_wide, seq_wide_m) = run_walk(
        ObserveAll::paired_only(),
        &f_wide.original,
        &[&f_wide.target],
        WalkerConfig::default(),
        None,
    );
    for (j, k) in limit_cases {
        let limits = ParallelLimits::new(NonZeroUsize::new(j).unwrap(), k);
        let cfg = WalkerConfig::default().with_prefetch_in_pool(limits, Arc::clone(&pool));
        let (par_wide, m) = run_walk(
            ObserveAll::paired_only(),
            &f_wide.original,
            &[&f_wide.target],
            cfg,
            None,
        );
        assert_eq!(par_wide, seq_wide, "wide parity mismatch for J={j}, K={k}");
        assert!(
            m.prefetch.peak_outstanding <= j,
            "J={j}, K={k}: peak_outstanding={}",
            m.prefetch.peak_outstanding
        );
        assert!(
            m.prefetch.peak_speculative <= k,
            "J={j}, K={k}: peak_speculative={}",
            m.prefetch.peak_speculative
        );
        assert!(
            m.prefetch.peak_buffered <= k + 1,
            "J={j}, K={k}: peak_buffered={}",
            m.prefetch.peak_buffered
        );
        assert_eq!(
            m.observation.donor_listings, seq_wide_m.observation.donor_listings,
            "zero duplicate donor listings"
        );
        assert_eq!(
            m.route_checks, seq_wide_m.route_checks,
            "zero duplicate route checks"
        );
        if k == 0 {
            assert!(
                m.prefetch.demand_reserve_uses >= 1,
                "K=0 MUST exercise demand reserve without deadlock"
            );
        } else {
            assert!(
                m.prefetch.cache_hits > 0,
                "K={k} MUST deliver prefetched cache hits"
            );
        }
    }

    // --- Shape B: Deep narrow tree (12 levels deep + clean side branches) ---
    let f_deep = Fixture::new();
    let mut cur = PathBuf::new();
    for depth in 0..12 {
        cur.push(format!("lvl-{depth:02}"));
        f_deep.both_dir(cur.to_str().unwrap());
        f_deep.both_file(format!("{}/leaf.txt", cur.display()), b"deep-leaf");
        let side = cur.join("side");
        f_deep.both_dir(side.to_str().unwrap());
        f_deep.both_file(format!("{}/s.txt", side.display()), b"side");
    }
    let (seq_deep, _) = run_walk(
        ObserveAll::paired_only(),
        &f_deep.original,
        &[&f_deep.target],
        WalkerConfig::default(),
        None,
    );
    for (j, k) in limit_cases {
        let limits = ParallelLimits::new(NonZeroUsize::new(j).unwrap(), k);
        let cfg = WalkerConfig::default().with_prefetch_in_pool(limits, Arc::clone(&pool));
        let (par_deep, m) = run_walk(
            ObserveAll::paired_only(),
            &f_deep.original,
            &[&f_deep.target],
            cfg,
            None,
        );
        assert_eq!(par_deep, seq_deep, "deep parity mismatch for J={j}, K={k}");
        assert!(m.prefetch.peak_outstanding <= j);
        assert!(m.prefetch.peak_speculative <= k);
        assert!(m.prefetch.peak_buffered <= k + 1);
    }

    // --- Shape C: Consumer commit-override pruning on a clean subtree ---
    let (seq_pruned, _) = run_walk(
        ObserveAll::paired_only(),
        &f_wide.original,
        &[&f_wide.target],
        WalkerConfig::default(),
        Some(Path::new("pkg-005")),
    );
    for (j, k) in limit_cases {
        let limits = ParallelLimits::new(NonZeroUsize::new(j).unwrap(), k);
        let cfg = WalkerConfig::default().with_prefetch_in_pool(limits, Arc::clone(&pool));
        let (par_pruned, m) = run_walk(
            ObserveAll::paired_only(),
            &f_wide.original,
            &[&f_wide.target],
            cfg,
            Some(Path::new("pkg-005")),
        );
        assert_eq!(
            par_pruned, seq_pruned,
            "pruned parity mismatch for J={j}, K={k}"
        );
        assert!(m.prefetch.peak_outstanding <= j);
        assert!(m.prefetch.peak_speculative <= k);
        assert!(m.prefetch.peak_buffered <= k + 1);
    }

    // --- Shape D: Error-drain multi-lane parity (Lane 0 fails in `pkg-003`, Lane 1 completes!) ---
    struct FailLane0AtPkg003;
    impl ObservationPolicy for FailLane0AtPkg003 {
        type Context = ();
        fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::paired_only().bind_root(r)
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            if input.lane == 0 && input.parent_rel == Path::new("pkg-003") {
                return Err(PolicyError::new("boom in pkg-003 lane 0"));
            }
            ObserveAll::paired_only().shape(ctx, input)
        }
    }
    let f_err = Fixture::new();
    let target_b = f_err.root.join("target-b");
    fs::create_dir(&target_b).unwrap();
    for d in 0..16 {
        let sub = format!("pkg-{d:03}");
        f_err.both_dir(&sub);
        fs::create_dir(target_b.join(&sub)).unwrap();
        f_err.both_file(format!("{sub}/f.txt"), b"v");
        file(&target_b.join(&sub).join("f.txt"), b"v");
        set_time(&target_b.join(&sub).join("f.txt"), timestamp());
        set_time(&f_err.original.join(&sub).join("f.txt"), timestamp());
        set_time(&f_err.target.join(&sub).join("f.txt"), timestamp());
    }
    let (seq_err, _) = run_walk(
        FailLane0AtPkg003,
        &f_err.original,
        &[&f_err.target, &target_b],
        WalkerConfig::default(),
        None,
    );
    for (j, k) in limit_cases {
        let limits = ParallelLimits::new(NonZeroUsize::new(j).unwrap(), k);
        let cfg = WalkerConfig::default().with_prefetch_in_pool(limits, Arc::clone(&pool));
        let (par_err, m) = run_walk(
            FailLane0AtPkg003,
            &f_err.original,
            &[&f_err.target, &target_b],
            cfg,
            None,
        );
        assert_eq!(
            par_err, seq_err,
            "error-drain parity mismatch for J={j}, K={k}"
        );
        assert!(m.prefetch.peak_outstanding <= j);
        assert!(m.prefetch.peak_speculative <= k);
        assert!(m.prefetch.peak_buffered <= k + 1);
    }
}

/// Slice 4.3 Witness 2:
/// 1. Divergence seal prevents speculating children below a changed directory (0 child listings when pruned!).
/// 2. Demand reserve (`+1` slot) makes progress when `K` speculative slots are full (`peak_buffered == K + 1`)!
/// 3. `seal_target_prefetch = true` strictly prevents target-side speculative prefetch!
#[cfg(feature = "parallel")]
#[test]
fn slice4_walker_prefetch_demand_reserve_divergence_seal_and_target_seal() {
    use std::num::NonZeroUsize;
    use std::sync::Arc;

    use crate::ParallelLimits;

    let pool = Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap(),
    );

    // 1. Divergence seal: root has `changed_dir` (which has a changed file + 8 clean subdirs!).
    //    When consumer prunes `changed_dir`'s children, 0 of those 8 subdirs may be listed!
    let f_div = Fixture::new();
    f_div.both_dir("changed_dir");
    file(&f_div.original.join("changed_dir/diff.txt"), b"v1");
    file(&f_div.target.join("changed_dir/diff.txt"), b"v2-longer");
    for i in 0..8 {
        f_div.both_dir(format!("changed_dir/sub-{i:02}"));
        f_div.both_file(format!("changed_dir/sub-{i:02}/x.txt"), b"same");
    }

    let limits = ParallelLimits::new(NonZeroUsize::new(4).unwrap(), 8);
    let mut walker = Walker::bind_roots_with_config(
        ObserveAll::paired_only(),
        &f_div.original,
        vec![LaneSpec::new(&f_div.target)],
        WalkerConfig::default().with_prefetch_in_pool(limits, Arc::clone(&pool)),
    )
    .unwrap();

    while let Some(step) = walker.next_step().unwrap() {
        if let Step::Group(visit) = step {
            if visit.relative() == Path::new("changed_dir") {
                // Prune all children of divergent `changed_dir`!
                visit.commit(CommitPlan::default());
            } else {
                visit.commit_default();
            }
        }
    }
    let m_div = walker.metrics();
    assert!(
        m_div.prefetch.divergence_seals >= 1,
        "changed_dir MUST trigger divergence seal"
    );
    // Only `""` and `"changed_dir"` should ever be listed (0 of the 8 subdirs below changed_dir!).
    assert_eq!(
        m_div.observation.donor_listings, 2,
        "divergence seal MUST stop speculation below changed_dir"
    );

    // 2. Demand reserve with `K = 2`: override context on `d0` while `d1` and `d2` occupy `K = 2`!
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct TagCtx(u8);
    struct TagPolicy;
    impl ObservationPolicy for TagPolicy {
        type Context = TagCtx;
        fn bind_root(&self, _: RootBinding<'_>) -> Result<RootAdmission<TagCtx>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: TagCtx(0),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            ctx: &TagCtx,
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<TagCtx>, PolicyError> {
            let mut d =
                ShapeDecision::compare(ComparisonRecipe::stat_key(), SideDemands::default());
            if matches!(
                input.source_kind,
                SourceObservation::Observed(Available::Present(Kind::Directory))
            ) && input.target_kind == Available::Present(Kind::Directory)
            {
                d = d.with_descent(Sides::BOTH, *ctx);
            }
            Ok(d)
        }
    }
    let f_res = Fixture::new();
    for i in 0..6 {
        f_res.both_dir(format!("d{i}"));
        f_res.both_file(format!("d{i}/f.txt"), b"ok");
    }
    let limits_k2 = ParallelLimits::new(NonZeroUsize::new(4).unwrap(), 2);
    let mut w_res = Walker::bind_roots_with_config(
        TagPolicy,
        &f_res.original,
        vec![LaneSpec::new(&f_res.target)],
        WalkerConfig::default().with_prefetch_in_pool(limits_k2, Arc::clone(&pool)),
    )
    .unwrap();
    while let Some(step) = w_res.next_step().unwrap() {
        if let Step::Group(visit) = step {
            if visit.relative() == Path::new("") {
                // Root prefetched `d0` and `d1` with TagCtx(0). Commit `d0` with TagCtx(1) (cache miss!)
                // while `d1` & `d2` remain valid -> demand `d0` MUST use `+1` demand reserve without deadlock!
                let mut descents = Vec::new();
                for i in 0..6 {
                    descents.push(ChildChoice {
                        name: OsString::from(format!("d{i}")),
                        sides: Sides::BOTH,
                        context: if i == 0 { TagCtx(1) } else { TagCtx(0) },
                        state: (),
                        acc: (),
                    });
                }
                visit.commit(CommitPlan {
                    lanes: vec![LaneCommit {
                        lane: 0,
                        child_descents: descents,
                        extra_pruned_children: 0,
                    }],
                });
            } else {
                visit.commit_default();
            }
        }
    }
    let m_res = w_res.metrics();
    assert!(m_res.prefetch.peak_speculative <= 2);
    assert!(m_res.prefetch.peak_buffered <= 3);
    assert_eq!(
        m_res.prefetch.peak_buffered, 3,
        "demand reserve (+1) must be reachable at K+1=3"
    );
    assert!(
        m_res.prefetch.demand_reserve_uses >= 1,
        "demand reserve must be exercised"
    );

    // 3. Target-mutation seal (`seal_target_prefetch = true`): 0 speculative target prefetches!
    let mut w_sealed = Walker::bind_roots_with_config(
        ObserveAll::paired_only(),
        &f_res.original,
        vec![LaneSpec::new(&f_res.target)],
        WalkerConfig::default()
            .with_prefetch_in_pool(limits, Arc::clone(&pool))
            .with_target_prefetch_sealed(true),
    )
    .unwrap();
    while let Some(step) = w_sealed.next_step().unwrap() {
        if let Step::Group(visit) = step {
            visit.commit_default();
        }
    }
    let m_sealed = w_sealed.metrics();
    assert_eq!(
        m_sealed.prefetch.peak_speculative, 0,
        "sealed target walk MUST perform 0 target speculation"
    );
    assert_eq!(m_sealed.prefetch.cache_hits, 0);
}

/// Wave 3b Witness: `PhysicalShallow` vs `PhysicalSubtree` inheritance + deeper `Exact` override
/// resetting inheritance, plus honest `Coverage` reporting on focused walks.
#[test]
fn focused_traversal_physical_shallow_vs_subtree_and_exact_override_inheritance() {
    use crate::Coverage;
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, DeclaredEntry, FocusedEntry};
    use std::collections::BTreeMap;

    let f = Fixture::new();
    for root in [&f.original, &f.target] {
        std::fs::create_dir_all(root.join("shallow/nested")).unwrap();
        std::fs::create_dir_all(root.join("subtree/open/deep")).unwrap();
        std::fs::create_dir_all(root.join("subtree/narrow/deep")).unwrap();
        std::fs::create_dir_all(root.join("outside")).unwrap();
    }
    // Under `shallow/`: `top.txt` (enumerated) and `nested/hidden.txt` (NOT enumerated because PhysicalShallow stops at 1 level).
    file(&f.original.join("shallow/top.txt"), b"top");
    file(&f.target.join("shallow/top.txt"), b"top");
    file(&f.original.join("shallow/nested/hidden.txt"), b"hidden");
    file(&f.target.join("shallow/nested/hidden.txt"), b"hidden");

    // Under `subtree/`:
    // - `open/deep/leaf.txt` (enumerated via PhysicalSubtree inheritance!)
    // - `narrow/picked.txt` (enumerated via explicit Exact override)
    // - `narrow/ignored.txt` (NOT enumerated because Exact override narrows `subtree/narrow`)
    // - `narrow/deep/unvisited.txt` (NOT enumerated because Exact override resets PhysicalSubtree inheritance!)
    file(&f.original.join("subtree/open/deep/leaf.txt"), b"leaf");
    file(&f.target.join("subtree/open/deep/leaf.txt"), b"leaf");
    file(&f.original.join("subtree/narrow/picked.txt"), b"picked");
    file(&f.target.join("subtree/narrow/picked.txt"), b"picked");
    file(&f.original.join("subtree/narrow/ignored.txt"), b"ignored");
    file(&f.target.join("subtree/narrow/ignored.txt"), b"ignored");
    file(
        &f.original.join("subtree/narrow/deep/unvisited.txt"),
        b"unvisited",
    );
    file(
        &f.target.join("subtree/narrow/deep/unvisited.txt"),
        b"unvisited",
    );

    // Unmentioned sibling at root (must NOT be listed).
    file(&f.original.join("outside/secret.txt"), b"outside");
    file(&f.target.join("outside/secret.txt"), b"outside");

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![
            FocusedEntry::route_only("shallow", true, true),
            FocusedEntry::route_only("subtree", true, true),
        ]),
    );
    manifest.insert(PathBuf::from("shallow"), DeclaredDirectory::PhysicalShallow);
    manifest.insert(PathBuf::from("subtree"), DeclaredDirectory::PhysicalSubtree);
    manifest.insert(
        PathBuf::from("subtree/narrow"),
        DeclaredDirectory::Exact(vec![
            DeclaredEntry {
                name: OsString::from("deep"),
                source_requested: true,
                target_requested: true,
            },
            DeclaredEntry {
                name: OsString::from("picked.txt"),
                source_requested: true,
                target_requested: true,
            },
        ]),
    );

    let mut walker: Walker<ObserveAll, (), ()> = Walker::bind_roots_with_config(
        ObserveAll::including_one_sided(),
        &f.original,
        vec![LaneSpec::new(&f.target)],
        WalkerConfig {
            input: DirectoryInput::manifest(manifest),
            ..WalkerConfig::default()
        },
    )
    .unwrap();

    let mut observed_paths: Vec<PathBuf> = Vec::new();
    let mut finish_cov: BTreeMap<PathBuf, Coverage> = BTreeMap::new();

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                let obs = visit.lane(0).unwrap();
                for e in obs.entries() {
                    observed_paths.push(e.rel.to_path_buf());
                }
                visit.commit_default();
            }
            Step::Finish(fin) => {
                finish_cov.insert(fin.relative, fin.coverage);
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }

    // `shallow` listed `nested` and `top.txt`, entered `shallow/nested` which resolved to `Exact(&[])` (0 children observed).
    assert!(observed_paths.contains(&PathBuf::from("shallow/top.txt")));
    assert!(observed_paths.contains(&PathBuf::from("shallow/nested")));
    assert!(
        !observed_paths.contains(&PathBuf::from("shallow/nested/hidden.txt")),
        "PhysicalShallow must NOT enumerate unmentioned child directories"
    );

    // `subtree/open/deep/leaf.txt` WAS enumerated by PhysicalSubtree inheritance!
    assert!(observed_paths.contains(&PathBuf::from("subtree/open/deep/leaf.txt")));

    // `subtree/narrow` overrode inheritance with `Exact([deep, picked.txt])`!
    assert!(observed_paths.contains(&PathBuf::from("subtree/narrow/picked.txt")));
    assert!(
        !observed_paths.contains(&PathBuf::from("subtree/narrow/ignored.txt")),
        "Explicit Exact override must narrow `subtree/narrow`"
    );
    assert!(
        !observed_paths.contains(&PathBuf::from("subtree/narrow/deep/unvisited.txt")),
        "Explicit Exact override must reset PhysicalSubtree inheritance for descendants"
    );
    assert!(
        !observed_paths.iter().any(|p| p.starts_with("outside")),
        "Unmentioned root sibling must never be listed"
    );

    // Physical listings: ONLY `shallow`, `subtree`, `subtree/open`, `subtree/open/deep` = 4 per side!
    let m = walker.metrics();
    assert_eq!(
        m.observation.donor_listings, 4,
        "exact 4 reopened physical donor listings"
    );
    assert_eq!(
        m.observation.target_listings, 4,
        "exact 4 reopened physical target listings"
    );

    // Honest Coverage:
    // - `subtree/open` and `subtree/open/deep` were completely walked -> Complete!
    // - `shallow` had focused child `shallow/nested` (`Exact(&[])`) -> Partial!
    // - `subtree` had focused child `subtree/narrow` (`Exact`) -> Partial!
    // - root `""` was Focused -> Partial!
    assert_eq!(
        finish_cov.get(Path::new("subtree/open/deep")),
        Some(&Coverage::Complete)
    );
    assert_eq!(
        finish_cov.get(Path::new("subtree/open")),
        Some(&Coverage::Complete)
    );
    assert_eq!(
        finish_cov.get(Path::new("shallow")),
        Some(&Coverage::Partial { pruned_children: 0 })
    );
    assert_eq!(
        finish_cov.get(Path::new("subtree")),
        Some(&Coverage::Partial { pruned_children: 0 })
    );
    assert_eq!(
        finish_cov.get(Path::new("")),
        Some(&Coverage::Partial { pruned_children: 0 })
    );
}

#[test]
fn bind_peers_zero_donor_probes_enforces_target_only_and_matches_target_census_and_physical() {
    let f = Fixture::new();
    let p0 = f.root.join("peer_a");
    let p1 = f.root.join("peer_b");
    fs::create_dir_all(p0.join("sub")).unwrap();
    fs::create_dir_all(p1.join("sub")).unwrap();
    file(&p0.join("shared.txt"), b"a");
    file(&p1.join("shared.txt"), b"b");
    file(&p0.join("sub/only_a.txt"), b"only-a");
    file(&p1.join("sub/only_b.txt"), b"only-b");

    // 1. Refuse `sides.source == true` at `bind_root`!
    struct BadBindSourcePolicy;
    impl ObservationPolicy for BadBindSourcePolicy {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            assert!(root.is_peer_only());
            assert_eq!(root.donor_root(), None);
            assert_eq!(root.source, SourceObservation::NotRequested);
            assert_eq!(root.source_kind, None);
            assert!(root.source_metadata.is_none());
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::omit())
        }
    }

    let err = Walker::bind_peers(
        BadBindSourcePolicy,
        vec![LaneSpec::new(&p0), LaneSpec::new(&p1)],
    )
    .unwrap_err();
    assert!(
        matches!(err, WalkerError::Policy(ref p) if p.0.contains("sides.source")),
        "bind_peers must refuse sides.source == true at bind_root, got {err:?}"
    );

    // 2. Refuse `sides.source == true` at both `try_commit` and `commit`!
    struct PeerPolicy;
    impl ObservationPolicy for PeerPolicy {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            assert!(root.is_peer_only());
            assert_eq!(root.donor_root(), None);
            assert_eq!(root.source, SourceObservation::NotRequested);
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            let mut d = ShapeDecision::omit();
            if input.target_kind == Available::Present(Kind::Directory) {
                d = d.with_descent(Sides::TARGET_ONLY, ());
            }
            Ok(d)
        }
    }

    // 2a: `try_commit` immediately rejects `sides.source == true`.
    let mut w_try =
        Walker::bind_peers(PeerPolicy, vec![LaneSpec::new(&p0), LaneSpec::new(&p1)]).unwrap();
    assert!(w_try.is_peer_only());
    assert_eq!(w_try.source_root(), None);
    let Some(Step::Group(visit)) = w_try.next_step().unwrap() else {
        panic!("expected root group");
    };
    let bad_plan = CommitPlan {
        lanes: vec![LaneCommit {
            lane: 0,
            child_descents: vec![ChildChoice {
                name: OsString::from("sub"),
                sides: Sides::BOTH,
                context: (),
                state: (),
                acc: (),
            }],
            extra_pruned_children: 0,
        }],
    };
    let try_err = visit.try_commit(bad_plan).unwrap_err();
    assert!(
        matches!(try_err, WalkerError::Policy(ref p) if p.0.contains("sides.source")),
        "try_commit must refuse sides.source == true, got {try_err:?}"
    );

    // 2b: `commit` (and `commit_default`) refuses `sides.source == true` on next_step without descending!
    let mut w_commit =
        Walker::bind_peers(PeerPolicy, vec![LaneSpec::new(&p0), LaneSpec::new(&p1)]).unwrap();
    let Some(Step::Group(visit)) = w_commit.next_step().unwrap() else {
        panic!("expected root group");
    };
    visit.commit(CommitPlan {
        lanes: vec![LaneCommit {
            lane: 0,
            child_descents: vec![ChildChoice {
                name: OsString::from("sub"),
                sides: Sides::SOURCE_ONLY,
                context: (),
                state: (),
                acc: (),
            }],
            extra_pruned_children: 0,
        }],
    });
    let step_err = match w_commit.next_step() {
        Err(e) => e,
        Ok(_) => panic!(
            "expected PolicyError from next_step after peer commit with sides.source == true"
        ),
    };
    assert!(
        matches!(step_err, WalkerError::Policy(ref p) if p.0.contains("sides.source")),
        "commit must surface PolicyError on next_step, got {step_err:?}"
    );

    // 3. Full walk parity between `bind_peers` (`TargetCensus`) and `bind_peers_with_config` (`Physical`),
    //    reusing a single lifetime-free `CorrespondenceScratch` across root and `sub/`!
    let mut scratch = crate::CorrespondenceScratch::new();

    let mut run_peer_walk =
        |input: DirectoryInput| -> (Vec<(PathBuf, Vec<usize>)>, crate::WalkerMetrics, u64, u64) {
            scratch.reset_stats();
            let mut w = Walker::bind_peers_with_config(
                PeerPolicy,
                vec![LaneSpec::new(&p0), LaneSpec::new(&p1)],
                WalkerConfig {
                    input: input.clone(),
                    ..WalkerConfig::default()
                },
            )
            .unwrap();
            let mut seen_rows = Vec::new();
            while let Some(step) = w.next_step().unwrap() {
                match step {
                    Step::Group(visit) => {
                        let participating = visit.participating_lanes();
                        {
                            let mut rows = visit.correspondences_with(&participating, &mut scratch);
                            while let Some(row) = rows.next_row() {
                                let mut lanes = Vec::new();
                                for (l, view) in row.members() {
                                    assert_eq!(
                                        view.source_kind(),
                                        SourceObservation::NotRequested,
                                        "peer-only walk ({input:?}) must classify donor as NotRequested at {:?}",
                                        view.rel
                                    );
                                    assert_eq!(
                                        view.comparison,
                                        Comparison::NotAssessed,
                                        "peer-only walk ({input:?}) must classify comparison as NotAssessed at {:?}",
                                        view.rel
                                    );
                                    lanes.push(l);
                                }
                                seen_rows.push((row.relative().to_path_buf(), lanes));
                            }
                        }
                        visit.try_commit_default().unwrap();
                    }
                    Step::Finish(_) => {}
                    Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
                }
            }
            assert_eq!(
                w.outcomes(),
                &[LaneOutcome::Completed, LaneOutcome::Completed]
            );
            (
                seen_rows,
                w.metrics(),
                scratch.slot_probes(),
                scratch.emitted_members(),
            )
        };

    let (rows_tc, m_tc, probes_tc, emitted_tc) = run_peer_walk(DirectoryInput::TargetCensus);
    let (rows_phys, m_phys, probes_phys, emitted_phys) = run_peer_walk(DirectoryInput::Physical);

    let expected_rows = vec![
        (PathBuf::from("shared.txt"), vec![0, 1]),
        (PathBuf::from("sub"), vec![0, 1]),
        (PathBuf::from("sub/only_a.txt"), vec![0]),
        (PathBuf::from("sub/only_b.txt"), vec![1]),
    ];
    assert_eq!(rows_tc, expected_rows);
    assert_eq!(rows_phys, expected_rows);
    assert_eq!(emitted_tc, 6);
    assert_eq!(emitted_phys, 6);
    assert!(probes_tc > 0 && probes_tc == probes_phys);

    // Zero donor work in both modes!
    assert_eq!(m_tc.observation.donor_listings, 0);
    assert_eq!(m_tc.observation.donor_metadata_acquisitions, 0);
    assert_eq!(m_phys.observation.donor_listings, 0);
    assert_eq!(m_phys.observation.donor_metadata_acquisitions, 0);
    assert_eq!(m_tc.observation.target_listings, 4);
    assert_eq!(m_phys.observation.target_listings, 4);
}

/// Regression (`diffdir-tree-coordinated-coverage`):
/// Standalone `Walker` MUST never certify an unvisited paired subtree as `Coverage::Complete` —
/// whether stopped by `ShapeDecision.default_descent = None`, omitted from `LaneCommit::child_descents`,
/// downgraded to a one-sided descent, or pruned by `names()` — and must preserve stopped-paired
/// partiality across upward finishes and `snapshot_frames()` / `resume_from_snapshot()`.
#[test]
fn stopped_paired_descent_never_certifies_complete_and_survives_snapshot_resume() {
    use crate::{ChildChoice, CommitPlan, Coverage, LaneCommit};
    use diff_dirs_tree_inspect::Kind;
    use diff_dirs_tree_inspect::observation::{
        Available, EarlyHints, NameAdmission, ObservationPolicy, RootAdmission, RootBinding,
        ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation,
    };
    use std::collections::BTreeMap;
    use std::ffi::OsStr;

    let f = Fixture::new();
    for root in [&f.original, &f.target] {
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::create_dir_all(root.join("nested/docs")).unwrap();
        std::fs::create_dir_all(root.join("zzz")).unwrap();
        file(&root.join("docs/a"), b"same-a");
        file(&root.join("nested/docs/b"), b"same-b");
        file(&root.join("zzz/z"), b"same-z");
    }
    file(&f.target.join("docs/local"), b"unseen-top");
    file(&f.target.join("nested/docs/local"), b"unseen-nested");

    // 1. Reader ObservationPolicy sets `default_descent = None` on any paired `docs` directory.
    #[derive(Clone, Copy)]
    struct StopDocsObs;
    impl ObservationPolicy for StopDocsObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            let mut d = ObserveAll::including_one_sided().shape(ctx, input)?;
            if input.name == OsStr::new("docs") {
                d.default_descent = None;
            }
            Ok(d)
        }
    }

    let mut w =
        Walker::bind_roots(StopDocsObs, &f.original, vec![LaneSpec::new(&f.target)]).unwrap();
    let mut visited_dirs = Vec::new();
    let mut finishes: BTreeMap<PathBuf, (Coverage, usize, usize)> = BTreeMap::new();
    while let Some(step) = w.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                visited_dirs.push(visit.relative().to_path_buf());
                visit.commit_default();
            }
            Step::Finish(fin) => {
                let entry = (
                    fin.coverage,
                    fin.stopped_paired_children(),
                    fin.caller_pruned_children(),
                );
                finishes.insert(fin.relative, entry);
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }
    assert!(
        !visited_dirs
            .iter()
            .any(|p| p == Path::new("docs") || p == Path::new("nested/docs"))
    );
    assert_eq!(
        finishes.get(Path::new("nested")),
        Some(&(Coverage::Partial { pruned_children: 0 }, 1, 0))
    );
    assert_eq!(
        finishes.get(Path::new("zzz")),
        Some(&(Coverage::Complete, 0, 0))
    );
    assert_eq!(
        finishes.get(Path::new("")),
        Some(&(Coverage::Partial { pruned_children: 0 }, 2, 0)),
        "root must fold both top-level and nested stopped paired directories"
    );

    // 2. Snapshot/resume after `nested` finishes (and while `zzz` is pending) MUST retain stopped_paired_children == 2.
    let mut w_snap =
        Walker::bind_roots(StopDocsObs, &f.original, vec![LaneSpec::new(&f.target)]).unwrap();
    let mut saw_nested_finish = false;
    while let Some(step) = w_snap.next_step().unwrap() {
        match step {
            Step::Group(visit) => visit.commit_default(),
            Step::Finish(fin) => {
                if fin.relative == Path::new("nested") {
                    saw_nested_finish = true;
                    break;
                }
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }
    assert!(saw_nested_finish);
    assert_eq!(w_snap.open_stopped_paired_children(0), 2);
    let snap = w_snap.snapshot_frames();
    assert_eq!(snap[0].lanes[0].stopped_paired_children, 2);

    let mut w_resumed: Walker<StopDocsObs, (), ()> = Walker::resume_from_snapshot(
        StopDocsObs,
        &f.original,
        vec![f.target.clone()],
        w_snap.outcomes().to_vec(),
        snap,
        |_, _, _, _| (),
        |_, _| (),
        WalkerConfig::default(),
    )
    .unwrap();
    assert_eq!(w_resumed.open_stopped_paired_children(0), 2);
    let mut resumed_root = None;
    while let Some(step) = w_resumed.next_step().unwrap() {
        match step {
            Step::Group(visit) => visit.commit_default(),
            Step::Finish(fin) => {
                if fin.relative.as_os_str().is_empty() {
                    resumed_root = Some((
                        fin.coverage,
                        fin.stopped_paired_children(),
                        fin.caller_pruned_children(),
                    ));
                }
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }
    assert_eq!(
        resumed_root,
        Some((Coverage::Partial { pruned_children: 0 }, 2, 0))
    );

    // 3. Custom commit omitting paired `docs` AND downgrading `nested/docs` to one-sided `SOURCE_ONLY`
    //    even though `ObserveAll` supplied `default_descent = Some(Sides::BOTH)`.
    let mut w_custom: Walker<ObserveAll, (), ()> = Walker::bind_roots(
        ObserveAll::including_one_sided(),
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();
    let mut custom_root = None;
    while let Some(step) = w_custom.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                let rel = visit.relative().to_path_buf();
                let obs = visit.lane(0).unwrap();
                let mut descents = Vec::new();
                for i in 0..obs.len() {
                    if let Some(d) = obs.default_descent(i) {
                        let name = obs.entry(i).name.to_os_string();
                        if rel.as_os_str().is_empty() && name == OsStr::new("docs") {
                            continue; // omit paired descent completely
                        }
                        let sides = if rel == Path::new("nested") && name == OsStr::new("docs") {
                            Sides::SOURCE_ONLY // downgrade paired directory to one-sided descent
                        } else {
                            d.sides
                        };
                        descents.push(ChildChoice {
                            name,
                            sides,
                            context: d.context,
                            state: (),
                            acc: (),
                        });
                    }
                }
                visit.commit(CommitPlan {
                    lanes: vec![LaneCommit {
                        lane: 0,
                        child_descents: descents,
                        extra_pruned_children: 0,
                    }],
                });
            }
            Step::Finish(fin) => {
                if fin.relative.as_os_str().is_empty() {
                    custom_root = Some((
                        fin.coverage,
                        fin.stopped_paired_children(),
                        fin.caller_pruned_children(),
                    ));
                }
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }
    assert_eq!(
        custom_root,
        Some((Coverage::Partial { pruned_children: 0 }, 2, 0)),
        "omitted paired dir and one-sided-only paired dir must both count as stopped_paired"
    );

    // 4. `names()`-excluded paired `docs` at root cannot certify Complete.
    struct ExcludeTopDocsObs;
    impl ObservationPolicy for ExcludeTopDocsObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }
        fn names(
            &self,
            _ctx: &(),
            parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if parent.as_os_str().is_empty() && name == OsStr::new("docs") {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }
    let mut w_excl = Walker::bind_roots(
        ExcludeTopDocsObs,
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();
    let mut excl_root = None;
    while let Some(step) = w_excl.next_step().unwrap() {
        match step {
            Step::Group(visit) => visit.commit_default(),
            Step::Finish(fin) => {
                if fin.relative.as_os_str().is_empty() {
                    excl_root = Some((
                        fin.coverage,
                        fin.stopped_paired_children(),
                        fin.caller_pruned_children(),
                    ));
                }
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }
    assert_eq!(
        excl_root,
        Some((Coverage::Partial { pruned_children: 1 }, 0, 0))
    );

    // 5. Positive control: normal full descent reports Complete with 0 stopped_paired and sees `docs/local`.
    let mut w_full = Walker::bind_roots(
        ObserveAll::including_one_sided(),
        &f.original,
        vec![LaneSpec::new(&f.target)],
    )
    .unwrap();
    let mut saw_local = false;
    let mut full_root = None;
    while let Some(step) = w_full.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                let obs = visit.lane(0).unwrap();
                for e in obs.entries() {
                    if e.rel == Path::new("docs/local")
                        && matches!(
                            e.source_kind(),
                            SourceObservation::Observed(Available::Absent)
                        )
                        && e.target_kind() == Available::Present(Kind::File)
                    {
                        saw_local = true;
                    }
                }
                visit.commit_default();
            }
            Step::Finish(fin) => {
                if fin.relative.as_os_str().is_empty() {
                    full_root = Some((
                        fin.coverage,
                        fin.stopped_paired_children(),
                        fin.caller_pruned_children(),
                    ));
                }
            }
            Step::Cleanup(c) => panic!("unexpected cleanup: {}", c.primary_error),
        }
    }
    assert!(saw_local);
    assert_eq!(full_root, Some((Coverage::Complete, 0, 0)));
}
