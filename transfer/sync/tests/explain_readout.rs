//! Comprehensive integration tests for the borrowed 1.0 receiver readout
//! (`design/roadmap/explain1.gpt63ax.md`, §"The small 1.0 contract" and §"Proof before promotion").
//!
//! Exercises:
//! 1. Mixed two-receiver replay (`a` shortened 3 dist files, `b` missing `pkg/`), quiet repeat,
//!    reversed receiver order (`b`, `a`), solo controls, donor-sharing savings, paired/opaque split,
//!    and independent disk/inode/symlink/empty-dir verification.
//! 2. Failed selection (unsupported FIFO at `pkg/idle/block` in `b`) + abandoned peer with real
//!    writes under both `FailPolicy::SoftFailFast` and `FailPolicy::ContinueOtherLanes`, plus
//!    all cold-path failure dispositions (`PreRetirement`, `RetiredUnfilled`,
//!    `PublishedCleanupFailed` + secondary cleanup receipts, `unpublished_aborted`, and unknown).
//! 3. Both "nothing happened" counterexamples (surplus file removal, xattr-only conformance)
//!    plus zero-length file installation.
//! 4. Caller pruning (`caller_pruned_children`) vs policy exclusion (`excluded_boundaries`) vs
//!    `PrunedAtRoot` vs stopped paired descent (`Coverage::Partial { pruned_children: 0 }`) vs
//!    live provisional `Active` snapshot, read-only observer lane (`ReadOnlyCounts`), and
//!    present vs absent `Summary` (`is_clean()`, `has_differences()`, and all 8 independent
//!    incomplete reasons).
//! 5. Sequential and pooled (`ParallelLeafWorkers::Pool`) parity with zero extra donor reads.
//! 6. Fast-path neutrality (`collect_observed_summary: false` retains zero paths and produces
//!    identical acquisitions, decisions, and effects).

mod support {
    pub mod explain_view;
}

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use diff_dirs_transfer_sync::__test_support::StreamFaults;
use diff_dirs_transfer_sync::{
    CopyPolicy, EffectError, EffectPolicy, FailPolicy, FailureDisposition, FailureSide, LaneMode,
    MirrorEffectPolicy, PublicationPolicy, ReplaceMode, ScopeOptions, SelectionBuilder,
    StreamLaneSpec, StreamSyncReport, SyncStream, SyncStreamConfig, WriteOperation, XattrNamespace,
    XattrSyncPolicy,
};
use diff_dirs_tree_compare::{EntryCounts, ScanState, Summary, WalkerError};
use diff_dirs_tree_inspect::Kind;
use diff_dirs_tree_inspect::observation::{
    Available, ChildDescent, EarlyHints, NameAdmission, ObservationPolicy, ObserveAll, PolicyError,
    RootAdmission, RootBinding, ShapeDecision, ShapeInput, SidePresence, SourceObservation,
};

use support::explain_view::{
    ChoiceReadout, CohortReadout, ComparisonSummaryReadout, ControlState, CoverageKind,
    IncompleteSummaryReasons, LaneBinding, SyncReadout,
};

struct Scratch {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let base =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/explain-readout");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix(&format!("{tag}-"))
            .tempdir_in(fs::canonicalize(&base).unwrap())
            .unwrap();
        let root = dir.path().to_path_buf();
        Self { _dir: dir, root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

fn ts(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

fn write_regular(path: impl AsRef<Path>, bytes: &[u8], mtime: SystemTime) {
    let p = path.as_ref();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, bytes).unwrap();
    fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
}

#[cfg(unix)]
fn create_symlink(target: &str, link: impl AsRef<Path>) {
    let p = link.as_ref();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    std::os::unix::fs::symlink(target, p).unwrap();
}

#[cfg(not(unix))]
fn create_symlink(target: &str, link: impl AsRef<Path>) {
    write_regular(link, target.as_bytes(), ts(1_750_000_000));
}

#[cfg(unix)]
fn file_inode(path: &Path) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path).unwrap();
    (m.dev(), m.ino())
}

#[cfg(unix)]
fn set_mode(path: impl AsRef<Path>, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path.as_ref(), fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn make_fifo(path: &Path) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
    assert_eq!(
        rc,
        0,
        "mkfifo({path:?}) failed: {}",
        io::Error::last_os_error()
    );
}

#[cfg(unix)]
fn try_set_user_xattr(path: &Path, name: &[u8], value: &[u8]) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let c_name = CString::new(name).unwrap();
    let rc = unsafe {
        libc::lsetxattr(
            c_path.as_ptr(),
            c_name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };
    if rc == 0 {
        true
    } else {
        let err = io::Error::last_os_error();
        if matches!(err.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOSYS)) {
            false
        } else {
            panic!("unexpected lsetxattr failure on {path:?}: {err}");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeNode {
    WorkspaceRoot,
    PkgRoute,
    SelectedMirror,
}

#[derive(Clone, Copy, Debug, Default)]
struct SelectedRootsObs {
    xattrs: Option<XattrNamespace>,
}

impl ObservationPolicy for SelectedRootsObs {
    type Context = ScopeNode;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<ScopeNode>, PolicyError> {
        let base = ObserveAll::including_one_sided();
        match base.bind_root(root)? {
            RootAdmission::Enter { sides, .. } => Ok(RootAdmission::Enter {
                context: ScopeNode::WorkspaceRoot,
                sides,
            }),
            RootAdmission::Prune => Ok(RootAdmission::Prune),
        }
    }

    fn names(
        &self,
        ctx: &ScopeNode,
        _parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        match ctx {
            ScopeNode::WorkspaceRoot => {
                if name == "pkg" {
                    NameAdmission::Observe
                } else {
                    NameAdmission::Prune
                }
            }
            ScopeNode::PkgRoute => {
                if name == "cache" || name == "dist" || name == "idle" {
                    NameAdmission::Observe
                } else {
                    NameAdmission::Prune
                }
            }
            ScopeNode::SelectedMirror => NameAdmission::Observe,
        }
    }

    fn shape(
        &self,
        ctx: &ScopeNode,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<ScopeNode>, PolicyError> {
        let mut obs = ObserveAll::including_one_sided();
        if let Some(ns) = self.xattrs {
            obs = obs.with_xattrs(ns);
        }
        let base = obs.shape(&(), input)?;
        let next_ctx = match ctx {
            ScopeNode::WorkspaceRoot => ScopeNode::PkgRoute,
            ScopeNode::PkgRoute | ScopeNode::SelectedMirror => ScopeNode::SelectedMirror,
        };
        Ok(ShapeDecision {
            assessment: base.assessment,
            demands: base.demands,
            default_descent: base.default_descent.map(|d| ChildDescent {
                sides: d.sides,
                context: next_ctx,
            }),
        })
    }
}

#[derive(Clone, Debug, Default)]
struct SelectedRootsEffect {
    mirror: MirrorEffectPolicy,
}

impl EffectPolicy<ScopeNode> for SelectedRootsEffect {
    fn select(&self, builder: &mut SelectionBuilder<'_, ScopeNode>) -> Result<(), EffectError> {
        if *builder.context() != ScopeNode::WorkspaceRoot {
            return self.mirror.select(builder);
        }
        for i in 0..builder.len() {
            let summary = builder.entry_summary(i);
            match (summary.source_kind, summary.target_kind) {
                (
                    SourceObservation::Observed(Available::Present(Kind::Directory)),
                    Available::Present(Kind::Directory),
                ) => builder.traverse_dir(i, ScopeNode::PkgRoute)?,
                (
                    SourceObservation::Observed(Available::Present(Kind::Directory)),
                    Available::Absent,
                ) => builder.create_if_needed(i, ScopeNode::PkgRoute)?,
                _ => return self.mirror.select(builder),
            }
        }
        Ok(())
    }
}

fn donor_p_bytes() -> Vec<u8> {
    (0..65_536).map(|i| ((i * 31 + 7) & 0xff) as u8).collect()
}

fn donor_dist_bytes(idx: usize) -> Vec<u8> {
    vec![b'a' + (idx as u8); 64]
}

fn populate_explain_donor(root: &Path, mtime: SystemTime) {
    fs::create_dir_all(root).unwrap();
    write_regular(root.join("tracked"), b"tracked-payload\n", mtime);
    write_regular(root.join(".gitignore"), b"pkg/*/\nother/\n", mtime);
    write_regular(root.join("other/ignored.txt"), b"outside-scope", mtime);

    write_regular(root.join("pkg/cache/p"), &donor_p_bytes(), mtime);
    create_symlink("p", root.join("pkg/cache/link"));
    for idx in 1..=3 {
        write_regular(
            root.join(format!("pkg/dist/f{idx}")),
            &donor_dist_bytes(idx),
            mtime,
        );
    }
    fs::create_dir_all(root.join("pkg/idle")).unwrap();
}

fn populate_tracked_only(root: &Path, mtime: SystemTime) {
    fs::create_dir_all(root).unwrap();
    write_regular(root.join("tracked"), b"tracked-payload\n", mtime);
    write_regular(root.join(".gitignore"), b"pkg/*/\nother/\n", mtime);
    write_regular(root.join("other/ignored.txt"), b"outside-scope", mtime);
}

fn verify_pkg_disk_payload(receiver: &Path) {
    assert_eq!(fs::read(receiver.join("pkg/cache/p")).unwrap(), donor_p_bytes());
    #[cfg(unix)]
    {
        let link_meta = fs::symlink_metadata(receiver.join("pkg/cache/link")).unwrap();
        assert!(link_meta.file_type().is_symlink());
        assert_eq!(
            fs::read_link(receiver.join("pkg/cache/link")).unwrap(),
            PathBuf::from("p")
        );
    }
    for idx in 1..=3 {
        assert_eq!(
            fs::read(receiver.join(format!("pkg/dist/f{idx}"))).unwrap(),
            donor_dist_bytes(idx)
        );
    }
    let idle = receiver.join("pkg/idle");
    assert!(fs::symlink_metadata(&idle).unwrap().file_type().is_dir());
    assert_eq!(fs::read_dir(&idle).unwrap().count(), 0);
}

fn run_selected_cohort(
    donor: &Path,
    lanes: &[(&str, &Path, LaneMode)],
    config: SyncStreamConfig,
    obs: SelectedRootsObs,
    effect: SelectedRootsEffect,
) -> Result<StreamSyncReport, WalkerError> {
    let specs = lanes
        .iter()
        .map(|(_, path, mode)| StreamLaneSpec {
            target_root: (*path).to_path_buf(),
            mode: mode.clone(),
            operation: WriteOperation::Mirror,
            absent_root_mode: 0o755,
        })
        .collect();
    SyncStream::bind(obs, effect, donor, specs, config).and_then(SyncStream::run_to_completion)
}

// ---------------------------------------------------------------------------
// 1. Mixed two-receiver replay + quiet repeat + reversed order + solo controls
// ---------------------------------------------------------------------------

#[test]
fn mixed_two_receiver_replay_quiet_repeat_reversed_order_and_solo_controls() {
    let mtime = ts(1_750_000_000);
    let dirty_mtime = ts(1_750_000_005);
    let writer_mode =
        LaneMode::Writer(ScopeOptions::default().with_copy_policy(CopyPolicy::ReflinkOrCopy));

    // Helper to build a fresh mixed fixture (donor + a with 3 shortened dist files + b missing pkg/)
    let build_fixture = |tag: &str| {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        let a = s.path("a");
        let b = s.path("b");
        populate_explain_donor(&donor, mtime);
        populate_explain_donor(&a, mtime);
        for idx in 1..=3 {
            write_regular(a.join(format!("pkg/dist/f{idx}")), b"x", dirty_mtime);
        }
        populate_tracked_only(&b, mtime);
        (s, donor, a, b)
    };

    // --- 1a. Joined run (a, b) ---
    let (_s_ab, donor_ab, a_ab, b_ab) = build_fixture("joined-ab");
    #[cfg(unix)]
    let a_p_inode_before = file_inode(&a_ab.join("pkg/cache/p"));

    let lanes_ab = [
        ("a", a_ab.as_path(), writer_mode.clone()),
        ("b", b_ab.as_path(), writer_mode.clone()),
    ];
    let rep_ab = run_selected_cohort(
        &donor_ab,
        &lanes_ab,
        SyncStreamConfig::default().with_fail_policy(FailPolicy::SoftFailFast),
        SelectedRootsObs::default(),
        SelectedRootsEffect::default(),
    )
    .unwrap();

    let bindings_ab = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a_ab,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b_ab,
        },
    ];
    let readout_ab = CohortReadout::from_report(&donor_ab, &bindings_ab, &rep_ab);
    let rendered_ab = readout_ab.to_string();

    // Disk outcomes: exact bytes, literal symlink, empty idle/, preserved `a/pkg/cache/p` inode,
    // and three distinct inodes across donor, `a`, and `b`.
    verify_pkg_disk_payload(&a_ab);
    verify_pkg_disk_payload(&b_ab);
    #[cfg(unix)]
    {
        assert_eq!(
            file_inode(&a_ab.join("pkg/cache/p")),
            a_p_inode_before,
            "unchanged pkg/cache/p on receiver a must keep its inode"
        );
        let inodes: BTreeSet<(u64, u64)> = [
            file_inode(&donor_ab.join("pkg/cache/p")),
            file_inode(&a_ab.join("pkg/cache/p")),
            file_inode(&b_ab.join("pkg/cache/p")),
        ]
        .into_iter()
        .collect();
        assert_eq!(inodes.len(), 3, "donor, a, and b must have separate inodes for p");
    }

    // Cohort donor charged once for the batch: 5 listings (5 paired, 0 opaque), 9 metadata, 1 link.
    assert_eq!(readout_ab.donor.listings, 5);
    assert_eq!(readout_ab.donor.paired_listings, 5);
    assert_eq!(readout_ab.donor.opaque_listings, 0);
    assert_eq!(readout_ab.donor.metadata_acquisitions, 9);
    assert_eq!(readout_ab.donor.link_acquisitions, 1);
    assert_eq!(readout_ab.donor.xattr_acquisitions, 0);
    assert!(rendered_ab.contains("cohort donor (once for batch): listings=5 (paired=5, opaque=0)"));

    // Receiver a readout
    let la = &readout_ab.lanes[0];
    assert_eq!(la.name, "a");
    assert_eq!(la.control, ControlState::Completed);
    assert!(la.policy_satisfied);
    assert_eq!(la.coverage.excluded_boundaries, 3);
    assert_eq!(la.coverage.abandoned_obligations, 0);
    assert_eq!(la.comparison_summary, ComparisonSummaryReadout::Unavailable);
    assert_eq!(
        la.choice,
        ChoiceReadout::Writer {
            planned: 3,
            lazy_ancestors_materialized: 0,
            policy_retained: 0,
            policy_deviated: 0,
        }
    );
    let va = la.visible.as_ref().unwrap();
    assert!(!va.no_reported_effects);
    assert_eq!(va.progress.files_reflinked + va.progress.files_copied, 3);
    assert_eq!(va.progress.bytes_reflinked + va.progress.bytes_copied, 192);
    assert_eq!(la.target_observation.target_listings, 5);
    assert_eq!(la.target_observation.target_metadata_acquisitions, 9);
    assert_eq!(la.target_observation.target_link_acquisitions, 1);
    assert_eq!(la.target_observation.comparisons_evaluated, 5);

    // Receiver b readout
    let lb = &readout_ab.lanes[1];
    assert_eq!(lb.name, "b");
    assert_eq!(lb.control, ControlState::Completed);
    assert!(lb.policy_satisfied);
    assert_eq!(lb.coverage.excluded_boundaries, 3);
    assert_eq!(
        lb.choice,
        ChoiceReadout::Writer {
            planned: 9,
            lazy_ancestors_materialized: 1,
            policy_retained: 0,
            policy_deviated: 0,
        }
    );
    let vb = lb.visible.as_ref().unwrap();
    assert!(!vb.no_reported_effects);
    assert_eq!(vb.progress.files_reflinked + vb.progress.files_copied, 4);
    assert_eq!(
        vb.progress.bytes_reflinked + vb.progress.bytes_copied,
        65_536 + 192
    );
    assert_eq!(vb.progress.symlinks_created, 1);
    assert_eq!(vb.progress.directories_created, 4);
    assert_eq!(lb.target_observation.target_listings, 1);
    assert_eq!(lb.target_observation.target_metadata_acquisitions, 0);
    assert_eq!(lb.target_observation.target_link_acquisitions, 0);
    assert_eq!(lb.target_observation.comparisons_evaluated, 0);

    // --- 1b. Quiet repeat on (a, b) with collect_observed_summary=false ---
    let rep_repeat = run_selected_cohort(
        &donor_ab,
        &lanes_ab,
        SyncStreamConfig::default().with_fail_policy(FailPolicy::SoftFailFast),
        SelectedRootsObs::default(),
        SelectedRootsEffect::default(),
    )
    .unwrap();
    let readout_repeat = CohortReadout::from_report(&donor_ab, &bindings_ab, &rep_repeat);
    let rendered_repeat = readout_repeat.to_string();

    assert_eq!(readout_repeat.donor.listings, 5);
    assert_eq!(readout_repeat.donor.metadata_acquisitions, 9);
    assert_eq!(readout_repeat.donor.link_acquisitions, 1);
    assert_eq!(rep_repeat.metrics.observation.comparisons_evaluated, 10);
    assert_eq!(
        rep_repeat.metrics.observation.target_metadata_acquisitions,
        18
    );

    for lane in &readout_repeat.lanes {
        assert_eq!(lane.control, ControlState::Completed);
        assert!(lane.policy_satisfied);
        assert_eq!(lane.comparison_summary, ComparisonSummaryReadout::Unavailable);
        assert_eq!(lane.coverage.excluded_boundaries, 3);
        assert_eq!(lane.target_observation.target_listings, 5);
        assert_eq!(lane.target_observation.target_metadata_acquisitions, 9);
        assert_eq!(lane.target_observation.target_link_acquisitions, 1);
        assert_eq!(lane.target_observation.comparisons_evaluated, 5);
        assert_eq!(
            lane.choice,
            ChoiceReadout::Writer {
                planned: 0,
                lazy_ancestors_materialized: 0,
                policy_retained: 0,
                policy_deviated: 0,
            }
        );
        let vis = lane.visible.as_ref().unwrap();
        assert_eq!(vis.visible_completed, 0);
        assert!(vis.no_reported_effects);
    }
    assert!(rendered_repeat.contains("comparison_summary=unavailable"));
    assert!(rendered_repeat.contains("no reported effects"));

    // --- 1c. Reversed receiver order (b, a) ---
    let (_s_ba, donor_ba, a_ba, b_ba) = build_fixture("joined-ba");
    let lanes_ba = [
        ("b", b_ba.as_path(), writer_mode.clone()),
        ("a", a_ba.as_path(), writer_mode.clone()),
    ];
    let rep_ba = run_selected_cohort(
        &donor_ba,
        &lanes_ba,
        SyncStreamConfig::default().with_fail_policy(FailPolicy::SoftFailFast),
        SelectedRootsObs::default(),
        SelectedRootsEffect::default(),
    )
    .unwrap();
    let bindings_ba = [
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b_ba,
        },
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a_ba,
        },
    ];
    let readout_ba = CohortReadout::from_report(&donor_ba, &bindings_ba, &rep_ba);

    verify_pkg_disk_payload(&a_ba);
    verify_pkg_disk_payload(&b_ba);
    assert_eq!(readout_ba.donor, readout_ab.donor);
    // Lane 0 is `b`, lane 1 is `a`: per-receiver counts match (a, b) identically.
    assert_eq!(readout_ba.lanes[0].choice, readout_ab.lanes[1].choice);
    assert_eq!(
        readout_ba.lanes[0].visible.as_ref().unwrap().progress,
        readout_ab.lanes[1].visible.as_ref().unwrap().progress
    );
    assert_eq!(
        readout_ba.lanes[0].target_observation,
        readout_ab.lanes[1].target_observation
    );
    assert_eq!(readout_ba.lanes[1].choice, readout_ab.lanes[0].choice);
    assert_eq!(
        readout_ba.lanes[1].visible.as_ref().unwrap().progress,
        readout_ab.lanes[0].visible.as_ref().unwrap().progress
    );
    assert_eq!(
        readout_ba.lanes[1].target_observation,
        readout_ab.lanes[0].target_observation
    );

    // --- 1d. Solo controls vs joined donor counts (1x joined vs 2x solo sum) ---
    let (_s_solo_a, donor_sa, a_sa, _) = build_fixture("solo-a");
    let (_s_solo_b, donor_sb, _, b_sb) = build_fixture("solo-b");

    let rep_solo_a = run_selected_cohort(
        &donor_sa,
        &[("a", a_sa.as_path(), writer_mode.clone())],
        SyncStreamConfig::default(),
        SelectedRootsObs::default(),
        SelectedRootsEffect::default(),
    )
    .unwrap();
    let rep_solo_b = run_selected_cohort(
        &donor_sb,
        &[("b", b_sb.as_path(), writer_mode.clone())],
        SyncStreamConfig::default(),
        SelectedRootsObs::default(),
        SelectedRootsEffect::default(),
    )
    .unwrap();

    let bindings_sa = [LaneBinding {
        name: "a",
        mode: &writer_mode,
        target_root: &a_sa,
    }];
    let bindings_sb = [LaneBinding {
        name: "b",
        mode: &writer_mode,
        target_root: &b_sb,
    }];
    let ro_sa = CohortReadout::from_report(&donor_sa, &bindings_sa, &rep_solo_a);
    let ro_sb = CohortReadout::from_report(&donor_sb, &bindings_sb, &rep_solo_b);

    // Solo donor work sums to 2x joined donor work (10/18/2 vs 5/9/1).
    assert_eq!(
        ro_sa.donor.listings + ro_sb.donor.listings,
        readout_ab.donor.listings * 2
    );
    assert_eq!(
        ro_sa.donor.metadata_acquisitions + ro_sb.donor.metadata_acquisitions,
        readout_ab.donor.metadata_acquisitions * 2
    );
    assert_eq!(
        ro_sa.donor.link_acquisitions + ro_sb.donor.link_acquisitions,
        readout_ab.donor.link_acquisitions * 2
    );
    // Solo `b` had 1 paired + 4 opaque donor listings; joined cohort had 5 paired + 0 opaque.
    assert_eq!(ro_sb.donor.paired_listings, 1);
    assert_eq!(ro_sb.donor.opaque_listings, 4);
    assert_eq!(readout_ab.donor.paired_listings, 5);
    assert_eq!(readout_ab.donor.opaque_listings, 0);

    // Each solo lane matches its joined counterpart identically.
    assert_eq!(ro_sa.lanes[0].choice, readout_ab.lanes[0].choice);
    assert_eq!(
        ro_sa.lanes[0].target_observation,
        readout_ab.lanes[0].target_observation
    );
    assert_eq!(ro_sb.lanes[0].choice, readout_ab.lanes[1].choice);
    assert_eq!(
        ro_sb.lanes[0].target_observation,
        readout_ab.lanes[1].target_observation
    );

    // --- 1e. Bind error without a report stays its own SyncReadout::RunError ---
    let missing_donor = _s_ab.path("does-not-exist");
    let err_res = run_selected_cohort(
        &missing_donor,
        &lanes_ab,
        SyncStreamConfig::default(),
        SelectedRootsObs::default(),
        SelectedRootsEffect::default(),
    );
    assert!(err_res.is_err());
    let err_readout = SyncReadout::from_result(&missing_donor, &bindings_ab, &err_res);
    assert!(matches!(err_readout, SyncReadout::RunError(_)));
    assert!(err_readout.to_string().contains("sync error (no report returned)"));
}

// ---------------------------------------------------------------------------
// 2. Failed selection + abandoned peer with real writes + failure dispositions
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn failed_selection_fifo_and_abandoned_peer_preserve_real_writes_across_fail_policies() {
    let mtime = ts(1_750_000_000);
    let dirty_mtime = ts(1_750_000_010);
    let writer_mode =
        LaneMode::Writer(ScopeOptions::default().with_copy_policy(CopyPolicy::ReflinkOrCopy));

    let run_fifo_case = |tag: &str, fail_policy: FailPolicy| {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        let a = s.path("a");
        let b = s.path("b");
        populate_explain_donor(&donor, mtime);
        populate_explain_donor(&a, mtime);
        populate_explain_donor(&b, mtime);

        // Shorten the 65,536-byte file `pkg/cache/p` on BOTH receivers.
        write_regular(a.join("pkg/cache/p"), b"short-a", dirty_mtime);
        write_regular(b.join("pkg/cache/p"), b"short-b", dirty_mtime);
        // Obstruct `b` with an unsupported FIFO under the last root `pkg/idle/block`.
        make_fifo(&b.join("pkg/idle/block"));

        let lanes = [
            ("a", a.as_path(), writer_mode.clone()),
            ("b", b.as_path(), writer_mode.clone()),
        ];
        let rep = run_selected_cohort(
            &donor,
            &lanes,
            SyncStreamConfig::default().with_fail_policy(fail_policy),
            SelectedRootsObs::default(),
            SelectedRootsEffect::default(),
        )
        .unwrap();

        // Both files were repaired back to 65,536 bytes on disk, and the FIFO survived in `b`.
        assert_eq!(fs::read(a.join("pkg/cache/p")).unwrap(), donor_p_bytes());
        assert_eq!(fs::read(b.join("pkg/cache/p")).unwrap(), donor_p_bytes());
        assert!(b.join("pkg/idle/block").symlink_metadata().is_ok());

        (s, donor, a, b, rep)
    };

    // --- 2a. SoftFailFast: `a` is Aborted with real write preserved; `b` is Failed with typed receipt ---
    let (_s_ff, donor_ff, a_ff, b_ff, rep_ff) =
        run_fifo_case("fifo-soft-fail-fast", FailPolicy::SoftFailFast);
    let bindings_ff = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a_ff,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b_ff,
        },
    ];
    let ro_ff = CohortReadout::from_report(&donor_ff, &bindings_ff, &rep_ff);
    let text_ff = ro_ff.to_string();

    let la = &ro_ff.lanes[0];
    assert_eq!(la.control, ControlState::Aborted);
    assert!(!la.policy_satisfied);
    let va = la.visible.as_ref().unwrap();
    assert!(!va.no_reported_effects);
    assert_eq!(va.progress.files_reflinked + va.progress.files_copied, 1);
    assert_eq!(
        va.progress.bytes_reflinked + va.progress.bytes_copied,
        65_536
    );
    let fa = la.failure.as_ref().expect("aborted peer carries FailureReadout");
    assert!(fa.is_abort);
    assert_eq!(fa.receipt.primary.side, None);
    assert_eq!(fa.receipt.primary.disposition, None);
    assert_eq!(fa.receipt.completed, *va.progress);
    assert_eq!(fa.receipt.visible_completed, va.visible_completed);

    let lb = &ro_ff.lanes[1];
    assert_eq!(lb.control, ControlState::Failed);
    assert!(!lb.policy_satisfied);
    let vb = lb.visible.as_ref().unwrap();
    assert!(!vb.no_reported_effects);
    assert_eq!(vb.progress.files_reflinked + vb.progress.files_copied, 1);
    assert_eq!(
        vb.progress.bytes_reflinked + vb.progress.bytes_copied,
        65_536
    );
    let fb = lb.failure.as_ref().expect("failed lane carries FailureReadout");
    assert!(!fb.is_abort);
    assert_eq!(fb.receipt.primary.side, Some(FailureSide::Target));
    assert_eq!(
        fb.receipt.primary.disposition,
        Some(FailureDisposition::PreRetirement)
    );
    assert_eq!(fb.receipt.primary.relative, PathBuf::from("pkg/idle/block"));
    assert_eq!(fb.receipt.completed, *vb.progress);
    assert!(text_ff.contains("control=aborted"));
    assert!(text_ff.contains("control=failed"));
    assert!(text_ff.contains("side=target  disposition=pre_retirement"));
    assert!(text_ff.contains("side=unknown  disposition=unknown"));
    assert!(text_ff.contains("65536 logical B"));
    assert!(!text_ff.contains("no reported effects"));

    // --- 2b. ContinueOtherLanes: `a` completes cleanly, `b` fails with receipt + preserved write ---
    let (_s_cl, donor_cl, a_cl, b_cl, rep_cl) =
        run_fifo_case("fifo-continue-lanes", FailPolicy::ContinueOtherLanes);
    let bindings_cl = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a_cl,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b_cl,
        },
    ];
    let ro_cl = CohortReadout::from_report(&donor_cl, &bindings_cl, &rep_cl);

    assert_eq!(ro_cl.lanes[0].control, ControlState::Completed);
    assert!(ro_cl.lanes[0].policy_satisfied);
    assert!(ro_cl.lanes[0].failure.is_none());
    let va_cl = ro_cl.lanes[0].visible.as_ref().unwrap();
    assert_eq!(
        va_cl.progress.bytes_reflinked + va_cl.progress.bytes_copied,
        65_536
    );

    assert_eq!(ro_cl.lanes[1].control, ControlState::Failed);
    assert!(!ro_cl.lanes[1].policy_satisfied);
    let fb_cl = ro_cl.lanes[1].failure.as_ref().unwrap();
    assert_eq!(fb_cl.receipt.primary.side, Some(FailureSide::Target));
    assert_eq!(
        fb_cl.receipt.primary.disposition,
        Some(FailureDisposition::PreRetirement)
    );
    assert_eq!(
        fb_cl.receipt.completed.bytes_reflinked + fb_cl.receipt.completed.bytes_copied,
        65_536
    );
}

#[cfg(unix)]
#[test]
fn failure_dispositions_survival_counters_and_secondary_receipts_stay_distinct() {
    let mtime = ts(1_750_000_000);

    // --- A. Donor-side PreRetirement with zero visible effects -> NEVER "no reported effects" ---
    {
        let s = Scratch::new("fail-donor-preretire");
        let donor = s.path("donor");
        let target = s.path("target");
        write_regular(donor.join("a"), b"donor-data-longer", mtime);
        write_regular(target.join("a"), b"old-target", mtime);
        set_mode(donor.join("a"), 0o000);

        let mode = LaneMode::Writer(ScopeOptions::default());
        let rep = SyncStream::bind(
            ObserveAll::default(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        set_mode(donor.join("a"), 0o644);

        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &target,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let lane = &ro.lanes[0];
        assert_eq!(lane.control, ControlState::Failed);
        assert!(!lane.policy_satisfied);
        assert!(!lane.visible.as_ref().unwrap().no_reported_effects);
        let fail = lane.failure.as_ref().unwrap();
        assert_eq!(fail.receipt.primary.side, Some(FailureSide::Donor));
        assert_eq!(
            fail.receipt.primary.disposition,
            Some(FailureDisposition::PreRetirement)
        );
        assert!(text.contains("none credited"));
        assert!(!text.contains("no reported effects"));
        assert!(text.contains("side=donor  disposition=pre_retirement"));
    }

    // --- B. RetiredUnfilled via DirectReplace post-retirement clone/install failure ---
    {
        let s = Scratch::new("fail-retired-unfilled");
        let donor = s.path("donor");
        let target = s.path("target");
        write_regular(donor.join("a"), b"new-longer-data", mtime);
        write_regular(target.join("a"), b"old-data", mtime);

        let faults = StreamFaults::new();
        faults.inject_clone_error("a", "injected post-retirement install failure");
        let opts = ScopeOptions::default().with_faults(faults);
        let mode = LaneMode::Writer(opts.clone());

        let rep = SyncStream::bind(
            ObserveAll::default(),
            MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &target,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let fail = ro.lanes[0].failure.as_ref().unwrap();
        assert_eq!(fail.receipt.primary.side, Some(FailureSide::Target));
        assert_eq!(
            fail.receipt.primary.disposition,
            Some(FailureDisposition::RetiredUnfilled)
        );
        assert!(text.contains("side=target  disposition=retired_unfilled"));
    }

    // --- C. InstalledVerificationUnmet (preserves install credit alongside unmet verification) ---
    #[cfg(target_os = "linux")]
    {
        use diff_dirs_transfer_sync::{
            SharingPolicy, SharingUnknownReason, SharingVerdict, UnknownSharingAction, mirror,
            pair_sharing_backend_available, probe_pair_sharing_fresh,
        };
        if pair_sharing_backend_available() {
            let s = Scratch::new("fail-verification-unmet");
            let donor = s.path("donor");
            let target = s.path("target");
            write_regular(donor.join("tiny.bin"), b"inline-small-payload", mtime);
            mirror(&donor, &target, CopyPolicy::Copy).unwrap();

            let probe =
                probe_pair_sharing_fresh(&donor.join("tiny.bin"), &target.join("tiny.bin"))
                    .unwrap();
            if matches!(
                probe.map(|p| p.verdict),
                Some(SharingVerdict::Unknown(reason))
                    if reason != SharingUnknownReason::BackendUnavailable
            ) {
                let opts = ScopeOptions::default().with_copy_policy(CopyPolicy::ReflinkRequired);
                let mode = LaneMode::Writer(opts.clone());
                let policy = MirrorEffectPolicy::default()
                    .with_replace_mode(ReplaceMode::DirectReplace)
                    .with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                        require_private_inode: false,
                        on_unknown: UnknownSharingAction::Renew,
                    });
                let rep = SyncStream::bind(
                    ObserveAll::default(),
                    policy,
                    &donor,
                    vec![StreamLaneSpec::writer(&target, opts)],
                    SyncStreamConfig::default(),
                )
                .unwrap()
                .run_to_completion()
                .unwrap();

                let bindings = [LaneBinding {
                    name: "a",
                    mode: &mode,
                    target_root: &target,
                }];
                let ro = CohortReadout::from_report(&donor, &bindings, &rep);
                let text = ro.to_string();
                let lane = &ro.lanes[0];
                let fail = lane.failure.as_ref().unwrap();
                assert_eq!(fail.receipt.primary.side, Some(FailureSide::Target));
                assert_eq!(
                    fail.receipt.primary.disposition,
                    Some(FailureDisposition::InstalledVerificationUnmet)
                );
                assert_eq!(lane.visible.as_ref().unwrap().progress.files_reflinked, 1);
                assert_eq!(fail.receipt.completed.files_reflinked, 1);
                assert!(text.contains("disposition=installed_verification_unmet"));
                assert!(!text.contains("no reported effects"));
            }
        }
    }

    // --- D. PublishedCleanupFailed + published_roots=1 + ordered secondary receipt ---
    {
        let s = Scratch::new("fail-published-cleanup");
        let donor = s.path("donor");
        let target = s.path("target"); // absent target root under 0755 parent -> Tier 2 wrapper
        write_regular(donor.join("file.txt"), b"published-payload", mtime);
        set_mode(&s.root, 0o755);

        let faults = StreamFaults::new();
        faults.inject_wrapper_cleanup_error("", "injected wrapper rmdir failure");
        faults.inject_cleanup_error("", "injected root unwind cleanup failure");
        let opts = ScopeOptions::default()
            .with_copy_policy(CopyPolicy::Copy)
            .with_publication(PublicationPolicy::RequirePrivate)
            .with_faults(faults);
        let mode = LaneMode::Writer(opts.clone());

        let rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &target,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let lane = &ro.lanes[0];
        let fail = lane.failure.as_ref().unwrap();
        assert_eq!(fail.published_roots, 1);
        assert_eq!(fail.unpublished_aborted, 0);
        assert_eq!(
            fail.receipt.primary.disposition,
            Some(FailureDisposition::PublishedCleanupFailed)
        );
        assert_eq!(fail.receipt.secondary.len(), 1);
        assert_eq!(fail.receipt.secondary[0].stage, "cleanup");
        assert_eq!(fail.receipt.secondary[0].side, Some(FailureSide::Target));
        assert_eq!(
            fail.receipt.secondary[0].disposition,
            Some(FailureDisposition::PublishedCleanupFailed)
        );
        assert!(lane.visible.as_ref().unwrap().visible_completed >= 2);
        assert!(text.contains("published_roots=1"));
        assert!(text.contains("disposition=published_cleanup_failed"));
        assert!(text.contains("secondary[0]:"));
    }

    // --- E. Unpublished private stage discarded on failure -> unpublished_aborted > 0 + secondary ---
    {
        let s = Scratch::new("fail-unpublished-aborted");
        let donor = s.path("donor");
        let target = s.path("target");
        write_regular(donor.join("sub/a.txt"), b"first-staged", mtime);
        write_regular(donor.join("sub/b.txt"), b"second-fails", mtime);
        fs::create_dir_all(&target).unwrap();
        set_mode(&target, 0o755);

        let faults = StreamFaults::new();
        faults.inject_write_error("sub/b.txt", "injected staged write failure");
        faults.inject_cleanup_error("sub", "injected unwind cleanup error");
        let opts = ScopeOptions::default()
            .with_publication(PublicationPolicy::RequirePrivate)
            .with_faults(faults);
        let mode = LaneMode::Writer(opts.clone());

        let rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::RequirePrivate),
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &target,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let lane = &ro.lanes[0];
        let fail = lane.failure.as_ref().unwrap();
        assert_eq!(fail.published_roots, 0);
        assert!(
            fail.unpublished_aborted >= 1,
            "discarded private staged file must appear in unpublished_aborted"
        );
        assert_eq!(lane.visible.as_ref().unwrap().visible_completed, 0);
        assert!(!fail.receipt.secondary.is_empty());
        assert!(text.contains("unpublished_aborted="));
        assert!(text.contains("secondary[0]:"));
        assert!(!text.contains("no reported effects"));
    }
}

// ---------------------------------------------------------------------------
// 3. The two "nothing happened" counterexamples + zero-length file install
// ---------------------------------------------------------------------------

#[test]
fn nothing_happened_counterexamples_surplus_removal_xattr_only_and_zero_length_install() {
    let mtime = ts(1_750_000_000);

    // --- 3a. Surplus file deletion: files_removed=1, NOT "no reported effects" ---
    {
        let s = Scratch::new("counterexample-removal");
        let donor = s.path("donor");
        let a = s.path("a");
        populate_explain_donor(&donor, mtime);
        populate_explain_donor(&a, mtime);
        write_regular(a.join("pkg/dist/surplus.txt"), b"delete-me", mtime);

        let mode = LaneMode::Writer(ScopeOptions::default());
        let rep = run_selected_cohort(
            &donor,
            &[("a", a.as_path(), mode.clone())],
            SyncStreamConfig::default(),
            SelectedRootsObs::default(),
            SelectedRootsEffect::default(),
        )
        .unwrap();

        assert!(!a.join("pkg/dist/surplus.txt").exists());
        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &a,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let vis = ro.lanes[0].visible.as_ref().unwrap();
        assert_eq!(vis.progress.files_removed, 1);
        assert_eq!(vis.progress.files_reflinked, 0);
        assert_eq!(vis.progress.files_copied, 0);
        assert!(!vis.no_reported_effects);
        assert!(text.contains("1 file removed"));
        assert!(!text.contains("no reported effects"));
    }

    // --- 3b. Xattr-only conformance: planned=0, Progress all 0, xattrs_conformed=1 ---
    #[cfg(unix)]
    {
        let s = Scratch::new("counterexample-xattr-only");
        let donor = s.path("donor");
        let a = s.path("a");
        populate_explain_donor(&donor, mtime);
        populate_explain_donor(&a, mtime);

        if try_set_user_xattr(&a.join("pkg/idle"), b"user.marker", b"stale") {
            let opts = ScopeOptions::default()
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly));
            let mode = LaneMode::Writer(opts);
            let rep = run_selected_cohort(
                &donor,
                &[("a", a.as_path(), mode.clone())],
                SyncStreamConfig::default(),
                SelectedRootsObs {
                    xattrs: Some(XattrNamespace::UserOnly),
                },
                SelectedRootsEffect {
                    mirror: MirrorEffectPolicy::default()
                        .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
                },
            )
            .unwrap();

            let bindings = [LaneBinding {
                name: "a",
                mode: &mode,
                target_root: &a,
            }];
            let ro = CohortReadout::from_report(&donor, &bindings, &rep);
            let text = ro.to_string();
            let lane = &ro.lanes[0];
            assert_eq!(lane.control, ControlState::Completed);
            assert!(lane.policy_satisfied);
            assert_eq!(
                lane.choice,
                ChoiceReadout::Writer {
                    planned: 0,
                    lazy_ancestors_materialized: 0,
                    policy_retained: 0,
                    policy_deviated: 0,
                }
            );
            let vis = lane.visible.as_ref().unwrap();
            assert_eq!(*vis.progress, Default::default());
            assert_eq!(vis.xattrs_conformed, 1);
            assert!(!vis.no_reported_effects);
            assert!(text.contains("1 xattr conformed"));
            assert!(text.contains("xattrs_conformed=1"));
            assert!(!text.contains("no reported effects"));
        }
    }

    // --- 3c. Zero-length file install: 0 bytes still reports the installed file ---
    {
        let s = Scratch::new("counterexample-zero-len");
        let donor = s.path("donor");
        let target = s.path("target");
        write_regular(donor.join("empty.bin"), b"", mtime);
        fs::create_dir_all(&target).unwrap();

        let mode = LaneMode::Writer(ScopeOptions::default());
        let rep = SyncStream::bind(
            ObserveAll::default(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &target,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let vis = ro.lanes[0].visible.as_ref().unwrap();
        assert_eq!(vis.progress.files_copied, 1);
        assert_eq!(vis.progress.bytes_copied, 0);
        assert!(!vis.no_reported_effects);
        assert!(text.contains("1 copy [0 logical B]"));
        assert!(!text.contains("no reported effects"));
    }
}

// ---------------------------------------------------------------------------
// 4. Caller pruning, PrunedAtRoot, stopped paired descent, ReadOnly, Summary
// ---------------------------------------------------------------------------

#[test]
fn caller_pruning_pruned_at_root_stopped_paired_reader_and_summary_predicates() {
    let mtime = ts(1_750_000_000);

    // --- 4a. Caller pruning vs live Active provisional snapshot ---
    {
        let s = Scratch::new("caller-prune-and-provisional");
        let donor = s.path("donor");
        let target = s.path("target");
        write_regular(donor.join("root.txt"), b"root", mtime);
        write_regular(donor.join("required/item.txt"), b"must-copy", mtime);
        write_regular(target.join("root.txt"), b"root", mtime);

        let mode = LaneMode::Writer(ScopeOptions::default());
        let mut stream = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap();
        assert!(stream.step_once().unwrap());
        assert_eq!(stream.prune_pending_children(0), 1);

        let bindings = [LaneBinding {
            name: "a",
            mode: &mode,
            target_root: &target,
        }];

        // Provisional live snapshot
        let snap = stream.report_snapshot();
        let ro_snap = CohortReadout::from_report(&donor, &bindings, &snap);
        let snap_lane = &ro_snap.lanes[0];
        assert_eq!(snap_lane.control, ControlState::ActiveProvisional);
        assert!(snap_lane.is_provisional);
        assert!(!snap_lane.policy_satisfied);
        assert!(!snap_lane.visible.as_ref().unwrap().no_reported_effects);
        assert!(ro_snap.to_string().contains("control=active(provisional)"));

        // Terminal report: Completed, yet policy_satisfied == false due to caller_pruned_children == 1
        let rep = stream.run_to_completion().unwrap();
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let lane = &ro.lanes[0];
        assert_eq!(lane.control, ControlState::Completed);
        assert!(!lane.is_provisional);
        assert!(!lane.policy_satisfied);
        assert_eq!(lane.caller_pruned_children, 1);
        assert_eq!(lane.coverage.abandoned_obligations, 1);
        assert_eq!(lane.coverage.excluded_boundaries, 0);
        assert_eq!(
            lane.coverage.kind,
            CoverageKind::Partial { pruned_children: 1 }
        );
        assert!(!lane.visible.as_ref().unwrap().no_reported_effects);
        assert!(text.contains("control=completed  provisional=false  policy=unsatisfied"));
        assert!(text.contains("abandoned_obligations=1"));
        assert!(!text.contains("no reported effects"));
    }

    // --- 4b. Explicit PrunedAtRoot ---
    {
        struct PruneRootObs;
        impl ObservationPolicy for PruneRootObs {
            type Context = ();
            fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
                Ok(RootAdmission::Prune)
            }
            fn shape(
                &self,
                _ctx: &(),
                input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                ObserveAll::default().shape(&(), input)
            }
        }

        let s = Scratch::new("pruned-at-root");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir_all(&donor).unwrap();
        fs::create_dir_all(&target).unwrap();

        let mode = LaneMode::Writer(ScopeOptions::default());
        let rep = SyncStream::bind(
            PruneRootObs,
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let bindings = [LaneBinding {
            name: "root_pruned",
            mode: &mode,
            target_root: &target,
        }];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();
        let lane = &ro.lanes[0];
        assert_eq!(lane.control, ControlState::PrunedAtRoot);
        assert!(lane.policy_satisfied);
        assert_eq!(lane.coverage.excluded_boundaries, 1);
        assert_eq!(lane.coverage.abandoned_obligations, 0);
        assert!(text.contains("control=pruned_at_root"));
    }

    // --- 4c. Stopped paired descent: Coverage::Partial { pruned_children: 0 } ---
    {
        struct StopPairedDocsObs;
        impl ObservationPolicy for StopPairedDocsObs {
            type Context = ();
            fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
                ObserveAll::default().bind_root(root)
            }
            fn shape(
                &self,
                _ctx: &(),
                input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                let mut dec = ObserveAll::default().shape(&(), input)?;
                if input.parent_rel.as_os_str().is_empty() && input.name == "docs" {
                    dec.default_descent = None;
                }
                Ok(dec)
            }
        }

        let s = Scratch::new("stopped-paired-zero-pruned");
        let donor = s.path("donor");
        let target = s.path("target");
        write_regular(donor.join("docs/a.txt"), b"same", mtime);
        write_regular(target.join("docs/a.txt"), b"same", mtime);
        write_regular(target.join("docs/local.txt"), b"hidden", mtime);

        let mode = LaneMode::ReadOnly;
        // Without Summary: reports Partial { pruned_children: 0 } without guessing focus vs stopped.
        let rep_no_sum = SyncStream::bind(
            StopPairedDocsObs,
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::read_only(&target)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        let bindings = [LaneBinding {
            name: "observer",
            mode: &mode,
            target_root: &target,
        }];
        let ro_no_sum = CohortReadout::from_report(&donor, &bindings, &rep_no_sum);
        let text_no_sum = ro_no_sum.to_string();
        let lane_no_sum = &ro_no_sum.lanes[0];
        assert_eq!(
            lane_no_sum.coverage.kind,
            CoverageKind::Partial { pruned_children: 0 }
        );
        assert_eq!(lane_no_sum.coverage.excluded_boundaries, 0);
        assert_eq!(lane_no_sum.coverage.abandoned_obligations, 0);
        assert_eq!(
            lane_no_sum.comparison_summary,
            ComparisonSummaryReadout::Unavailable
        );
        assert!(lane_no_sum.visible.is_none());
        assert!(matches!(lane_no_sum.choice, ChoiceReadout::Reader { .. }));
        assert!(text_no_sum.contains("partial(pruned_children=0)"));
        assert!(text_no_sum.contains("partial_with_zero_pruned_children=true"));
        assert!(text_no_sum.contains("reader (no install obligation)"));

        // With Summary: reports scoped=true and stopped_paired=1 independently, is_clean=false!
        let rep_sum = SyncStream::bind(
            StopPairedDocsObs,
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::read_only(&target)],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        let ro_sum = CohortReadout::from_report(&donor, &bindings, &rep_sum);
        let text_sum = ro_sum.to_string();
        match ro_sum.lanes[0].comparison_summary {
            ComparisonSummaryReadout::Available {
                has_differences,
                is_complete,
                is_clean,
                incomplete_reasons,
                ..
            } => {
                assert!(!has_differences);
                assert!(!is_complete);
                assert!(!is_clean);
                assert!(incomplete_reasons.scoped);
                assert_eq!(incomplete_reasons.stopped_paired, 1);
            }
            ComparisonSummaryReadout::Unavailable => panic!("expected available summary"),
        }
        assert!(text_sum.contains("summary_scoped=true"));
        assert!(text_sum.contains("summary_stopped_paired=1"));
        assert!(!text_sum.contains("clean_under_this_recipe"));
    }

    // --- 4d. Mixed writer + read-only observer sharing one walk + clean vs divergent Summary ---
    {
        let s = Scratch::new("mixed-writer-and-reader-summary");
        let donor = s.path("donor");
        let clean_reader = s.path("clean_reader");
        let dirty_writer = s.path("dirty_writer");
        write_regular(donor.join("a.txt"), b"identical-bytes", mtime);
        write_regular(clean_reader.join("a.txt"), b"identical-bytes", mtime);
        write_regular(dirty_writer.join("a.txt"), b"stale", ts(1_750_000_001));

        let reader_mode = LaneMode::ReadOnly;
        let writer_mode = LaneMode::Writer(ScopeOptions::default());
        let rep = SyncStream::bind(
            ObserveAll::default(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::read_only(&clean_reader),
                StreamLaneSpec::writer(&dirty_writer, ScopeOptions::default()),
            ],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let bindings = [
            LaneBinding {
                name: "observer",
                mode: &reader_mode,
                target_root: &clean_reader,
            },
            LaneBinding {
                name: "writer",
                mode: &writer_mode,
                target_root: &dirty_writer,
            },
        ];
        let ro = CohortReadout::from_report(&donor, &bindings, &rep);
        let text = ro.to_string();

        // Clean reader: is_clean() == true -> "clean_under_this_recipe", ReadOnlyCounts populated
        let lr = &ro.lanes[0];
        assert_eq!(lr.coverage.kind, CoverageKind::Complete);
        match lr.choice {
            ChoiceReadout::Reader { counts } => {
                assert_eq!(counts.dirs_finished, 1);
                assert_eq!(counts.entries_observed, 1);
                assert_eq!(counts.equal, 1);
                assert_eq!(counts.different, 0);
            }
            ChoiceReadout::Writer { .. } => panic!("expected Reader"),
        }
        match lr.comparison_summary {
            ComparisonSummaryReadout::Available {
                has_differences,
                is_complete,
                is_clean,
                incomplete_reasons,
                ..
            } => {
                assert!(!has_differences);
                assert!(is_complete);
                assert!(is_clean);
                assert!(!incomplete_reasons.any());
            }
            ComparisonSummaryReadout::Unavailable => panic!("expected Summary"),
        }

        // Divergent writer: has_differences() == true, is_complete() == true, is_clean() == false
        let lw = &ro.lanes[1];
        match lw.comparison_summary {
            ComparisonSummaryReadout::Available {
                has_differences,
                is_complete,
                is_clean,
                ..
            } => {
                assert!(has_differences);
                assert!(is_complete);
                assert!(!is_clean);
            }
            ComparisonSummaryReadout::Unavailable => panic!("expected Summary"),
        }
        assert!(text.contains("clean_under_this_recipe"));
        assert!(text.contains("assessed(has_differences=true,complete=true"));
    }

    // --- 4e. Exhaustive check of all 8 independent Summary incomplete reasons ---
    {
        let summary = Summary {
            state: ScanState::Incomplete,
            scoped: true,
            excluded: 2,
            pruned: vec![PathBuf::from("p1"), PathBuf::from("p2"), PathBuf::from("p3")],
            stopped_paired: 4,
            not_assessed: 5,
            unsupported: 6,
            unresolved: 7,
            counts: EntryCounts::default(),
            ..Summary::default()
        };
        let view = ComparisonSummaryReadout::from_optional_summary(Some(&summary));
        assert_eq!(
            view,
            ComparisonSummaryReadout::Available {
                summary: &summary,
                has_differences: false,
                is_complete: false,
                is_clean: false,
                incomplete_reasons: IncompleteSummaryReasons {
                    non_complete_state: Some(ScanState::Incomplete),
                    scoped: true,
                    excluded: 2,
                    pruned: 3,
                    stopped_paired: 4,
                    not_assessed: 5,
                    unsupported: 6,
                    unresolved: 7,
                },
            }
        );
    }
}

// ---------------------------------------------------------------------------
// 5. Sequential vs pooled execution parity
// ---------------------------------------------------------------------------

#[cfg(feature = "parallel")]
#[test]
fn sequential_and_pooled_execution_yield_identical_readouts_and_zero_extra_donor_work() {
    use std::sync::Arc;
    use diff_dirs_transfer_sync::ParallelLeafWorkers;

    let mtime = ts(1_750_000_000);
    let dirty_mtime = ts(1_750_000_007);
    let writer_mode =
        LaneMode::Writer(ScopeOptions::default().with_copy_policy(CopyPolicy::ReflinkOrCopy));

    let run_with_strategy = |tag: &str, strategy: ParallelLeafWorkers| {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        let a = s.path("a");
        let b = s.path("b");
        populate_explain_donor(&donor, mtime);
        populate_explain_donor(&a, mtime);
        for idx in 1..=3 {
            write_regular(a.join(format!("pkg/dist/f{idx}")), b"z", dirty_mtime);
        }
        populate_tracked_only(&b, mtime);

        let lanes = [
            ("a", a.as_path(), writer_mode.clone()),
            ("b", b.as_path(), writer_mode.clone()),
        ];
        let cfg = SyncStreamConfig::default()
            .with_fail_policy(FailPolicy::SoftFailFast)
            .with_parallel_leaf_strategy(strategy);
        let rep = run_selected_cohort(
            &donor,
            &lanes,
            cfg,
            SelectedRootsObs::default(),
            SelectedRootsEffect::default(),
        )
        .unwrap();

        verify_pkg_disk_payload(&a);
        verify_pkg_disk_payload(&b);

        (s, donor, a, b, rep)
    };

    let (_s_seq, donor_seq, a_seq, b_seq, rep_seq) =
        run_with_strategy("parity-seq", ParallelLeafWorkers::Sequential);

    let pool = Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap(),
    );
    let (_s_pool, donor_pool, a_pool, b_pool, rep_pool) =
        run_with_strategy("parity-pool", ParallelLeafWorkers::Pool(pool));

    let bindings_seq = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a_seq,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b_seq,
        },
    ];
    let bindings_pool = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a_pool,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b_pool,
        },
    ];
    let ro_seq = CohortReadout::from_report(&donor_seq, &bindings_seq, &rep_seq);
    let ro_pool = CohortReadout::from_report(&donor_pool, &bindings_pool, &rep_pool);

    assert_eq!(ro_seq.donor, ro_pool.donor);
    assert_eq!(ro_seq.donor.listings, 5);
    assert_eq!(ro_seq.donor.metadata_acquisitions, 9);
    assert_eq!(ro_seq.donor.link_acquisitions, 1);
    for (ls, lp) in ro_seq.lanes.iter().zip(&ro_pool.lanes) {
        assert_eq!(ls.control, lp.control);
        assert_eq!(ls.policy_satisfied, lp.policy_satisfied);
        assert_eq!(ls.coverage, lp.coverage);
        assert_eq!(ls.choice, lp.choice);
        assert_eq!(ls.visible, lp.visible);
        assert_eq!(ls.target_observation, lp.target_observation);
    }
}

// ---------------------------------------------------------------------------
// 6. Fast-path neutrality (collect_observed_summary=false retains zero paths)
// ---------------------------------------------------------------------------

#[test]
fn fast_path_neutrality_default_config_matches_acquisitions_and_effects_without_retaining_paths() {
    let mtime = ts(1_750_000_000);
    let dirty_mtime = ts(1_750_000_009);
    let writer_mode =
        LaneMode::Writer(ScopeOptions::default().with_copy_policy(CopyPolicy::ReflinkOrCopy));

    let run_case = |tag: &str, collect_summary: bool| {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        let a = s.path("a");
        let b = s.path("b");
        populate_explain_donor(&donor, mtime);
        populate_explain_donor(&a, mtime);
        for idx in 1..=3 {
            write_regular(a.join(format!("pkg/dist/f{idx}")), b"q", dirty_mtime);
        }
        populate_tracked_only(&b, mtime);

        let lanes = [
            ("a", a.as_path(), writer_mode.clone()),
            ("b", b.as_path(), writer_mode.clone()),
        ];
        let cfg = SyncStreamConfig::default().with_collect_observed_summary(collect_summary);
        let rep = run_selected_cohort(
            &donor,
            &lanes,
            cfg,
            SelectedRootsObs::default(),
            SelectedRootsEffect::default(),
        )
        .unwrap();
        verify_pkg_disk_payload(&a);
        verify_pkg_disk_payload(&b);
        (s, donor, a, b, rep)
    };

    let (_s0, donor0, a0, b0, rep_fast) = run_case("fast-path-off", false);
    let (_s1, donor1, a1, b1, rep_sum) = run_case("fast-path-on", true);

    // Exact same physical observation counters, choices, and visible effects.
    assert_eq!(rep_fast.metrics.observation, rep_sum.metrics.observation);
    for (lf, ls) in rep_fast.lanes.iter().zip(&rep_sum.lanes) {
        assert_eq!(lf.outcome, ls.outcome);
        assert_eq!(lf.accounting, ls.accounting);
        assert_eq!(lf.last_coverage, ls.last_coverage);
        assert_eq!(lf.finished_dirs, ls.finished_dirs);
        // Fast path retains zero summary and zero finished-dir path vectors.
        assert!(lf.observed.is_none());
        assert!(lf.finishes.is_empty());
    }

    let bindings0 = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a0,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b0,
        },
    ];
    let bindings1 = [
        LaneBinding {
            name: "a",
            mode: &writer_mode,
            target_root: &a1,
        },
        LaneBinding {
            name: "b",
            mode: &writer_mode,
            target_root: &b1,
        },
    ];
    let ro0 = CohortReadout::from_report(&donor0, &bindings0, &rep_fast);
    let ro1 = CohortReadout::from_report(&donor1, &bindings1, &rep_sum);

    assert_eq!(ro0.donor, ro1.donor);
    for (l0, l1) in ro0.lanes.iter().zip(&ro1.lanes) {
        assert_eq!(l0.comparison_summary, ComparisonSummaryReadout::Unavailable);
        assert!(matches!(
            l1.comparison_summary,
            ComparisonSummaryReadout::Available { .. }
        ));
        assert_eq!(l0.control, l1.control);
        assert_eq!(l0.policy_satisfied, l1.policy_satisfied);
        assert_eq!(l0.coverage, l1.coverage);
        assert_eq!(l0.choice, l1.choice);
        assert_eq!(l0.visible, l1.visible);
        assert_eq!(l0.target_observation, l1.target_observation);
    }
}
