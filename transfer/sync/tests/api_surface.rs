//! Public 1.0 multi-tree API surface contract check.
//!
//! Compiles and exercises the minimum complete multi-tree surface across the
//! multi-crate boundary (`diff-dirs-tree-inspect`, `diff-dirs-tree-compare`,
//! `diff-dirs-transfer-sync`) using ONLY stable public exports (never touching
//! internal or `experimental-continuation` items).

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_transfer_sync::{
    CopyPolicy, CreateMode, EffectError, EffectPolicy, FailPolicy, Failure, FailureDisposition,
    FailureSide, LaneFailureReceipt, LanePreview, MirrorEffectPolicy, PlannedAction,
    PublicationPolicy, ScopeOptions, SelectionBuilder, StreamLaneReport, StreamLaneSpec,
    StreamSyncReport, SyncStream, SyncStreamConfig, WriteOperation, XattrNamespace,
};
use diff_dirs_tree_compare::{
    ChildChoice, CommitPlan, LaneCommit, LaneOutcome, LaneSpec, Step, Walker, WalkerConfig,
};
use diff_dirs_tree_inspect::observation::{
    Available, DeclaredDirectory, DeclaredEntry, DirectoryInput, DirectoryManifest, EarlyHints,
    EnrichableLane, NameAdmission, ObservationPolicy, ObserveAll, PolicyError, RootAdmission,
    RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation,
};
use diff_dirs_tree_inspect::{
    ComparisonRecipe, Demand, Kind, ObservationConfig, ObservationResources, SideDemands,
};

/// Independent per-lane observation policy: lane 0 excludes `"skip_a"`, lane 1 excludes `"skip_b"`.
#[derive(Clone, Default)]
struct PerLaneExclusionPolicy {
    excludes: Vec<&'static str>,
}

impl ObservationPolicy for PerLaneExclusionPolicy {
    type Context = usize;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
        let sides = match (root.source_kind.is_some(), root.target_kind.is_some()) {
            (true, true) => Sides::BOTH,
            (true, false) => Sides::SOURCE_ONLY,
            (false, true) => Sides::TARGET_ONLY,
            (false, false) => Sides::NONE,
        };
        Ok(RootAdmission::Enter {
            context: root.lane,
            sides,
        })
    }

    fn names(
        &self,
        ctx: &Self::Context,
        _parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        if let Some(excluded) = self.excludes.get(*ctx).copied()
            && !excluded.is_empty()
            && name == OsStr::new(excluded)
        {
            return NameAdmission::Prune;
        }
        NameAdmission::Observe
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let src_dir = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        );
        let dst_dir = matches!(input.target_kind, Available::Present(Kind::Directory));
        let mut decision = ShapeDecision::compare(
            ComparisonRecipe::stat_key(),
            SideDemands {
                source: Demand::NONE.with_attributes(true),
                target: Demand::NONE.with_attributes(true),
            },
        );
        if src_dir || dst_dir {
            let sides = match (src_dir, dst_dir) {
                (true, true) => Sides::BOTH,
                (true, false) => Sides::SOURCE_ONLY,
                (false, true) => Sides::TARGET_ONLY,
                (false, false) => Sides::NONE,
            };
            decision = decision.with_descent(sides, *ctx);
        }
        Ok(decision)
    }
}

/// Minimal effect policy delegating to `MirrorEffectPolicy` for writer lanes.
struct SurfaceEffectPolicy {
    inner: MirrorEffectPolicy,
}

impl SurfaceEffectPolicy {
    fn new() -> Self {
        Self {
            inner: MirrorEffectPolicy::default(),
        }
    }
}

impl EffectPolicy<usize> for SurfaceEffectPolicy {
    fn select(&self, builder: &mut SelectionBuilder<'_, usize>) -> Result<(), EffectError> {
        self.inner.select(builder)
    }
}

/// Observation policy giving lane 0 `Sides::TARGET_ONLY` and lane 1 `Sides::BOTH`.
struct MixedSidesPolicy;

impl ObservationPolicy for MixedSidesPolicy {
    type Context = ();

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
        let sides = if root.lane == 0 {
            Sides::TARGET_ONLY
        } else {
            Sides::BOTH
        };
        Ok(RootAdmission::Enter { context: (), sides })
    }

    fn shape(
        &self,
        _ctx: &Self::Context,
        _input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        Ok(ShapeDecision::compare(
            ComparisonRecipe::stat_key(),
            SideDemands::default(),
        ))
    }
}

#[test]
fn v1_multi_tree_public_surface_end_to_end() {
    let dir = tempfile::tempdir().expect("tempdir");
    let donor = dir.path().join("donor");
    let recv_a = dir.path().join("recv_a");
    let recv_b = dir.path().join("recv_b");
    let observer = dir.path().join("observer");

    fs::create_dir_all(donor.join("sub")).unwrap();
    fs::write(donor.join("keep.txt"), b"shared").unwrap();
    fs::write(donor.join("skip_a"), b"for-b-only").unwrap();
    fs::write(donor.join("skip_b"), b"for-a-only").unwrap();
    fs::write(donor.join("sub/item.txt"), b"nested").unwrap();
    fs::create_dir_all(&recv_a).unwrap();
    fs::create_dir_all(&recv_b).unwrap();
    fs::create_dir_all(&observer).unwrap();

    // 1. ObservationResources layout cache controls on the public surface.
    let resources =
        Arc::new(ObservationResources::new(ObservationConfig::default()).expect("resources"));
    assert_eq!(resources.layout_binding_cache_stats(), (0, 0, 0));
    resources.clear_layout_cache();
    assert_eq!(resources.layout_binding_cache_stats(), (0, 0, 0));

    // 2. DirectoryManifest construction on the public surface.
    let manifest = DirectoryManifest::from_entries([
        (
            PathBuf::new(),
            DeclaredDirectory::Exact(vec![
                DeclaredEntry {
                    name: "keep.txt".into(),
                    source_requested: true,
                    target_requested: true,
                },
                DeclaredEntry {
                    name: "skip_a".into(),
                    source_requested: true,
                    target_requested: true,
                },
                DeclaredEntry {
                    name: "skip_b".into(),
                    source_requested: true,
                    target_requested: true,
                },
                DeclaredEntry {
                    name: "sub".into(),
                    source_requested: true,
                    target_requested: true,
                },
            ]),
        ),
        (PathBuf::from("sub"), DeclaredDirectory::PhysicalSubtree),
    ])
    .expect("valid manifest");

    // 4. Preview via Walker + SelectionBuilder::preview before any writes.
    let preview_policy = PerLaneExclusionPolicy {
        excludes: vec!["skip_a", "skip_b"],
    };
    let preview_cfg = WalkerConfig::default()
        .with_input(DirectoryInput::Manifest(manifest.clone()))
        .with_resources(Arc::clone(&resources));
    let mut walker: Walker<_, (), ()> = Walker::bind_roots_with_config(
        preview_policy.clone(),
        &donor,
        vec![LaneSpec::new(&recv_a), LaneSpec::new(&recv_b)],
        preview_cfg,
    )
    .expect("bind preview walker");
    let mut previews: BTreeMap<usize, Vec<LanePreview<usize>>> = BTreeMap::new();
    let effect_policy = SurfaceEffectPolicy::new();
    while let Some(step) = walker.next_step().expect("preview step") {
        if let Step::Group(mut visit) = step {
            let mut commits = Vec::new();
            let lane_ids: Vec<usize> = visit.participating_lanes();
            for lane_id in lane_ids {
                let enrichable: EnrichableLane<'_, usize> = visit.lane_mut(lane_id).expect("lane");
                let preview =
                    SelectionBuilder::preview(enrichable, &effect_policy).expect("preview");
                let mut children = Vec::new();
                for descent in &preview.descents {
                    let name = visit
                        .lane(lane_id)
                        .unwrap()
                        .entry_name(descent.slot_idx)
                        .to_os_string();
                    children.push(ChildChoice {
                        name,
                        sides: descent.sides,
                        context: descent.context,
                        state: (),
                        acc: (),
                    });
                }
                previews.entry(lane_id).or_default().push(preview);
                commits.push(LaneCommit {
                    lane: lane_id,
                    child_descents: children,
                    extra_pruned_children: 0,
                });
            }
            visit.commit(CommitPlan { lanes: commits });
        }
    }
    assert!(
        previews[&0]
            .iter()
            .flat_map(|p| p.ops.iter())
            .any(|(_, a)| matches!(a, PlannedAction::CreateLeaf)),
        "preview must report planned creations"
    );

    // 5. Multi-receiver execution with independent per-lane policies + read-only lane.
    let stream_cfg = SyncStreamConfig::default()
        .with_fail_policy(FailPolicy::ContinueOtherLanes)
        .with_walker(
            WalkerConfig::default()
                .with_input(DirectoryInput::Manifest(manifest.clone()))
                .with_resources(Arc::clone(&resources)),
        );

    let opts = ScopeOptions::default()
        .with_copy_policy(CopyPolicy::Copy)
        .with_publication(PublicationPolicy::VisibleDirect);
    let mut spec_a = StreamLaneSpec::writer(&recv_a, opts.clone());
    spec_a.operation = WriteOperation::Mirror;
    let spec_b = StreamLaneSpec::writer(&recv_b, opts);
    let spec_ro = StreamLaneSpec::read_only(&observer);

    let stream = SyncStream::bind(
        PerLaneExclusionPolicy {
            excludes: vec!["skip_a", "skip_b", ""],
        },
        SurfaceEffectPolicy::new(),
        &donor,
        vec![spec_a, spec_b, spec_ro],
        stream_cfg,
    )
    .expect("bind multi-receiver stream");
    let report: StreamSyncReport = stream
        .run_to_completion()
        .expect("run multi-receiver stream");
    assert_eq!(report.lanes.len(), 3);
    for lane in &report.lanes {
        assert_eq!(lane.outcome, LaneOutcome::Completed);
        assert!(lane.project_failure(&donor).is_none());
        assert!(lane.project_failure_receipt(&donor).is_none());
    }
    assert_eq!(fs::read(recv_a.join("keep.txt")).unwrap(), b"shared");
    assert!(!recv_a.join("skip_a").exists());
    assert_eq!(fs::read(recv_a.join("skip_b")).unwrap(), b"for-a-only");
    assert_eq!(fs::read(recv_a.join("sub/item.txt")).unwrap(), b"nested");
    assert_eq!(fs::read(recv_b.join("keep.txt")).unwrap(), b"shared");
    assert_eq!(fs::read(recv_b.join("skip_a")).unwrap(), b"for-b-only");
    assert!(!recv_b.join("skip_b").exists());
    assert_eq!(fs::read(recv_b.join("sub/item.txt")).unwrap(), b"nested");

    // 6. Borrowed pool execution under `parallel` feature.
    #[cfg(feature = "parallel")]
    {
        let recv_pool = dir.path().join("recv_pool");
        let pool = Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(2)
                .build()
                .expect("pool"),
        );
        let mut pool_cfg = SyncStreamConfig::default().with_parallel_leaf_pool(Arc::clone(&pool));
        pool_cfg.walker.input = DirectoryInput::Manifest(manifest);
        pool_cfg.walker.resources = Some(Arc::clone(&resources));
        let stream = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::create_only(
                &recv_pool,
                ScopeOptions::default(),
            )],
            pool_cfg,
        )
        .expect("bind pooled stream");
        let pool_report = stream
            .run_to_completion_in_pool(&pool)
            .expect("run in borrowed pool");
        assert_eq!(pool_report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(fs::read(recv_pool.join("sub/item.txt")).unwrap(), b"nested");
    }

    // 7. Per-lane failure receipt projection on a failed lane alongside a succeeding peer
    //    (using only public EffectPolicy error return — zero test-only fault hooks).
    struct RefuseKeepOnLane1 {
        inner: MirrorEffectPolicy,
    }

    impl EffectPolicy<()> for RefuseKeepOnLane1 {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            if builder.lane() == 1
                && (0..builder.len()).any(|i| builder.entry(i).name == OsStr::new("keep.txt"))
            {
                return Err(EffectError::refused(
                    "select",
                    "keep.txt",
                    "simulated surface policy refusal",
                ));
            }
            self.inner.select(builder)
        }
    }

    let recv_ok = dir.path().join("recv_ok");
    let recv_fail = dir.path().join("recv_fail");
    fs::create_dir_all(&recv_ok).unwrap();
    fs::create_dir_all(&recv_fail).unwrap();

    let fail_cfg = SyncStreamConfig::default().with_fail_policy(FailPolicy::ContinueOtherLanes);
    let stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        RefuseKeepOnLane1 {
            inner: MirrorEffectPolicy::default(),
        },
        &donor,
        vec![
            StreamLaneSpec::writer(&recv_ok, ScopeOptions::default()),
            StreamLaneSpec::writer(&recv_fail, ScopeOptions::default()),
        ],
        fail_cfg,
    )
    .expect("bind failure-receipt stream");
    let fail_report = stream
        .run_to_completion()
        .expect("run failure-receipt stream");
    assert_eq!(fail_report.lanes[0].outcome, LaneOutcome::Completed);
    let failed_lane: &StreamLaneReport = &fail_report.lanes[1];
    assert!(matches!(failed_lane.outcome, LaneOutcome::Failed { .. }));
    let failure: Failure = failed_lane
        .project_failure(&donor)
        .expect("projected Failure");
    let receipt: LaneFailureReceipt = failed_lane
        .project_failure_receipt(&donor)
        .expect("projected receipt");
    assert_eq!(failure.side(), Some(FailureSide::Target));
    assert_eq!(receipt.primary.side, Some(FailureSide::Target));
    assert!(matches!(
        receipt.primary.disposition,
        Some(FailureDisposition::PreRetirement)
    ));

    // 8. EnrichableLane lane-local enrichment contract check on public surface.
    let target_only_dir = dir.path().join("target_only");
    fs::create_dir_all(&target_only_dir).unwrap();
    fs::write(target_only_dir.join("keep.txt"), b"local").unwrap();
    let mut enrich_walker: Walker<_, (), ()> = Walker::bind_roots(
        MixedSidesPolicy,
        &donor,
        vec![LaneSpec::new(&target_only_dir), LaneSpec::new(&recv_ok)],
    )
    .expect("bind enrich walker");
    if let Some(Step::Group(mut visit)) = enrich_walker.next_step().expect("enrich step") {
        let mut lane0 = visit.lane_mut(0).expect("lane 0");
        let idx = (0..lane0.len())
            .find(|&i| lane0.entry(i).name == OsStr::new("keep.txt"))
            .expect("keep.txt slot");
        assert_eq!(
            lane0.entry_summary(idx).source_kind,
            SourceObservation::Observed(Available::Absent)
        );
        assert!(lane0.enrich_donor_link(idx).is_err());
        assert!(lane0.enrich_donor_attributes(idx).unwrap().is_none());
        assert_eq!(
            lane0
                .enrich_donor_xattrs(idx, XattrNamespace::UserOnly)
                .unwrap(),
            None
        );
        assert!(lane0.enrich_target_attributes(idx).unwrap().is_some());
        let _ = (CreateMode::VisibleDirect, Kind::File);
    }

    resources.clear_layout_cache();
}
