use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use diff_dirs_tree_inspect::observation::{
    Available, DeclaredDirectory, DeclaredEntry, DirectoryInput, EarlyHints, NameAdmission, ObservationPolicy, ObserveAll, PolicyError, RootAdmission,
    RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation,
};

use crate::test_support::{Fixture, file, set_time, timestamp};
use crate::{
    ChildChoice, CommitPlan, Comparison, ComparisonRecipe, Demand, Kind, LaneCommit, LaneError, LaneOutcome, LaneSpec, SideDemands, Step, Walker, WalkerConfig,
    WalkerError,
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
                panic!("unexpected cleanup on healthy fixture 1(a): {:?}", cleanup.primary_error);
            }
        }
    }

    assert_eq!(walker.outcomes(), &[LaneOutcome::Completed, LaneOutcome::Completed]);
    assert_eq!(b_a_comparison, Some(Comparison::Equal));
    assert_eq!(b_x_comparison, Some(Comparison::Different));

    // Postorder Finish including empty dir `sub/empty`.
    assert_eq!(
        finishes[0],
        vec![PathBuf::from("sub/empty"), PathBuf::from("sub"), PathBuf::new()]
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
    assert_eq!(m.observation.donor_listings, 3, "strictly 1 donor listing per donor dir");
    assert_eq!(m.observation.lanes[0].target_listings, 0, "0 target readdir on source-only lane A");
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
        fn shape(&self, _ctx: &(), _input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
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
        assert!(matches!(err, WalkerError::Observe(crate::Error::NotDirectory { .. })));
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
    assert_eq!(after_drop.active_live_batches, 0, "uncommitted drop must release live slab");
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
                    cleanup.finish(Some(LaneError::new("cleanup", "a", "secondary cleanup error")), Some(2));
                } else {
                    cleanup.finish(None, None);
                }
            }
        }
    }

    // Lane 0 MUST receive ZERO Finishes and strict postorder Cleanup including unvisited sibling "b"!
    assert!(finishes_0.is_empty(), "failed lane must never receive Finish");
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
    assert_eq!(finishes_1, vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::new()]);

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

    // 4d: `Finish::fail_finalization` unwinds remaining open ancestors via Cleanup (no parent Finish!).
    let mut walker3 = Walker::bind_roots(ObserveAll::paired_only(), &f.original, vec![LaneSpec::new(&f.target)]).unwrap();
    let mut finishes_3 = Vec::new();
    let mut cleanups_3 = Vec::new();
    while let Some(step) = walker3.next_step().unwrap() {
        match step {
            Step::Group(visit) => visit.commit_default(),
            Step::Finish(mut finish) => {
                finishes_3.push(finish.relative.clone());
                if finish.relative == Path::new("a") {
                    finish.fail_finalization(LaneError::new("finalize", "a", "chmod/publish failed"), 0);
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

    let mut walker = Walker::bind_roots(ObserveAll::paired_only(), &f.original, vec![LaneSpec::new(&f.target)]).unwrap();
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
    assert_eq!(m.peak_route_nodes, 4, "depth 2 paired walk must peak at 4 routes, not 250+");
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
    file(&f.original.join("obsolete.txt"), b"donor-must-not-be-touched");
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
        fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            let mut decision = ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands {
                    source: Demand {
                        attributes: matches!(input.source_kind, SourceObservation::Observed(Available::Present(_))),
                        literal_link: false,
                    },
                    target: Demand {
                        attributes: matches!(input.target_kind, Available::Present(_)),
                        literal_link: false,
                    },
                },
            );
            if input.name == "obsolete_dir" && input.target_kind == Available::Present(Kind::Directory) {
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
    manifest.insert(PathBuf::from("obsolete_dir"), DeclaredDirectory::TargetCensus);

    let config = WalkerConfig {
        input: DirectoryInput::Manifest(manifest),
        ..WalkerConfig::default()
    };
    let mut walker = Walker::bind_roots_with_config(ManifestPolicy, &f.original, vec![LaneSpec::new(&f.target)], config).unwrap();

    type SeenEntry = (SourceObservation<Available<Kind>>, Available<Kind>, Comparison);
    let mut seen: BTreeMap<PathBuf, SeenEntry> = BTreeMap::new();
    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                let lane = visit.lane(0).unwrap();
                for e in lane.entries() {
                    seen.insert(e.rel.to_path_buf(), (e.source_kind(), e.target_kind(), e.comparison));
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
    assert_eq!(m.observation.donor_listings, 0, "0 donor listings for Exact + TargetCensus");
    assert_eq!(m.observation.target_listings, 1, "only obsolete_dir TargetCensus lists target");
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

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<OrdinaryRegion>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: OrdinaryRegion::Search,
                sides: Sides {
                    source: root.source_kind == Some(Kind::Directory),
                    target: root.target_kind == Some(Kind::Directory),
                },
            })
        }

        fn names(&self, ctx: &OrdinaryRegion, parent: &Path, name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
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
                    if allowed { NameAdmission::Observe } else { NameAdmission::Prune }
                }
                OrdinaryRegion::SelectedMirror { .. } => NameAdmission::Observe,
            }
        }

        fn shape(&self, ctx: &OrdinaryRegion, input: ShapeInput<'_>) -> Result<ShapeDecision<OrdinaryRegion>, PolicyError> {
            let src_dir = matches!(input.source_kind, SourceObservation::Observed(Available::Present(Kind::Directory)));
            let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
            let src_present = matches!(input.source_kind, SourceObservation::Observed(Available::Present(_)));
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
                                },
                                target: Demand {
                                    attributes: tgt_present,
                                    literal_link: false,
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
                            },
                            target: Demand {
                                attributes: tgt_present,
                                literal_link: false,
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
    file(&f.original.join("packages/app/node_modules/pkg/index.js"), b"module.exports = 1;");

    // Cache paired on both sides (`unchanged.bin` equal, `changed.bin` different).
    f.both_dir("cache");
    f.both_file("cache/unchanged.bin", b"same-payload");
    set_time(&f.original.join("cache/unchanged.bin"), ts);
    set_time(&f.target.join("cache/unchanged.bin"), ts);
    file(&f.original.join("cache/changed.bin"), b"new-payload");
    file(&f.target.join("cache/changed.bin"), b"old");

    let mut walker = Walker::bind_roots(JwMonorepoPolicy, &f.original, vec![LaneSpec::new(&f.target)]).unwrap();

    let mut observed_selected: Vec<(PathBuf, PathBuf, Comparison)> = Vec::new();
    let mut visited_dirs: Vec<PathBuf> = Vec::new();

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(visit) => {
                visited_dirs.push(visit.relative().to_path_buf());
                let lane = visit.lane(0).unwrap();
                if let OrdinaryRegion::SelectedMirror { root_id } = lane.context() {
                    for e in lane.entries() {
                        observed_selected.push((root_id.clone(), e.rel.to_path_buf(), e.comparison));
                    }
                }
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(c) => panic!("unexpected cleanup: {:?}", c.primary_error),
        }
    }

    // Pruned subtrees were NEVER entered!
    assert!(!visited_dirs.iter().any(|p| p.starts_with(".jj") || p.starts_with(".git") || p.starts_with("src")));
    assert!(!visited_dirs.iter().any(|p| p == Path::new("packages/app/src")));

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
    assert_eq!(snap_frames.len(), 3, "expected 3 nested open frames: '', 'a', 'a/b'");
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

            assert_eq!(src_route.depth(), 3, "source route must chain through root -> a -> a/b");
            assert_eq!(tgt_route.depth(), 3, "target route must chain through root -> a -> a/b");

            let tgt_parent = tgt_route.parent().expect("a/b must have parent 'a'");
            assert_eq!(tgt_parent.relative(), Path::new("a"));
            let tgt_root = tgt_parent.parent().expect("'a' must have root parent ''");
            assert_eq!(tgt_root.relative(), Path::new(""));
            assert!(tgt_route.is_route_valid());

            // Invalidate the resumed grandparent `""` via `note_child_mutation()`:
            // under `RevalidateOnChildMutation`, invalidation MUST propagate down to `"a/b"`!
            tgt_root.note_child_mutation();
            assert!(!tgt_root.is_route_valid());
            assert!(!tgt_parent.is_route_valid(), "invalidation must propagate to resumed child 'a'");
            assert!(!tgt_route.is_route_valid(), "invalidation must propagate to resumed grandchild 'a/b'");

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
